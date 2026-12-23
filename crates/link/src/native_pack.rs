//! Optional, read-only native artifacts. The manifest pin must come from outside
//! the package. A missing variant falls back to source, a corrupt hit fails.
use super::Target;
use span::hash::{hex, Sha256};
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
};

pub(crate) fn enabled() -> bool {
    env::var_os("TN_NATIVE_DIR").is_some() || recording() || installed().is_some()
}

// Only use the SDK next to the executable. The installer authenticates the
// canonical phase63.json inventory independently of the native index.
fn installed() -> Option<PathBuf> {
    static ROOT: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    ROOT.get_or_init(|| {
        let exe = env::current_exe().ok()?;
        let bin = exe.parent()?;
        if !bin.ends_with("bin") {
            return None;
        }
        let prefix = bin.parent()?;
        let dir = prefix.join("share/typednative/native");
        (prefix.join("phase63.json").is_file() && dir.exists()).then_some(dir)
    })
    .clone()
}

fn sdk_pin(root: &Path) -> Result<String, String> {
    sdk_file_pin(root, "share/typednative/native/index")
}

fn sdk_file_pin(root: &Path, name: &str) -> Result<String, String> {
    let manifest = fs::read_to_string(root.join("../../../phase63.json"))
        .map_err(|e| format!("native SDK manifest: {e}"))?;
    // format 5 uses sorted, indented JSON with one SHA-256 per line.
    let prefix = format!("\"{name}\": \"");
    let mut pins = manifest.lines().filter_map(|line| {
        line.trim()
            .strip_prefix(&prefix)?
            .trim_end_matches(',')
            .strip_suffix('"')
    });
    let pin = pins.next().ok_or("missing native SDK file digest")?;
    if pins.next().is_some() || pin.len() != 64 || !pin.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid native SDK file digest".into());
    }
    Ok(pin.to_owned())
}

pub(crate) fn zig_runtime(root: &Path, name: &str) -> Result<PathBuf, String> {
    let path = root.join("tn-rt").join(name);
    let expected = sdk_file_pin(root, &format!("bin/native/linux-gnu/tn-rt/{name}"))?;
    if digest(&path)? != expected {
        return Err(format!("Zig runtime SHA256 mismatch: {name}"));
    }
    Ok(path)
}

pub(crate) fn recording() -> bool {
    env::var_os("TN_NATIVE_RECORD").is_some()
}

fn sha(data: &[u8]) -> String {
    let mut hash = Sha256::new();
    hash.update(data);
    hex(&hash.finish())
}

pub(crate) fn key(t: &Target, kind: &str, opt: u8, shared: bool, source: &str) -> String {
    if t.cpu == "native" {
        return "local-only-native".into();
    }
    let host = if t.triple.is_empty() {
        format!(
            "{}-{}-{}",
            env::consts::ARCH,
            env::consts::OS,
            cfg!(target_env = "musl")
        )
    } else {
        t.triple.clone()
    };
    let compiler = t.native.as_ref().map_or_else(
        || super::clang_identity().to_owned(),
        |n| format!("{:?} {:?} {}", n.kind, n.args, n.portable),
    );
    let version: Vec<_> = compiler
        .lines()
        .filter(|l| !l.starts_with("InstalledDir:"))
        .collect();
    let material = format!(
        "native-pack-v1 {host:?} {version:?} {:?} {:?} {opt} {shared} {source}",
        t.cpu, t.features
    );
    // Zig cc dispatches input files by suffix even when linking objects.
    let suffix = if kind == "object"
        && t.native
            .as_ref()
            .is_some_and(|n| n.kind == super::toolchain::Toolchain::Zig)
    {
        ".o"
    } else {
        ""
    };
    format!("{kind}-{}{suffix}", sha(material.as_bytes()))
}

/// The static libraries are independent of app optimization and GC.
/// Never use one for another ABI or fall through to a host Clang build.
pub(crate) fn provider(
    t: &Target,
    shared: bool,
    kind: &str,
    sums: &str,
    allow_missing: bool,
) -> Result<Option<(PathBuf, String)>, String> {
    use super::toolchain::Toolchain;
    let abi = match t.native.as_ref().map(|n| n.kind) {
        None | Some(Toolchain::Clang) => return Ok(None),
        Some(Toolchain::Mingw) if cfg!(windows) && t.triple.ends_with("windows-gnu") => {
            "windows-gnu"
        }
        Some(Toolchain::Zig)
            if cfg!(all(target_os = "linux", target_env = "gnu"))
                && t.triple.ends_with("linux-gnu") =>
        {
            "linux-gnu"
        }
        _ => return Err(format!("unsupported {kind} provider for {}", t.triple)),
    };
    if shared {
        return Err(format!(
            "{kind} in the standalone SDK requires an executable target"
        ));
    }
    let name = format!(
        "{kind}-{}",
        sha(format!("standalone-v1:{abi}:{sums}").as_bytes())
    );
    // Only an absent optional variant is a miss. Never mask a bad digest.
    let entry = lookup(&name)?;
    if allow_missing {
        return Ok(entry);
    }
    entry.map(Some).ok_or_else(|| format!(
        "missing {abi} {kind} provider. Install the matching standalone SDK or use --toolchain clang"
    ))
}

fn digest(path: &Path) -> Result<String, String> {
    let ty = path
        .symlink_metadata()
        .map_err(|e| format!("native package {}: {e}", path.display()))?
        .file_type();
    if ty.is_dir() {
        super::tls_provider::prebuilt::digest(path)
    } else if ty.is_file() {
        Ok(sha(&fs::read(path).map_err(|e| e.to_string())?))
    } else {
        Err("unexpected native package entry".into())
    }
}

pub(crate) fn record(name: &str, path: &Path) -> Result<String, String> {
    if name.starts_with("local-only-") {
        return Err("cannot package --target-cpu=native; select a portable CPU".into());
    }
    let pin = digest(path)?;
    let dest = env::var_os("TN_NATIVE_RECORD").ok_or("missing native recorder")?;
    let mut log = fs::OpenOptions::new()
        .append(true)
        .open(dest)
        .map_err(|e| e.to_string())?;
    writeln!(log, "{name}\t{pin}\t{}", path.display()).map_err(|e| e.to_string())?;
    Ok(pin)
}

pub(crate) fn lookup(name: &str) -> Result<Option<(PathBuf, String)>, String> {
    if name.starts_with("local-only-") {
        return Ok(None);
    }
    let (root, pin) = if let Some(dir) = env::var_os("TN_NATIVE_DIR") {
        (
            PathBuf::from(dir),
            env::var("TN_NATIVE_SHA256")
                .map_err(|_| "TN_NATIVE_SHA256 required for TN_NATIVE_DIR")?,
        )
    } else if recording() {
        return Ok(None);
    } else if let Some(dir) = installed() {
        let pin = sdk_pin(&dir)?;
        (dir, pin)
    } else {
        return Ok(None);
    };
    let root = root.as_path();
    if !root.is_absolute() || recording() {
        return Err(
            "TN_NATIVE_DIR requires an absolute path and cannot be used while recording".into(),
        );
    }
    let entry = verified(root, &pin, name)?;
    if env::var_os("TN_NATIVE_LOG").is_some() {
        eprintln!(
            "native-pack {} {name}",
            if entry.is_some() { "hit" } else { "miss" }
        );
    }
    Ok(entry)
}

fn verified(root: &Path, pin: &str, name: &str) -> Result<Option<(PathBuf, String)>, String> {
    let index = fs::read(root.join("index")).map_err(|e| format!("native package index: {e}"))?;
    if sha(&index) != pin {
        return Err("native package index SHA256 mismatch".into());
    }
    for line in std::str::from_utf8(&index)
        .map_err(|e| e.to_string())?
        .lines()
    {
        let (key, expected) = line.split_once(' ').ok_or("invalid native package index")?;
        if key == name {
            let path = root.join(name);
            if digest(&path)? != expected {
                return Err(format!("native package SHA256 mismatch: {name}"));
            }
            return Ok(Some((path, expected.into())));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sdk_requires_a_unique_manifest_pin() {
        let dir = test_support::scratch::Scratch::new("sdk-native-pin");
        let root = dir.path().join("share/typednative/native");
        fs::create_dir_all(&root).unwrap();
        let manifest = dir.path().join("phase63.json");
        let hash = sha(b"index");
        let entry = format!("    \"share/typednative/native/index\": \"{hash}\",\n");
        fs::write(&manifest, &entry).unwrap();
        assert_eq!(sdk_pin(&root).unwrap(), hash);
        for invalid in [entry.repeat(2), entry.replace(&hash, "abc"), String::new()] {
            fs::write(&manifest, invalid).unwrap();
            assert!(sdk_pin(&root).is_err());
        }
    }

    #[test]
    fn zig_links_only_verified_archives_for_the_selected_mode() {
        let dir = test_support::scratch::Scratch::new("zig-runtime-pin");
        let root = dir.path().join("bin/native/linux-gnu");
        fs::create_dir_all(root.join("tn-rt")).unwrap();
        let mut native = super::super::toolchain::Native {
            path: "zig".into(),
            kind: super::super::toolchain::Toolchain::Zig,
            args: vec!["cc"],
            identity: String::new(),
            portable: String::new(),
            zig_rt: None,
        };
        let mut plain = native.command();
        assert!(!native.link_runtimes(&mut plain, 0).unwrap());
        assert_eq!(plain.get_args().count(), 1);
        let names = [
            "debug-libubsan_rt.a",
            "debug-libcompiler_rt.a",
            "release-libcompiler_rt.a",
        ];
        let mut entries = Vec::new();
        for name in names {
            fs::write(root.join("tn-rt").join(name), name).unwrap();
            entries.push(format!(
                r#""bin/native/linux-gnu/tn-rt/{name}": "{}""#,
                sha(name.as_bytes())
            ));
        }
        fs::write(
            dir.path().join("phase63.json"),
            format!("{{\n{}\n}}", entries.join(",\n")),
        )
        .unwrap();
        native.zig_rt = Some(root.clone());
        for (opt, expected) in [(0, &names[..2]), (2, &names[2..])] {
            let mut cmd = native.command();
            assert!(native.link_runtimes(&mut cmd, opt).unwrap());
            let files: Vec<_> = cmd
                .get_args()
                .filter_map(|a| Path::new(a).file_name())
                .filter_map(|a| a.to_str())
                .filter(|s| s.ends_with(".a"))
                .collect();
            assert_eq!(files, expected);
        }
        fs::write(root.join("tn-rt").join(names[0]), "changed").unwrap();
        assert!(native.link_runtimes(&mut native.command(), 0).is_err());
        assert_eq!(native.command().get_args().count(), 1);
    }

    #[test]
    fn keys_separate_abi_options_sources_and_providers() {
        let t = Target::new(
            "x86_64-unknown-linux-gnu".into(),
            String::new(),
            String::new(),
        );
        let base = key(&t, "object", 0, false, "gc");
        let mut local = t.clone();
        local.cpu = "native".into();
        let local_key = key(&local, "object", 0, false, "gc");
        assert!(lookup(&local_key).unwrap().is_none());
        assert!(record(&local_key, Path::new("unused")).is_err());
        for other in [
            key(&t, "object", 2, false, "gc"),
            key(&t, "object", 0, true, "gc"),
            key(&t, "object", 0, false, "owned"),
            key(&t, "cares", 0, false, "gc"),
        ] {
            assert_ne!(base, other);
        }
        let mut zig = t.clone();
        zig.native = Some(super::super::toolchain::Native {
            path: "zig".into(),
            kind: super::super::toolchain::Toolchain::Zig,
            args: vec!["cc"],
            identity: String::new(),
            portable: "zig".into(),
            zig_rt: None,
        });
        assert!(key(&zig, "object", 0, false, "gc").ends_with(".o"));
        let mut musl = t.clone();
        musl.triple = "x86_64-unknown-linux-musl".into();
        assert_ne!(base, key(&musl, "object", 0, false, "gc"));
        let mut avx = t;
        avx.features = "+avx2".into();
        assert_ne!(base, key(&avx, "object", 0, false, "gc"));
    }

    #[test]
    fn provider_pin_covers_nested_headers_and_archive() {
        let dir = test_support::scratch::Scratch::new("native-provider-pin");
        let root = dir.path();
        let bundle = root.join("cares");
        fs::create_dir_all(bundle.join("include")).unwrap();
        fs::write(bundle.join("libcares.a"), b"archive").unwrap();
        fs::write(bundle.join("include/ares.h"), b"abc").unwrap();
        let index = format!("cares {}\n", digest(&bundle).unwrap());
        fs::write(root.join("index"), &index).unwrap();
        let pin = sha(index.as_bytes());
        assert!(verified(root, &pin, "cares").unwrap().is_some());
        fs::write(bundle.join("include/ares.h"), b"xyz").unwrap();
        assert!(verified(root, &pin, "cares").is_err());
        fs::write(bundle.join("include/ares.h"), b"abc").unwrap();
        fs::remove_file(bundle.join("libcares.a")).unwrap();
        assert!(verified(root, &pin, "cares").is_err());
    }

    #[test]
    fn rejects_modified_files_and_index_but_allows_absent_variants() {
        let dir = test_support::scratch::Scratch::new("native-pack");
        let root = dir.path();
        let object = root.join("obj");
        fs::write(&object, b"abc").unwrap();
        let index = format!("obj {}\n", digest(&object).unwrap());
        fs::write(root.join("index"), &index).unwrap();
        let pin = sha(index.as_bytes());
        assert!(verified(root, &pin, "obj").unwrap().is_some());
        assert!(verified(root, &pin, "other").unwrap().is_none());
        fs::write(&object, b"xyz").unwrap();
        assert!(verified(root, &pin, "obj").is_err());
        assert!(verified(root, "bad", "other").is_err());
    }
}
