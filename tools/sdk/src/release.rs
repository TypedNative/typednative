//! Release trust is compiled in. Offline inputs go through the same verification.
use super::*;
use minisign_verify::{PublicKey, Signature};
use ssh_key::SshSig;
use std::{io::Read, time::Duration};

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

pub struct Release {
    pub receipt: Value,
    base: String,
    name: String,
    digest: String,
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
        let mut hashes = Map::new();
        for name in [
            "verified.json".into(),
            format!("tn-{v}-{}.tar", TARGETS[0]),
            format!("tn-{v}-{}.tar", TARGETS[1]),
        ] {
            let digest = lines
                .next()
                .and_then(|l| l.strip_suffix(&format!("  {name}")))
                .filter(|s| hex(s, 64))
                .context("unexpected checksum inventory")?;
            hashes.insert(name, digest.into());
        }
        ensure!(lines.next().is_none(), "extra checksum entries");
        let report = read("verified.json")?;
        ensure!(
            hashes["verified.json"] == hash(&report),
            "report checksum mismatch"
        );
        let data: Value = serde_json::from_slice(&report)?;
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
        let name = format!("tn-{v}-{TARGET}.tar");
        let digest = field(info, "tar")?.to_owned();
        let manifest = field(info, "manifest")?;
        ensure!(
            hashes[&name] == digest && hex(manifest, 64),
            "target mismatch"
        );
        Ok(Self {
            receipt: json!({"tag":tag,"revision":rev,"manifest":manifest}),
            base,
            name,
            digest,
        })
    }
    pub fn unpack(&self, dir: &Path, offline: Option<&Path>) -> Result<()> {
        let mut file = tempfile::tempfile_in(dir.parent().unwrap())?;
        let mut input: Box<dyn Read> = match offline {
            Some(src) => Box::new(fs::File::open(src.join(&self.name))?),
            None => Box::new(download(&format!("{}{}", self.base, self.name))?),
        };
        let n = std::io::copy(&mut input.by_ref().take(1 << 30), &mut file)?;
        ensure!(n < 1 << 30, "archive too large");
        use std::io::Seek;
        file.rewind()?;
        ensure!(
            digest(&mut file)? == self.digest,
            "archive checksum mismatch"
        );
        file.rewind()?;
        inventory::extract(file, dir)?;
        inventory::sdk(dir, &self.receipt)
    }
}
