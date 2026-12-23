//! Portable, explicitly pinned distribution of an offline native TLS build.
use super::*;
use span::hash::{hex, Sha256};

fn tree(root: &Path, hash: &mut Sha256) -> Result<(), String> {
    let mut entries = std::fs::read_dir(root)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "non-UTF8 TLS prebuilt name")?;
        let ty = entry.file_type().map_err(|e| e.to_string())?;
        hash.update(&(name.len() as u64).to_le_bytes());
        hash.update(name.as_bytes());
        if ty.is_dir() {
            hash.update(b"D");
            tree(&entry.path(), hash)?;
        } else if ty.is_file() {
            let bytes = std::fs::read(entry.path()).map_err(|e| e.to_string())?;
            hash.update(b"F");
            hash.update(&(bytes.len() as u64).to_le_bytes());
            hash.update(&bytes);
        } else {
            return Err("unexpected TLS prebuilt entry".into());
        }
    }
    hash.update(&0u64.to_le_bytes());
    Ok(())
}

pub(crate) fn digest(root: &Path) -> Result<String, String> {
    let mut hash = Sha256::new();
    tree(root, &mut hash)?;
    Ok(hex(&hash.finish()))
}

pub(super) fn verify(root: &Path, config: &str, pin: &str) -> Result<(), String> {
    if digest(root)? != pin {
        return Err("TLS prebuilt SHA256 mismatch".into());
    }
    let metadata = std::fs::read_to_string(root.join("build-id")).map_err(|e| e.to_string())?;
    if metadata.rsplit_once('\n').map(|p| p.0) != Some(config) {
        return Err("TLS prebuilt source or target configuration mismatch".into());
    }
    Ok(())
}

/// Export only to a new directory. The pin covers the original toolchain
/// fingerprint as well as the headers and archives, independent of location.
pub fn export(
    cache: &Path,
    target: &Target,
    opt: u8,
    shared: bool,
    dest: &Path,
) -> Result<String, String> {
    let plan = prepare(target, opt, shared)?;
    if plan.prebuilt.is_some() {
        return Err("export requires a source build".into());
    }
    let provider = openssl::build_prepared(cache, target, opt, shared, &plan)?;
    let bundle = provider.archives[0].parent().ok_or("missing TLS bundle")?;
    std::fs::create_dir(dest).map_err(|e| e.to_string())?;
    openssl::copy_source(bundle, dest)?;
    std::fs::copy(
        plan.root.join("openssl-3.5.9/LICENSE.txt"),
        dest.join("LICENSE.txt"),
    )
    .map_err(|e| e.to_string())?;
    std::fs::write(
        dest.join("build-id"),
        format!("{}\n{}", plan.config, plan.key),
    )
    .map_err(|e| e.to_string())?;
    digest(dest)
}

#[test]
fn pin_rejects_wrong_target_and_same_length_edits() {
    let dir = test_support::scratch::Scratch::new("prebuilt-pin");
    let path = dir.path();
    std::fs::write(path.join("build-id"), "inputs\nwindows\nkey").unwrap();
    std::fs::write(path.join("archive"), "abc").unwrap();
    let pin = digest(path).unwrap();
    verify(path, "inputs\nwindows", &pin).unwrap();
    assert!(verify(path, "inputs\nlinux", &pin).is_err());
    std::fs::write(path.join("archive"), "xyz").unwrap();
    assert!(verify(path, "inputs\nwindows", &pin).is_err());
}
