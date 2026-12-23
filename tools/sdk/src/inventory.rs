use super::*;
use std::{collections::HashMap, io::Read};

pub fn check(path: &Path) -> Result<fs::Metadata> {
    check_metadata(path, path.symlink_metadata()?)
}

fn check_metadata(path: &Path, m: fs::Metadata) -> Result<fs::Metadata> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            m.file_attributes() & 0x400 == 0,
            "reparse point {}",
            path.display()
        );
    }
    ensure!(
        m.is_file() || m.is_dir(),
        "unexpected entry {}",
        path.display()
    );
    Ok(m)
}

pub fn names(dir: &Path) -> Result<Vec<String>> {
    Ok(entries(dir)?.into_iter().map(|(name, _)| name).collect())
}

fn entries(dir: &Path) -> Result<Vec<(String, bool)>> {
    check(dir)?;
    let mut names = Vec::new();
    for entry in dir.read_dir()? {
        let e = entry?;
        // DirEntry already carries non-following metadata on Windows.
        let meta = check_metadata(&e.path(), e.metadata()?)?;
        let name = e
            .file_name()
            .into_string()
            .map_err(|_| anyhow::anyhow!("non UTF-8 entry"))?;
        names.push((name, meta.is_dir()));
    }
    names.sort();
    Ok(names)
}

fn inventory(dir: &Path, base: &str, files: &mut Map<String, Value>) -> Result<()> {
    let children = entries(dir)?;
    ensure!(!children.is_empty(), "empty directory {}", dir.display());
    for (name, is_dir) in children {
        let path = dir.join(&name);
        let key = format!("{base}{name}");
        if is_dir {
            inventory(&path, &format!("{key}/"), files)?
        } else {
            files.insert(key, digest(fs::File::open(path)?)?.into());
        }
    }
    Ok(())
}
pub fn manager(dir: &Path) -> Result<Value> {
    let mut files = Map::new();
    for tree in ["manager", "sdk"] {
        inventory(&dir.join(tree), &format!("{tree}/"), &mut files)?;
    }
    Ok(Value::Object(files))
}
pub fn sdk(dir: &Path, record: &Value) -> Result<()> {
    check(dir)?;
    let path = dir.join("phase63.json");
    check(&path)?;
    let bytes = fs::read(&path)?;
    ensure!(record["manifest"] == hash(&bytes), "SDK manifest mismatch");
    let manifest: Value = serde_json::from_slice(&bytes)?;
    let mut files = Map::new();
    inventory(dir, "", &mut files)?;
    files.remove("phase63.json");
    ensure!(
        files.contains_key(BIN) && manifest["sha256"] == Value::Object(files),
        "modified or unexpected SDK files in {}",
        dir.display()
    );
    Ok(())
}
pub fn verify(prefix: &Path, v: &str) -> Result<Value> {
    version(v)?;
    check(&prefix.join("versions"))?;
    let root = prefix.join("versions").join(v);
    ensure!(
        names(&root)? == ["receipt.json", "sdk"],
        "unexpected files in {}",
        root.display()
    );
    let r = json(&root.join("receipt.json"))?;
    ensure!(r["tag"] == format!("v{v}"), "version receipt mismatch");
    sdk(&root.join("sdk"), &r)?;
    Ok(r)
}

pub fn copy_tree(src: &Path, dst: &Path, links: bool) -> Result<()> {
    fs::create_dir_all(dst)?;
    for name in names(src)? {
        let input = src.join(&name);
        let output = dst.join(name);
        if input.is_dir() {
            copy_tree(&input, &output, links)?;
        } else if !links || fs::hard_link(&input, &output).is_err() {
            fs::copy(input, output)?;
        }
    }
    Ok(())
}

fn component(name: &str) -> Option<(&str, &str)> {
    let path = name.strip_prefix("share/typednative/native/")?;
    let (variant, member) = path.split_once('/').unwrap_or((path, ""));
    let (kind, key) = variant.trim_end_matches(".o").rsplit_once('-')?;
    (matches!(kind, "object" | "cares" | "tls-portable" | "tls-asm")
        && (kind == "object") == member.is_empty()
        && key.len() == 64
        && key.bytes().all(|c| c.is_ascii_hexdigit()))
    .then_some((kind, member))
}
pub fn extract(reader: impl Read, root: &Path) -> Result<()> {
    #[cfg(windows)]
    return std::thread::scope(|scope| {
        // Only independent regular files can be queued. Keep both memory and
        // outstanding writes bounded. Native hard-link sources stay synchronous.
        let mut writers = Vec::new();
        let mut workers = Vec::new();
        // At most 24 queued files of 64 KiB each. If no threads are available,
        // the extraction loop below writes all files itself.
        for _ in 0..3 {
            let (tx, rx) = std::sync::mpsc::sync_channel::<(PathBuf, Vec<u8>)>(8);
            let worker = std::thread::Builder::new().spawn_scoped(scope, move || {
                use std::io::Write;
                for (path, data) in rx {
                    fs::File::create_new(path)?.write_all(&data)?;
                }
                std::io::Result::Ok(())
            });
            if let Ok(worker) = worker {
                workers.push(worker);
                writers.push(tx);
            }
        }
        let result = extract_entries(reader, root, &writers);
        drop(writers);
        for worker in workers {
            worker
                .join()
                .map_err(|_| anyhow::anyhow!("SDK writer panicked"))??;
        }
        result
    });
    #[cfg(not(windows))]
    extract_entries(reader, root)
}

fn extract_entries(
    reader: impl Read,
    root: &Path,
    #[cfg(windows)] writers: &[std::sync::mpsc::SyncSender<(PathBuf, Vec<u8>)>],
) -> Result<()> {
    #[cfg(windows)]
    let mut next = 0;
    fs::create_dir(root)?;
    let mut sources = HashMap::new();
    let mut previous = PathBuf::new();
    for item in tar::Archive::new(reader).entries()? {
        let mut item = item?;
        let name = String::from_utf8(item.path_bytes().into_owned())?;
        ensure!(
            !name.contains(['\\', ':', '\0'])
                && name
                    .split('/')
                    .all(|s| !s.is_empty() && s != "." && s != ".." && !s.ends_with([' ', '.'])),
            "invalid archive path {name}"
        );
        let path = root.join(&name);
        let parent = path.parent().unwrap();
        if previous != parent {
            fs::create_dir_all(parent)?;
            previous = parent.to_owned();
        }
        let kind = item.header().entry_type();
        let mode = item.header().mode()?;
        if kind.is_hard_link() {
            let prior = item.link_name_bytes().context("missing link")?;
            let key = std::str::from_utf8(&prior)?;
            let src: &PathBuf = sources.get(key).context("unsafe link")?;
            ensure!(
                mode == 0o644 && item.size() == 0 && component(&name) == component(key),
                "wrong native component"
            );
            if fs::hard_link(src, &path).is_err() {
                let mut dest = fs::File::create_new(&path)?;
                std::io::copy(&mut fs::File::open(src)?, &mut dest)?;
            }
        } else {
            ensure!(kind.is_file(), "unexpected archive entry {name}");
            #[cfg(windows)]
            if !writers.is_empty() && item.size() <= 64 << 10 && component(&name).is_none() {
                let mut data = vec![0; item.size() as usize];
                item.read_exact(&mut data)?;
                writers[next]
                    .send((path, data))
                    .context("SDK writer stopped")?;
                next = (next + 1) % writers.len();
                continue;
            }
            let mut file = fs::File::create_new(&path)?;
            // Avoid thousands of small WriteFile calls for the LLVM DLLs.
            #[cfg(windows)]
            if item.size() > 8192 {
                use std::io::{BufWriter, Write};
                let mut dest = BufWriter::with_capacity(128 << 10, &mut file);
                std::io::copy(&mut item, &mut dest)?;
                dest.flush()?;
            } else {
                std::io::copy(&mut item, &mut file)?;
            }
            #[cfg(not(windows))]
            std::io::copy(&mut item, &mut file)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                file.set_permissions(fs::Permissions::from_mode(mode & 0o755))?;
            }
            if mode == 0o644 && component(&name).is_some() {
                sources.insert(name, path);
            }
        }
    }
    Ok(())
}

#[cfg(all(test, windows))]
#[test]
fn writer_failure_closes_a_full_queue() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut archive = tar::Builder::new(Vec::new());
    for _ in 0..80 {
        let mut header = tar::Header::new_gnu();
        header.set_mode(0o644);
        header.set_size(1);
        archive.append_data(&mut header, "same", &b"x"[..])?;
    }
    assert!(extract(&archive.into_inner()?[..], &tmp.path().join("sdk")).is_err());
    Ok(())
}

#[test]
fn repeated_directories_still_reject_duplicate_files() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    for duplicate in [false, true] {
        let mut archive = tar::Builder::new(Vec::new());
        for name in ["a/x", "a/y", "b/z", if duplicate { "a/y" } else { "a/w" }] {
            let mut header = tar::Header::new_gnu();
            header.set_mode(0o644);
            header.set_size(1);
            archive.append_data(&mut header, name, &b"x"[..])?;
        }
        let root = tmp.path().join(duplicate.to_string());
        let result = extract(&archive.into_inner()?[..], &root);
        if duplicate {
            assert!(result.is_err());
        } else {
            result?;
            let mut files = Map::new();
            inventory(&root, "", &mut files)?;
            assert_eq!(files.len(), 4);
            assert_eq!(files["a/w"], hash(b"x"));
        }
    }
    Ok(())
}

#[test]
fn only_native_members_can_share_storage() -> Result<()> {
    let a = format!(
        "share/typednative/native/cares-{}/include/a.h",
        "a".repeat(64)
    );
    let b = a.replace(&"a".repeat(64), &"b".repeat(64));
    for (target, valid) in [
        (&b, true),
        (&b.replace("a.h", "b.h"), false),
        (&String::from(BIN), false),
    ] {
        let mut tar = tar::Builder::new(Vec::new());
        let mut file = tar::Header::new_gnu();
        file.set_mode(0o644);
        file.set_size(4);
        tar.append_data(&mut file, &a, &b"test"[..])?;
        let mut link = tar::Header::new_gnu();
        link.set_entry_type(tar::EntryType::Link);
        link.set_mode(0o644);
        link.set_size(0);
        tar.append_link(&mut link, target, &a)?;
        let work = tempfile::tempdir()?;
        let root = work.path().join("sdk");
        let buf = tar.into_inner()?;
        let result = extract(&buf[..], &root);
        if valid {
            result?;
            assert_eq!(fs::read(root.join(target))?, b"test");
        } else {
            assert!(result.is_err());
        }
    }
    Ok(())
}
