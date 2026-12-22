//! Bound the compiler's own files, never arbitrary files in TN_INCR_DIR.
//! Writers serialize publication and eviction across compiler processes.
//! Readers see atomic replacements or a miss. Native hits are pinned in the
//! linker's private build directory until clang has finished.
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const DEFAULT_BYTES: u64 = 5_000_000_000;

fn parse_limit(value: Option<&str>) -> u64 {
    value.and_then(|s| s.parse().ok()).unwrap_or(DEFAULT_BYTES)
}

pub(super) fn limit() -> u64 {
    parse_limit(std::env::var("TN_INCR_MAX_BYTES").ok().as_deref())
}

fn digest(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit())
}

fn program(key: &str) -> bool {
    let Some((options, rest)) = key.split_once("-O") else {
        return false;
    };
    let Some((opt, rest)) = rest.split_once("-c") else {
        return false;
    };
    let Some((compiler, payload)) = rest.split_once('-') else {
        return false;
    };
    // Accept only exact compiler keys. A backup with a user suffix is not
    // ours, even if its name starts with a complete key.
    let Some((variant, hashes)) = payload.split_once('p') else {
        return false;
    };
    let (hashes, coverage) = hashes
        .split_once("cov1")
        .map_or((hashes, None), |(a, b)| (a, Some(b)));
    let (source, links) = hashes
        .split_once('l')
        .map_or((hashes, None), |(a, b)| (a, Some(b)));
    options.matches('-').count() == 2
        && options
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'%' | b'-' | b'_'))
        && variant.bytes().all(|c| c.is_ascii_alphanumeric())
        && opt.parse::<u8>().is_ok()
        && !compiler.is_empty()
        && compiler.bytes().all(|b| b.is_ascii_hexdigit())
        && (payload.starts_with("llvm") || payload.starts_with('c'))
        && digest(source)
        && links.is_none_or(digest)
        && coverage.is_none_or(digest)
}

// The original format was native-<unit>.<length>.o. New entries add a
// digest of the object bytes. Identical objects share one inode and one
// recency clock. Only hard links are allowed to join a digest group.
fn native(name: &str) -> Option<(&str, Option<&str>, u64)> {
    let (id, tail) = name
        .strip_prefix("native-")?
        .strip_suffix(".o")?
        .split_once('.')?;
    if !digest(id) {
        return None;
    }
    let (content, len) = match tail.split_once('.') {
        Some((hash, len)) if digest(hash) => (Some(hash), len),
        None => (None, tail),
        _ => return None,
    };
    Some((id, content, len.parse().ok()?))
}

// A module and its executable digest are useful only together. Count and
// evict them as a single entry, including old full-IR entries.
fn group(name: &str) -> Option<&str> {
    if let Some((_, hash, _)) = native(name) {
        return Some(hash.unwrap_or(name));
    }
    if name == "session.json" {
        return Some(name);
    }
    let key = name.strip_suffix('x').unwrap_or(name);
    program(key).then_some(key)
}

#[derive(Default)]
struct Entry {
    files: Vec<PathBuf>,
    used: Option<SystemTime>,
    size: u64,
}

// Reading the payload never needs to rewrite it. Set the access time
// explicitly since several filesystems disable automatic atime updates.
pub(super) fn touch(path: &Path) {
    if let Ok(file) = File::options().write(true).open(path) {
        let _ = file.set_times(fs::FileTimes::new().set_accessed(SystemTime::now()));
    }
}

/// Snapshot of the managed files in one incremental cache directory.
/// A program and its digest count as one entry. A native object shared
/// by several unit keys contributes its storage cost only once.
#[derive(Default, Debug)]
pub struct CacheStats {
    pub entries: usize,
    pub files: usize,
    pub native_objects: usize,
    pub logical_bytes: u64,
    pub unique_bytes: u64,
    pub stored_bytes: u64,
    pub limit_bytes: u64,
}

struct Inventory {
    entries: BTreeMap<String, Entry>,
    stats: CacheStats,
}

// TN_INCR_DIR may point to a folder containing unrelated user files.
// Only the compiler snapshot has this prefix. Never recurse into actions.
fn is_snapshot(path: &Path) -> bool {
    use std::io::Read;
    const PREFIX: &[u8] = br#"{"files":{"#;
    let mut bytes = [0; PREFIX.len()];
    File::open(path)
        .and_then(|mut file| file.read_exact(&mut bytes))
        .is_ok()
        && bytes == PREFIX
}

fn inventory(dir: &Path) -> io::Result<Inventory> {
    let mut entries = BTreeMap::<String, Entry>::new();
    let mut stats = CacheStats {
        limit_bytes: limit(),
        ..CacheStats::default()
    };
    let listing = match fs::read_dir(dir) {
        Ok(list) => list,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Inventory { entries, stats }),
        Err(e) => return Err(e),
    };
    for file in listing {
        let file = file?;
        let name = file.file_name();
        let Some(name) = name.to_str() else { continue };
        let Some(key) = group(name) else { continue };
        let meta = file.metadata()?;
        if !meta.is_file() || (name == "session.json" && !is_snapshot(&file.path())) {
            continue;
        }
        let entry = entries.entry(key.to_owned()).or_default();
        entry.used = entry
            .used
            .max(meta.modified().ok())
            .max(meta.accessed().ok());
        stats.files += 1;
        stats.logical_bytes += meta.len();
        if !digest(key) || entry.files.is_empty() {
            let stored = super::compression::stored_bytes(&file.path(), &meta);
            entry.size += stored;
            stats.stored_bytes += stored;
            stats.unique_bytes += meta.len();
            stats.native_objects += usize::from(name.starts_with("native-"));
        }
        entry.files.push(file.path());
    }
    stats.entries = entries.len();
    Ok(Inventory { entries, stats })
}

/// Read-only queries never create directories or take a writer lock.
pub fn stats() -> io::Result<CacheStats> {
    Ok(inventory(&super::cache_dir())?.stats)
}

/// Delete only files recognized by the eviction policy, never whole folders.
/// Keep the advisory lock itself so simultaneous writers use the same inode.
pub fn clean() -> io::Result<CacheStats> {
    let dir = super::cache_dir();
    if !dir.try_exists()? {
        return stats();
    }
    let meta = fs::symlink_metadata(&dir)?;
    if !meta.is_dir() || meta.is_symlink() {
        return Err(io::Error::other("expected a cache directory, not a link"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(io::Error::other("refusing to clean a reparse point"));
        }
    }
    let preview = inventory(&dir)?.stats;
    if preview.files == 0 {
        return Ok(preview);
    }
    let _lock = locked(&dir)?;
    let Inventory { entries, stats } = inventory(&dir)?;
    for file in entries.into_values().flat_map(|entry| entry.files) {
        fs::remove_file(&file)
            .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", file.display())))?;
    }
    Ok(stats)
}

fn trim(dir: &Path, max: u64) -> io::Result<()> {
    let Inventory { entries, stats } = inventory(dir)?;
    let mut total = stats.stored_bytes;
    if total <= max {
        return Ok(());
    }
    let mut entries: Vec<_> = entries.into_values().collect();
    entries.sort_by_key(|e| e.used);
    for entry in entries {
        if total <= max {
            break;
        }
        let mut removed = true;
        for path in entry.files {
            removed &= fs::remove_file(path).is_ok();
        }
        if removed {
            total -= entry.size;
        }
    }
    Ok(())
}

pub(super) fn locked(dir: &Path) -> io::Result<File> {
    fs::create_dir_all(dir)?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(".tn-incr.lock"))?;
    lock.lock()?;
    Ok(lock)
}

pub(super) fn atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() == bytes.len() as u64)
        && fs::read(path).is_ok_and(|old| old == bytes)
    {
        touch(path);
        return Ok(());
    }
    let temp = path.with_file_name(format!(".tn-{}.tmp", crate::unique_name()));
    let result = fs::write(&temp, bytes).and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

pub(super) fn write(dir: &Path, key: &str, bytes: &[u8], max: u64) -> io::Result<()> {
    let _lock = locked(dir)?;
    if max > 0 && bytes.len() as u64 <= max {
        atomic(&dir.join(key), bytes)?;
    }
    trim(dir, max)
}

pub(super) fn program_pair(
    dir: &Path,
    key: &str,
    tag: &[u8],
    hash: &[u8],
    max: u64,
) -> io::Result<()> {
    let _lock = locked(dir)?;
    atomic(&dir.join(key), tag)?;
    atomic(&dir.join(super::artifact_key(key)), hash)?;
    trim(dir, max)
}

pub(crate) fn pin(key: &str, dest: &Path) -> Option<PathBuf> {
    if limit() == 0 {
        return None;
    }
    pin_in(&super::cache_dir(), key, dest)
}

fn pin_in(dir: &Path, key: &str, dest: &Path) -> Option<PathBuf> {
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let name = entry.file_name();
        let Some((id, hash, len)) = name.to_str().and_then(native) else {
            continue;
        };
        if key.strip_prefix("native-") != Some(id) {
            continue;
        }
        let path = entry.path();
        let meta = entry.metadata().ok()?;
        if !meta.is_file() || len == 0 || meta.len() != len {
            continue;
        }
        if let Some(expected) = hash {
            let bytes = fs::read(&path).ok()?;
            if super::binary_digest(&bytes) != expected {
                continue;
            }
        }
        // Never pass an evictable path to clang. A retained build must also
        // be editable without mutating the cache through a hard link.
        if std::env::var_os("TN_KEEP_BUILD").is_some() || fs::hard_link(&path, dest).is_err() {
            fs::copy(&path, dest).ok()?;
        }
        touch(&path);
        return Some(dest.to_owned());
    }
    None
}

pub(crate) fn publish(key: &str, obj: &Path) -> io::Result<()> {
    publish_in(&super::cache_dir(), key, obj, limit())
}

fn publish_in(dir: &Path, key: &str, obj: &Path, max: u64) -> io::Result<()> {
    let meta = fs::metadata(obj)?;
    let len = meta.len();
    if len == 0 || super::compression::stored_bytes(obj, &meta) > max {
        return Ok(());
    }
    let bytes = fs::read(obj)?;
    let hash = super::binary_digest(&bytes);
    let _lock = locked(dir)?;
    let suffix = format!(".{hash}.{len}.o");
    let target = dir.join(format!("{key}{suffix}"));
    if fs::symlink_metadata(&target).is_ok_and(|m| m.is_file())
        && fs::read(&target).is_ok_and(|v| v == bytes)
    {
        touch(&target);
        return trim(dir, max);
    }
    let mut duplicate = None;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let raw = entry.file_name();
        let Some(name) = raw.to_str() else { continue };
        if !name.ends_with(&suffix) || native(name).is_none() || !entry.file_type()?.is_file() {
            continue;
        }
        if fs::read(entry.path()).is_ok_and(|v| v == bytes) {
            duplicate = Some(entry.path());
            break;
        }
    }
    // A broken file with the same name must not prevent repair.
    if fs::symlink_metadata(&target).is_ok_and(|m| m.is_file()) {
        fs::remove_file(&target)?;
    }
    // Publication is atomic. The scratch object was closed by clang and is
    // only read until the linker drops its private build directory.
    if let Some(existing) = duplicate {
        if fs::hard_link(&existing, &target).is_err() {
            // No hard links: charge a separate, legacy-format copy.
            let _ = crate::publish_runtime(obj, dir, key);
        }
        touch(&existing);
    } else if std::env::var_os("TN_KEEP_BUILD").is_some() || fs::hard_link(obj, &target).is_err() {
        atomic(&target, &bytes)?;
    }
    trim(dir, max)
}

#[cfg(test)]
mod tests {
    use super::*;
    use test_support::scratch::Scratch;
    fn key(n: u32) -> String {
        format!("---O0-c123-llvmgp{n:064x}")
    }
    #[test]
    fn access_protects_both_parts_of_an_older_entry() {
        let dir = Scratch::new("tn_cache_lru");
        for i in 1..=2 {
            for part in [key(i), format!("{}x", key(i))] {
                let path = dir.join(part);
                let file = File::create(&path).unwrap();
                file.set_len(4).unwrap();
                drop(file);
                let past =
                    SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(i as u64 * 86400);
                File::options()
                    .write(true)
                    .open(path)
                    .unwrap()
                    .set_times(fs::FileTimes::new().set_accessed(past).set_modified(past))
                    .unwrap();
            }
        }
        let path = dir.join(key(1));
        let before = fs::metadata(&path).unwrap().modified().unwrap();
        touch(&path);
        trim(&dir, 8).unwrap();
        assert_eq!(fs::metadata(path).unwrap().modified().unwrap(), before);
        assert!(dir.join(format!("{}x", key(1))).exists());
        assert!(!dir.join(key(2)).exists());
        assert!(!dir.join(format!("{}x", key(2))).exists());
    }

    #[test]
    fn limits_only_managed_entries() {
        assert_eq!(parse_limit(None), 5_000_000_000);
        assert_eq!(parse_limit(Some("bad")), DEFAULT_BYTES);
        assert_eq!(parse_limit(Some("0")), 0);
        let dir = Scratch::new("tn_budget");
        fs::write(dir.join("user.txt"), b"keep").unwrap();
        fs::create_dir(dir.join("actions")).unwrap();
        fs::write(dir.join("actions/a"), b"keep").unwrap();
        write(&dir, &key(1), b"1234", 4).unwrap();
        write(&dir, &key(2), b"12345", 4).unwrap();
        assert!(dir.join(key(1)).exists());
        assert!(!dir.join(key(2)).exists());
        write(&dir, "session.json", b"{}", 0).unwrap();
        assert!(!dir.join(key(1)).exists());
        assert!(!dir.join("session.json").exists());
        assert!(dir.join("user.txt").exists());
        assert!(dir.join("actions/a").exists());
    }

    #[test]
    fn aliases_share_payload_and_survive_eviction_while_linking() {
        let dir = Scratch::new("tn_dedup_objects");
        let a = format!("native-{:064x}", 1);
        let b = format!("native-{:064x}", 2);
        let raw = dir.join("input.o");
        let other = dir.join("other.o");
        fs::write(&raw, b"object").unwrap();
        fs::write(&other, b"object").unwrap();
        publish_in(&dir, &a, &raw, 6).unwrap();
        publish_in(&dir, &b, &other, 6).unwrap();
        let first = dir.join("pinned1.o");
        let second = dir.join("pinned2.o");
        assert!(pin_in(&dir, &a, &first).is_some());
        assert!(pin_in(&dir, &b, &second).is_some());
        let names: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_str().and_then(native).is_some())
            .collect();
        assert_eq!(names.len(), 2);
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(
                names[0].metadata().unwrap().ino(),
                names[1].metadata().unwrap().ino()
            );
        }
        trim(&dir, 5).unwrap();
        assert!(names.iter().all(|e| !e.path().exists()));
        assert_eq!(fs::read(first).unwrap(), b"object");
        assert_eq!(fs::read(second).unwrap(), b"object");
    }

    #[test]
    fn binary_objects_are_byte_exact_and_damage_is_a_miss() {
        let dir = Scratch::new("tn_raw_cache");
        assert_ne!(
            super::super::binary_digest(b"\r\n"),
            super::super::binary_digest(b"\n")
        );
        let id = format!("native-{:064x}", 3);
        let raw = dir.join("input.o");
        fs::write(&raw, b"abcdef").unwrap();
        publish_in(&dir, &id, &raw, 6).unwrap();
        let corrupt = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .find(|e| e.file_name().to_str().and_then(native).is_some())
            .unwrap();
        fs::write(corrupt.path(), b"broken").unwrap();
        assert!(pin_in(&dir, &id, &dir.join("bad.o")).is_none());
        let fresh = dir.join("fresh.o");
        fs::write(&fresh, b"abcdef").unwrap();
        publish_in(&dir, &id, &fresh, 6).unwrap();
        assert!(pin_in(&dir, &id, &dir.join("good.o")).is_some());
    }

    #[test]
    fn competing_writers_keep_whole_program_pairs_under_budget() {
        let scratch = Scratch::new("tn_cache_writers");
        let dir = scratch.path();
        std::thread::scope(|scope| {
            for i in 0..8 {
                scope.spawn(move || {
                    program_pair(dir, &key(i), b"llvm:1", &[i as u8; 64], 140).unwrap()
                });
            }
        });
        let mut retained = 0;
        for i in 0..8 {
            let path = dir.join(key(i));
            let marker = dir.join(format!("{}x", key(i)));
            assert_eq!(path.exists(), marker.exists());
            if path.exists() {
                assert_eq!(fs::read(path).unwrap(), b"llvm:1");
                assert_eq!(fs::read(marker).unwrap(), [i as u8; 64]);
                retained += 1;
            }
        }
        assert_eq!(retained, 2);
    }

    #[test]
    fn manages_compiler_keys_only() {
        let id = key(1);
        let covered = format!("{id}l{:064x}cov1{:064x}", 2, 3);
        assert_eq!(group(&format!("{covered}x")), Some(covered.as_str()));
        assert_eq!(group(&format!("{id}.bak")), None);
        assert_eq!(group("native-not-a-key.100.o"), None);
        let old = format!("native-{:064x}.100.o", 1);
        assert_eq!(group(&old), Some(old.as_str()));
    }
}
