//! Shared assertions for driver tests that switch LLVM optimization modes.
use std::path::Path;

/// The cache stores a versioned receipt and the digest of the last executable
/// for each key. The tests inspect the IR separately via `--emit-llvm`.
pub fn assert_llvm_artifact(cache: &Path, mode: &str, executable: &[u8]) {
    let entries: Vec<_> = std::fs::read_dir(cache)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.contains(mode) && !name.ends_with('x'))
        .collect();
    assert_eq!(
        entries.len(),
        1,
        "expected one entry for {mode}: {entries:?}"
    );
    let key = &entries[0];
    assert_eq!(std::fs::read(cache.join(key)).unwrap(), b"llvm:1");
    let mut hash = span::hash::Sha256::new();
    hash.update(executable);
    let digest = std::fs::read_to_string(cache.join(format!("{key}x"))).unwrap();
    assert_eq!(
        digest,
        span::hash::hex(&hash.finish()),
        "artifact for {mode}"
    );
}
