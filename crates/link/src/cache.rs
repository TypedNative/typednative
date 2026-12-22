//! Per-body codegen cache under `<workspace>/target/tn_incr/` (incremental v1).
//!
//! Keys derive ONLY from stable inputs: the [`mir::BodyKey`] source path and
//! substitution fingerprint, the file fingerprint, and the full backend
//! target configuration + opt level (prepended by callers via [`key_prefix`]
//! so target switches never collide). Nothing nondeterministic (timestamps,
//! PIDs, diagnostic text, `DefId` integers, `HashMap` iteration order)
//! enters a key. `TN_INCR_LOG=1` prints `incr: hit <key>` / `incr: miss
//! <key>` lines to stderr; those lines are log-only and never feed back into
//! keys. `TN_INCR_DIR`, when set and non-empty, overrides the cache location
//! (process-local only, never a key).
//!
//! All cache IO is best-effort: `load` maps every IO error to a miss and
//! `store` ignores every IO error, so the cache can never fail a build.

use std::path::PathBuf;

pub(crate) mod compression;
pub(crate) mod policy;
pub use policy::{clean, stats, CacheStats};

/// Deterministic fold of every known file fingerprint (sorted by path)
/// (CR-driver-04: moved out of the driver).
///
/// Coarse by design (any edit invalidates all bodies) and always sound:
/// identical bytes always hash identically, and keys never embed
/// nondeterminism (no timestamps, PIDs, diagnostic text, or `DefId`s).
pub fn program_fingerprint(files: &std::collections::HashMap<String, String>) -> String {
    let mut entries: Vec<(&String, &String)> = files.iter().collect();
    entries.sort();
    let mut bytes = Vec::new();
    for (path, fp) in entries {
        bytes.extend_from_slice(path.as_bytes());
        bytes.push(0);
        bytes.extend_from_slice(fp.as_bytes());
        bytes.push(0);
    }
    span::hash::file_hash(&bytes)
}

/// The codegen backend that produced a cached object (CR-driver-04).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Backend {
    /// The frozen C backend.
    C,
    /// The LLVM backend.
    Llvm,
}

impl Backend {
    fn receipt(self) -> &'static [u8] {
        match self {
            Backend::Llvm => b"llvm:1",
            Backend::C => b"c:1",
        }
    }

    /// Tag prefixing cached object bytes so same-source artifacts from the other
    /// backend never validate a link skip (keys carry triple + opt, not backend).
    pub fn tag(self) -> &'static [u8] {
        match self {
            Backend::C => b"c:",
            Backend::Llvm => b"llvm:",
        }
    }
}

/// Whether `bytes` was stored by `backend`'s codegen.
pub fn is_backend_tag(bytes: &[u8], backend: Backend) -> bool {
    let tag = backend.tag();
    bytes.len() > tag.len() && bytes.starts_with(tag)
}

// Unlike source fingerprints, binaries must never normalize CRLF.
fn binary_digest(bytes: &[u8]) -> String {
    let mut hash = span::hash::Sha256::new();
    hash.update(bytes);
    span::hash::hex(&hash.finish())
}

/// Whether the file at `out` is the artifact recorded for `key` (CR-link-08).
///
/// The default output is `<stem>.exe` in the working directory, so two programs
/// with the same file name share one path: a cache entry alone cannot say that
/// the file on disk is *this* program's build. `record_program` stores the
/// content hash of the linked file next to the entry; reuse requires the file
/// to still hash to it, which also rejects a file overwritten or truncated since.
pub fn artifact_is_current(key: &str, out: &std::path::Path) -> bool {
    let Some(recorded) = load(&artifact_key(key)) else {
        return false;
    };
    std::fs::read(out).is_ok_and(|bytes| binary_digest(&bytes).as_bytes() == recorded.as_slice())
}

/// The linker only checks the backend and the final output hash. Keeping
/// the full generated source here would duplicate the module on every edit.
pub fn record_program(key: &str, backend: Backend, out: &std::path::Path) {
    let max = policy::limit();
    let tag = backend.receipt();
    if max < tag.len() as u64 + 64 {
        return;
    }
    if let Ok(bytes) = std::fs::read(out) {
        let digest = binary_digest(&bytes);
        let _ = policy::program_pair(&cache_dir(), key, tag, digest.as_bytes(), max);
        if incr_log() {
            eprintln!("incr: miss {key}");
        }
    }
}

fn artifact_key(key: &str) -> String {
    format!("{key}x")
}

/// Cache directory anchored to the workspace root: the nearest ancestor of
/// the current directory whose `Cargo.toml` declares `[workspace]`. A
/// CWD-relative `target/tn_incr` would split the cache by invocation
/// directory (and drop junk like `crates/driver/target/` into the source
/// tree when tests run with a crate CWD). Falls back to a CWD-relative
/// `target/tn_incr` when no workspace is found. `TN_INCR_DIR`, when set and
/// non-empty, wins outright (useful for tests).
pub fn cache_dir() -> PathBuf {
    if let Some(dir) = incr_dir_override() {
        return dir;
    }
    if let Some(target) = TARGET_DIR
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
    {
        return target.join("tn_incr");
    }
    workspace_root().join("target").join("tn_incr")
}

/// `TN_INCR_DIR`, when set and non-empty: it overrides both caches (tests and CI).
fn incr_dir_override() -> Option<PathBuf> {
    std::env::var_os("TN_INCR_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
}

/// The `target/` directory of the build in progress (`pkg::target_dir_for`),
/// set once per invocation before any cache access.
static TARGET_DIR: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Anchors the cache at the build's `target/` directory. Without an anchor
/// the cache falls back to the cargo workspace of the working directory.
pub fn anchor_to_target(target_dir: &std::path::Path) {
    *TARGET_DIR.lock().unwrap_or_else(|e| e.into_inner()) = Some(target_dir.to_path_buf());
}

fn workspace_root() -> PathBuf {
    let mut dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    loop {
        if manifest_declares_workspace(&dir.join("Cargo.toml")) {
            return dir;
        }
        match dir.parent() {
            Some(parent) => dir = parent.to_path_buf(),
            None => break,
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn manifest_declares_workspace(manifest: &std::path::Path) -> bool {
    match std::fs::read_to_string(manifest) {
        Ok(text) => text.lines().any(|line| line.trim() == "[workspace]"),
        Err(_) => false,
    }
}

/// Full key prefix pinning the backend target configuration (triple + cpu +
/// features), opt level and the compiler build, e.g. `x86_64---O0-c...-` for a host-default build.
/// The feature pairs are sorted by `(name, enabled)` so command-line flag
/// order cannot perturb keys. Every field comes straight from the CLI, so each
/// is escaped with the same injective, filename-safe encoding as
/// [`unit_key`] (CR-link-04): a `--target-triple` of `../../x` can no longer
/// introduce a path separator or `..` into the cache key, and because the
/// encoding removes `-` from the fields, the `-` separators stay unambiguous.
pub fn key_prefix(triple: &str, cpu: &str, features: &[(String, bool)], opt: u8) -> String {
    let mut features: Vec<(&str, bool)> = features
        .iter()
        .map(|(name, enabled)| (name.as_str(), *enabled))
        .collect();
    features.sort();
    let joined = features
        .iter()
        .map(|(name, enabled)| format!("{}{}", if *enabled { '+' } else { '-' }, name))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{}-{}-{}-O{opt}-{}-",
        escape_component(triple),
        escape_component(cpu),
        escape_component(&joined),
        compiler_id()
    )
}

/// Identity of the running compiler binary (size and modification time), so a
/// rebuilt compiler never reuses units generated by an older one (CR-link-03).
fn compiler_id() -> &'static str {
    static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ID.get_or_init(|| {
        let meta = std::env::current_exe().and_then(std::fs::metadata).ok();
        let stamp = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos());
        let len = meta.map_or(0, |m| m.len());
        format!("c{len:x}{stamp:x}")
    })
}

/// Encodes a body path into one filename segment without collisions
/// (CR-link-01): every byte outside `[A-Za-z0-9]` becomes `_` plus two hex
/// digits. `_` is itself escaped, so the mapping is injective — `a::b` and
/// `a__b` no longer share a key — and the result is safe on every filesystem
/// (no `:`, `/`, `<`, `>`, spaces).
fn escape_unit_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() {
            out.push(byte as char);
        } else {
            out.push('_');
            out.push_str(&format!("{byte:02x}"));
        }
    }
    out
}

/// Encodes one CLI-provided key component (CR-link-04). `_` and `.` stay
/// readable (a target triple like `x86_64-pc-windows-msvc` keeps its shape),
/// and every other byte becomes `%` plus two hex digits, using `%` as the
/// escape marker: the mapping is injective, the component never contains a
/// path separator or `.`-only segment, and `-` survives as an unambiguous
/// field separator in [`key_prefix`].
fn escape_component(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || byte == b'_' {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push_str(&format!("{byte:02x}"));
        }
    }
    out
}

pub fn unit_key(body: &mir::BodyKey, fp: &str) -> String {
    format!(
        "{}_{:016x}_{}",
        escape_unit_path(&body.path),
        body.substs_fp,
        fp
    )
}

/// Verify a compact receipt before skipping the LLVM backend.
pub fn has_llvm_module(key: &str) -> bool {
    let hit = has_program(key, Backend::Llvm);
    if hit && incr_log() {
        eprintln!("incr: hit {key} (verified LLVM module)");
    }
    hit
}

/// Only a complete versioned receipt can authorize a skipped link.
pub fn has_program(key: &str, backend: Backend) -> bool {
    load(key).is_some_and(|bytes| bytes == backend.receipt())
}

pub fn load(key: &str) -> Option<Vec<u8>> {
    if policy::limit() == 0 {
        return None;
    }
    let path = cache_dir().join(key);
    if !path.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    policy::touch(&path);
    if incr_log() {
        eprintln!("incr: hit {key}");
    }
    Some(bytes)
}

pub fn store(key: &str, bytes: &[u8]) {
    let _ = policy::write(&cache_dir(), key, bytes, policy::limit());
    if incr_log() {
        eprintln!("incr: miss {key}");
    }
}

/// Directory for the Phase 44 build-action cache, beside the per-body cache in the
/// build's `target/tn_incr/actions`. The `build` crate owns the entry format; this
/// helper owns only the location.
pub fn action_dir() -> PathBuf {
    cache_dir().join("actions")
}

/// On-disk path of the persisted [`crate::session`](driver session) table
/// (`GenerationState` keys; the process-local fingerprint table is not
/// persisted, CR-driver-03).
pub fn session_path() -> PathBuf {
    cache_dir().join("session.json")
}

/// Zero disables generation reuse as well as program and object hits.
pub fn load_session() -> Option<String> {
    if policy::limit() == 0 {
        return None;
    }
    std::fs::read_to_string(session_path()).ok()
}

/// Publish the generation snapshot under the same budget as codegen.
pub fn save_session(bytes: &[u8]) {
    let _ = policy::write(&cache_dir(), "session.json", bytes, policy::limit());
}

fn incr_log() -> bool {
    std::env::var("TN_INCR_LOG")
        .map(|value| value == "1")
        .unwrap_or(false)
}

#[cfg(test)]
static CACHE_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_store_load() {
        let _lock = super::CACHE_TEST_LOCK.lock().unwrap();
        let key = "test_unit_0000000000000000_abc";
        store(key, b"object-bytes");
        assert_eq!(load(key), Some(b"object-bytes".to_vec()));
        let _ = std::fs::remove_file(cache_dir().join(key));
    }

    #[test]
    fn key_prefix_pins_the_compiler_build() {
        let a = key_prefix("x86_64", "", &[], 2);
        // Stable within one compiler binary, and tagged with its identity
        // (a rebuilt compiler changes the tag, so stale units are never reused).
        assert_eq!(a, key_prefix("x86_64", "", &[], 2));
        assert!(a.starts_with("x86_64--"), "{a}");
        assert!(a.matches('-').count() >= 4 && a.contains("-c"), "{a}");
    }

    #[test]
    fn key_prefix_is_filesystem_safe_and_injective() {
        // CR-link-04: the triple/cpu/feature strings come from the CLI verbatim;
        // they must not be able to add a path separator or `..` to the key, and
        // distinct fields must not collapse into one key.
        let prefix = key_prefix(
            "../../evil/x86_64",
            "a b",
            &[("we/ird".to_string(), true)],
            2,
        );
        for bad in ['/', '\\', ':', '<', '>', ' ', ',', '.'] {
            assert!(!prefix.contains(bad), "{bad:?} in {prefix}");
        }
        assert_ne!(
            key_prefix("a-b", "c", &[], 2),
            key_prefix("a", "b-c", &[], 2)
        );
        // The ordinary case stays readable and keeps the documented shape.
        let ordinary = key_prefix("x86_64", "", &[], 0);
        assert!(ordinary.starts_with("x86_64--"), "{ordinary}");
        assert!(ordinary.contains("-O0-"), "{ordinary}");
    }

    #[test]
    fn unit_key_separates_targets() {
        let full = |triple: &str, cpu: &str, feats: &[(&str, bool)], opt: u8| {
            let feats: Vec<(String, bool)> = feats
                .iter()
                .map(|(name, enabled)| ((*name).to_string(), *enabled))
                .collect();
            format!(
                "{}{}",
                key_prefix(triple, cpu, &feats, opt),
                unit_key(&mir::body_key("m::f", 0), "fp")
            )
        };
        // Triple separation (the brief's original pin).
        assert_ne!(full("x86_64", "", &[], 2), full("aarch64", "", &[], 2));
        // Opt-level separation.
        assert_ne!(full("x86_64", "", &[], 2), full("x86_64", "", &[], 1));
        // CPU separation at the same triple.
        assert_ne!(full("x86_64", "x", &[], 2), full("x86_64", "y", &[], 2));
        // Feature separation at the same triple/cpu/opt.
        assert_ne!(
            full("x86_64", "", &[("avx2", true)], 2),
            full("x86_64", "", &[("avx2", false)], 2)
        );
        // Feature flag order does not perturb keys.
        assert_eq!(
            full("x86_64", "", &[("avx2", true), ("fma", false)], 2),
            full("x86_64", "", &[("fma", false), ("avx2", true)], 2)
        );
    }

    #[test]
    fn unit_key_never_collides_on_separators() {
        // CR-link-01: mapping `::` to `__` made `a::b` and `a__b` share a key.
        let k1 = unit_key(&mir::body_key("a::b", 0), "fp");
        let k2 = unit_key(&mir::body_key("a__b", 0), "fp");
        assert_ne!(k1, k2);
        // The encoding is one filesystem-safe segment.
        let k3 = unit_key(&mir::body_key("m::g<T, U>", 0), "fp");
        for bad in [':', '/', '\\', '<', '>', ' ', ','] {
            assert!(!k3.contains(bad), "{bad:?} in {k3}");
        }
    }

    #[test]
    fn program_fingerprint_is_order_independent_and_separates_files() {
        let mut a = std::collections::HashMap::new();
        a.insert("m::a".to_string(), "fp-a".to_string());
        a.insert("m::b".to_string(), "fp-b".to_string());
        let mut b = std::collections::HashMap::new();
        b.insert("m::b".to_string(), "fp-b".to_string());
        b.insert("m::a".to_string(), "fp-a".to_string());
        assert_eq!(program_fingerprint(&a), program_fingerprint(&b));
        // A different fingerprint, a different path, or an extra file all change
        // the fold.
        let mut changed = a.clone();
        changed.insert("m::a".to_string(), "fp-a2".to_string());
        assert_ne!(program_fingerprint(&a), program_fingerprint(&changed));
        let mut renamed = a.clone();
        renamed.remove("m::a");
        renamed.insert("m::c".to_string(), "fp-a".to_string());
        assert_ne!(program_fingerprint(&a), program_fingerprint(&renamed));
        let mut extra = a.clone();
        extra.insert("m::c".to_string(), "fp-c".to_string());
        assert_ne!(program_fingerprint(&a), program_fingerprint(&extra));
    }

    #[test]
    fn backend_tags_keep_the_two_backends_apart() {
        assert!(is_backend_tag(b"c:object", Backend::C));
        assert!(!is_backend_tag(b"c:object", Backend::Llvm));
        assert!(is_backend_tag(b"llvm:ir", Backend::Llvm));
        assert!(!is_backend_tag(b"llvm:ir", Backend::C));
        // The tag alone is not an entry, and neither is an empty one.
        assert!(!is_backend_tag(b"c:", Backend::C));
        assert!(!is_backend_tag(b"", Backend::C));
        assert!(!is_backend_tag(b"", Backend::Llvm));
    }

    #[test]
    fn override_dir_is_honored() {
        let _lock = super::CACHE_TEST_LOCK.lock().unwrap();
        let prev = std::env::var("TN_INCR_DIR").ok();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(std::path::Path::parent)
            .expect("repo root")
            .join("target")
            .join("tn_tests")
            .join(format!("tn_incr_override_{}", std::process::id()));
        std::env::set_var("TN_INCR_DIR", &dir);
        assert_eq!(cache_dir(), dir);
        // Roundtrip through the override: no repo writes.
        let key = "override_probe_0000000000000000_x";
        store(key, b"bytes");
        assert_eq!(load(key), Some(b"bytes".to_vec()));
        let _ = std::fs::remove_file(dir.join(key));
        let _ = std::fs::remove_dir(&dir);
        restore_env("TN_INCR_DIR", prev);
    }

    #[test]
    fn root_resolution_finds_workspace_from_nested_cwd() {
        let _lock = super::CACHE_TEST_LOCK.lock().unwrap();
        let prev_dir = std::env::var("TN_INCR_DIR").ok();
        std::env::remove_var("TN_INCR_DIR");
        let prev_cwd = std::env::current_dir().unwrap();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(std::path::Path::parent)
            .expect("repo root")
            .join("target")
            .join("tn_tests")
            .join(format!("tn_incr_ws_{}", std::process::id()));
        let nested = root.join("a").join("b");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(root.join("Cargo.toml"), "[workspace]\nresolver = \"2\"\n").unwrap();
        std::env::set_current_dir(&nested).unwrap();
        assert_eq!(cache_dir(), root.join("target").join("tn_incr"));
        std::env::set_current_dir(&prev_cwd).unwrap();
        let _ = std::fs::remove_dir_all(&root);
        restore_env("TN_INCR_DIR", prev_dir);
    }

    fn restore_env(key: &str, prev: Option<String>) {
        match prev {
            Some(value) => std::env::set_var(key, value),
            None => std::env::remove_var(key),
        }
    }
}
