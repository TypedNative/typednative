//! Release trust is compiled in. Offline inputs go through the same verification.
use super::*;
use minisign_verify::{PublicKey, Signature};
use ssh_key::SshSig;
use std::{
    io::{self, BufReader, Read, Seek},
    time::Duration,
};

const API: &str = "https://api.github.com/repos/TypedNative/typednative";
const HOST: &str = "https://github.com/TypedNative/typednative/releases/download";
const TARGETS: [&str; 2] = ["x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu"];
pub const TARGET: &str = TARGETS[if cfg!(windows) { 0 } else { 1 }];
const MINI: &str = include_str!("../../../scripts/phase65/release.pub");
const SSH: &str = include_str!("../../../scripts/phase65/allowed_signers");

fn download(url: &str) -> Result<impl Read> {
    // Use the ring provider supported by the Windows-to-glibc cross build.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(Duration::from_secs(300)))
        .build()
        .new_agent();
    Ok(agent
        .get(url)
        .header("User-Agent", "TypedNative-SDK")
        .call()?
        .into_body()
        .into_reader())
}
fn small(reader: impl Read) -> Result<Vec<u8>> {
    let mut b = Vec::new();
    reader.take(1048577).read_to_end(&mut b)?;
    ensure!(b.len() <= 1048576, "oversized release metadata");
    Ok(b)
}
fn api(path: &str) -> Result<Value> {
    Ok(serde_json::from_slice(&small(download(&format!(
        "{API}/{path}"
    ))?)?)?)
}
pub fn available() -> Result<Vec<String>> {
    let data = api("releases?per_page=100")?;
    let mut versions = Vec::new();
    for row in data.as_array().context("invalid GitHub response")? {
        if row["draft"] != false {
            continue;
        }
        if let Some(v) = row["tag_name"].as_str().and_then(|s| s.strip_prefix('v')) {
            if let Ok(n) = version(v) {
                versions.push((n, v.to_owned()))
            }
        }
    }
    versions.sort_unstable_by(|a, b| b.cmp(a));
    ensure!(!versions.is_empty(), "no published SDK found");
    Ok(versions.into_iter().map(|(_, v)| v).collect())
}
fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str().with_context(|| format!("missing {k}"))
}
fn hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

fn verify_tag(raw: &str, tag: &str, rev: &str, sums: &[u8]) -> Result<()> {
    let start = raw
        .find("-----BEGIN SSH SIGNATURE-----")
        .context("unsigned tag")?;
    let (payload, armor) = raw.split_at(start);
    let (header, body) = payload.split_once("\n\n").context("malformed Git tag")?;
    let expected = format!("object {rev}\ntype commit\ntag {tag}\ntagger ");
    ensure!(
        header
            .strip_prefix(&expected)
            .is_some_and(|s| !s.is_empty() && !s.contains('\n'))
            && body == format!("TypedNative {tag}\n\nSHA256SUMS {}\n", hash(sums)),
        "tag does not bind the SDK revision and checksums"
    );
    let key = SSH
        .trim()
        .strip_prefix("typednative-release namespaces=\"git\" ")
        .context("invalid signer")?;
    ssh_key::PublicKey::from_openssh(key)?.verify(
        "git",
        payload.as_bytes(),
        &SshSig::from_pem(armor)?,
    )?;
    Ok(())
}

const LIMIT: u64 = 1 << 30;

struct Tar {
    bytes: u64,
    sha256: String,
}

// The compressed input has already been authenticated. Keep the decoder
// and hash on the calling thread, overlapping them with filesystem writes.
// The bounded pipe or socket supplies backpressure even on a slow disk.
fn extract_tar(reader: &mut impl Read, dir: &Path, size: u64) -> Result<()> {
    fn unpack(src: impl Read, dir: &Path) -> Result<()> {
        let mut buffered = BufReader::with_capacity(128 << 10, src);
        inventory::extract(&mut buffered, dir)?;
        // TAR can stop at its first zero block. Drain all padding and the
        // frame footer before accepting the signed size and digest.
        io::copy(&mut buffered, &mut io::sink())?;
        Ok(())
    }

    #[cfg(any(windows, target_os = "linux"))]
    if size >= 1 << 20 {
        #[cfg(windows)]
        let pair = io::pipe().map(|(rx, tx)| (tx, rx));
        #[cfg(target_os = "linux")]
        let pair = std::os::unix::net::UnixStream::pair();
        if let Ok((mut tx, rx)) = pair {
            return std::thread::scope(|scope| {
                let Ok(worker) =
                    std::thread::Builder::new().spawn_scoped(scope, move || unpack(rx, dir))
                else {
                    return unpack(reader, dir);
                };
                let mut source = BufReader::with_capacity(128 << 10, reader);
                let result = io::copy(&mut source, &mut tx);
                drop(tx);
                worker
                    .join()
                    .map_err(|_| anyhow::anyhow!("SDK extraction worker panicked"))??;
                result?;
                Ok(())
            });
        }
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    let _ = size;
    unpack(reader, dir)
}

impl Tar {
    fn from_report(info: &Value) -> Result<Self> {
        let bytes = info["bytes"].as_u64().context("missing TAR size")?;
        let sha256 = field(info, "tar")?.to_owned();
        ensure!(
            (1..LIMIT).contains(&bytes) && hex(&sha256, 64),
            "invalid TAR metadata"
        );
        Ok(Self { bytes, sha256 })
    }

    fn extract(&self, file: impl Read, dir: &Path) -> Result<()> {
        let decoder = zstd::Decoder::new(BufReader::with_capacity(128 << 10, file))?;
        let mut reader = Hashed {
            source: decoder.take(self.bytes + 1),
            hash: Sha256::new(),
        };
        extract_tar(&mut reader, dir, self.bytes)?;
        ensure!(reader.source.limit() == 1, "unexpected TAR size");
        ensure!(
            format!("{:x}", reader.hash.finalize()) == self.sha256,
            "TAR checksum mismatch"
        );
        Ok(())
    }
}

struct Hashed<R> {
    source: R,
    hash: Sha256,
}

impl<R: Read> Read for Hashed<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.source.read(buf)?;
        self.hash.update(&buf[..n]);
        Ok(n)
    }
}

const VSIX_PREFIX: &str = if cfg!(windows) {
    "typednative-win32-x64-"
} else {
    "typednative-linux-x64-"
};

fn vsix_asset(assets: &Value) -> Result<(&str, &str, &str)> {
    let mut candidates = assets
        .as_object()
        .context("No VSIX in this release")?
        .iter()
        .filter(|(name, _)| name.starts_with(VSIX_PREFIX) && name.ends_with(".vsix"));
    let (name, digest) = candidates.next().context("No VSIX for this platform")?;
    ensure!(candidates.next().is_none(), "Ambiguous VSIX inventory");
    let editor = name
        .strip_prefix(VSIX_PREFIX)
        .and_then(|s| s.strip_suffix(".vsix"))
        .context("Invalid VSIX name")?;
    version(editor).context("Invalid VSIX version")?;
    let digest = digest.as_str().context("Missing VSIX checksum")?;
    ensure!(hex(digest, 64), "Invalid VSIX checksum");
    Ok((name, editor, digest))
}

#[test]
fn only_one_matching_vsix_with_exact_version() -> Result<()> {
    let key = format!("{VSIX_PREFIX}0.1.0.vsix");
    let mut map = json!({key.clone(): hash(b"good"), "unrelated.vsix":hash(b"other")});
    assert_eq!(vsix_asset(&map)?.1, "0.1.0");
    map[format!("{VSIX_PREFIX}1.2.3.vsix")] = json!(hash(b"bad"));
    assert!(vsix_asset(&map).is_err());
    for bad in ["../0.1.0", "0.1.0/../../evil", "0.1.0 & bad", "1", ""] {
        assert!(vsix_asset(&json!({format!("{VSIX_PREFIX}{bad}.vsix"):hash(b"x")})).is_err());
    }
    assert!(vsix_asset(&json!({key:"bad"})).is_err());
    assert!(vsix_asset(&json!({})).is_err());
    Ok(())
}

pub struct Release {
    pub receipt: Value,
    companions: Value,
    base: String,
    name: String,
    digest: String,
    compressed: Option<Tar>,
}
impl Release {
    pub fn verify(v: &str, offline: Option<&Path>) -> Result<Self> {
        version(v)?;
        let tag = format!("v{v}");
        let base = format!("{HOST}/{tag}/");
        let read = |name: &str| -> Result<Vec<u8>> {
            match offline {
                Some(dir) => small(fs::File::open(dir.join(name))?),
                None => small(download(&format!("{base}{name}"))?),
            }
        };
        let sums = read("SHA256SUMS")?;
        let sig = read("SHA256SUMS.minisig")?;
        PublicKey::decode(MINI)?
            .verify(
                &sums,
                &Signature::decode(std::str::from_utf8(&sig)?)?,
                false,
            )
            .context("invalid Minisign signature")?;
        let mut lines = std::str::from_utf8(&sums)?.lines();
        let report = read("verified.json")?;
        let first = format!("{}  verified.json", hash(&report));
        ensure!(
            lines.next() == Some(first.as_str()),
            "report checksum mismatch"
        );
        let data: Value = serde_json::from_slice(&report)?;
        let (extension, key) = match data.get("compression") {
            None => ("tar", "tar"),
            Some(value) if value == "zstd" => ("tar.zst", "zstd"),
            _ => bail!("unsupported SDK compression"),
        };
        for target in TARGETS {
            let digest = field(&data["targets"][target], key)?;
            let expected = format!("{digest}  tn-{v}-{target}.{extension}");
            ensure!(
                hex(digest, 64) && lines.next() == Some(expected.as_str()),
                "unexpected checksum inventory"
            );
        }
        ensure!(lines.next().is_none(), "extra checksum entries");
        let rev = field(&data, "revision")?;
        ensure!(
            hex(rev, 40) && data["version"] == v,
            "wrong SDK version or revision"
        );
        let raw = if offline.is_some() {
            String::from_utf8(
                read(&format!("{tag}.tag"))
                    .context("offline installation requires the signed vX.Y.Z.tag file")?,
            )?
        } else {
            let reference = api(&format!("git/ref/tags/{tag}"))?;
            let oid = field(&reference["object"], "sha")?;
            ensure!(hex(oid, 40), "invalid tag object");
            let data = api(&format!("git/tags/{oid}"))?;
            let verification = &data["verification"];
            format!(
                "{}{}",
                field(verification, "payload")?,
                field(verification, "signature")?
            )
        };
        verify_tag(&raw, &tag, rev, &sums).context("invalid SSH signature or tag binding")?;
        let info = &data["targets"][TARGET];
        let name = format!("tn-{v}-{TARGET}.{extension}");
        let digest = field(info, key)?.to_owned();
        let compressed = if key == "zstd" {
            Some(Tar::from_report(info)?)
        } else {
            None
        };
        let manifest = field(info, "manifest")?;
        ensure!(hex(manifest, 64), "target mismatch");
        Ok(Self {
            companions: data["companions"].clone(),
            receipt: json!({"tag":tag,"revision":rev,"manifest":manifest}),
            base,
            name,
            digest,
            compressed,
        })
    }
    // The signed tag binds the report, which pins the platform-specific
    // companion hash. Check the individual Minisign signature as well.
    pub fn stage_vsix(&self, offline: Option<&Path>, dest: &Path) -> Result<(String, String)> {
        let (name, editor_version, expected) = vsix_asset(&self.companions)?;
        let read = |file: &str, limit: u64| -> Result<Vec<u8>> {
            let src: Box<dyn Read> = match offline {
                Some(dir) => Box::new(fs::File::open(dir.join(file))?),
                None => Box::new(download(&format!("{}{file}", self.base))?),
            };
            let mut bytes = Vec::new();
            src.take(limit + 1).read_to_end(&mut bytes)?;
            ensure!(
                !bytes.is_empty() && bytes.len() as u64 <= limit,
                "Invalid size for {file}"
            );
            Ok(bytes)
        };
        let sig = read(&format!("{name}.minisig"), 8192).context("Missing VSIX signature")?;
        let sig = Signature::decode(std::str::from_utf8(&sig)?)?;
        let bytes = read(name, 64 << 20).context("Missing VSIX")?;
        ensure!(hash(&bytes) == expected, "VSIX checksum mismatch");
        PublicKey::decode(MINI)?
            .verify(&bytes, &sig, false)
            .context("Invalid VSIX signature")?;
        let mut fields = sig.trusted_comment().split('\t');
        ensure!(
            fields
                .next()
                .and_then(|s| s.strip_prefix("timestamp:"))
                .and_then(|s| s.parse::<u64>().ok())
                .is_some()
                && fields.next().and_then(|s| s.strip_prefix("file:")) == Some(name)
                && fields.next() == Some("hashed")
                && fields.next().is_none(),
            "Invalid signed VSIX filename"
        );
        // Code sees the exact verified bytes, never a mutable download path.
        fs::write(dest.join(name), bytes)?;
        Ok((name.to_owned(), editor_version.to_owned()))
    }

    pub fn unpack(&self, dir: &Path, offline: Option<&Path>) -> Result<()> {
        let mut file = tempfile::tempfile_in(dir.parent().unwrap())?;
        let input: Box<dyn Read> = match offline {
            Some(src) => Box::new(fs::File::open(src.join(&self.name))?),
            None => Box::new(download(&format!("{}{}", self.base, self.name))?),
        };
        // Authenticate the exact download before invoking any archive parser.
        let mut reader = Hashed {
            source: input.take(LIMIT),
            hash: Sha256::new(),
        };
        let n = io::copy(&mut reader, &mut file)?;
        ensure!(n < LIMIT, "archive too large");
        ensure!(
            format!("{:x}", reader.hash.finalize()) == self.digest,
            "archive checksum mismatch"
        );
        file.rewind()?;
        match &self.compressed {
            Some(tar) => tar.extract(file, dir)?,
            None => inventory::extract(file, dir)?,
        }
        inventory::sdk(dir, &self.receipt)
    }
}

#[test]
fn verify_expanded_archive_and_frame_boundary() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    // Zstd single segment with 1024 bytes of zero padding in a raw block.
    let mut frame = b"\x28\xb5\x2f\xfd\x60\x00\x03\x01\x20\x00".to_vec();
    frame.extend([0; 1024]);
    let mut tar = Tar::from_report(&json!({"bytes":1024,"tar":hash(&[0;1024])}))?;
    tar.extract(&frame[..], &tmp.path().join("ok"))?;
    for size in [1023, 1025] {
        tar.bytes = size;
        assert!(tar
            .extract(&frame[..], &tmp.path().join(size.to_string()))
            .is_err());
    }
    tar.bytes = 1024;
    frame[1033] = 1;
    assert!(tar
        .extract(&frame[..], &tmp.path().join("bad-padding"))
        .is_err());
    assert!(Tar::from_report(&json!({"bytes":LIMIT,"tar":hash(&[])})).is_err());
    Ok(())
}

#[test]
fn large_tar_drains_padding_and_stops_on_either_error() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut archive = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_gnu();
    header.set_mode(0o644);
    header.set_size(2 << 20);
    archive.append_data(&mut header, "large", io::repeat(7).take(2 << 20))?;
    let mut bytes = archive.into_inner()?;
    bytes.resize(3 << 20, 0);
    let dir = tmp.path().join("sdk");
    let mut input = &bytes[..];
    extract_tar(&mut input, &dir, bytes.len() as u64)?;
    assert!(input.is_empty());
    assert_eq!(fs::read(dir.join("large"))?, vec![7; 2 << 20]);
    // A pre-existing directory fails before the producer can finish writing.
    assert!(extract_tar(&mut &bytes[..], &dir, bytes.len() as u64).is_err());
    // An input failure after the TAR terminator must still reject the archive.
    struct Broken;
    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("bad footer"))
        }
    }
    assert!(extract_tar(
        &mut bytes.as_slice().chain(Broken),
        &tmp.path().join("bad"),
        bytes.len() as u64
    )
    .is_err());
    Ok(())
}

#[test]
fn tampered_archive_never_reaches_extraction() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let release = Release {
        receipt: Value::Null,
        companions: Value::Null,
        base: String::new(),
        name: "test.tar.zst".to_owned(),
        digest: hash(b"expected"),
        compressed: Some(Tar {
            bytes: 1024,
            sha256: hash(&[]),
        }),
    };
    fs::write(tmp.path().join(&release.name), b"changed")?;
    let dest = tmp.path().join("sdk");
    let error = release.unpack(&dest, Some(tmp.path())).unwrap_err();
    assert_eq!(error.to_string(), "archive checksum mismatch");
    assert!(!dest.exists());
    Ok(())
}
