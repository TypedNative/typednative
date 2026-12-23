use super::*;
use std::{collections::HashMap, io::Read};

pub fn check(path: &Path) -> Result<fs::Metadata> {
    let m = path.symlink_metadata()?;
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
    check(dir)?;
    let mut names = Vec::new();
    for entry in dir.read_dir()? {
        let e = entry?;
        check(&e.path())?;
        names.push(
            e.file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("non UTF-8 entry"))?,
        );
    }
    names.sort();
    Ok(names)
}

fn inventory(dir: &Path, base: &str, files: &mut Map<String, Value>) -> Result<()> {
    let children = names(dir)?;
    ensure!(!children.is_empty(), "empty directory {}", dir.display());
    for name in children {
        let path = dir.join(&name);
        let key = format!("{base}{name}");
        if path.is_dir() {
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
    fs::create_dir(root)?;
    let mut sources = HashMap::new();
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
        fs::create_dir_all(path.parent().unwrap())?;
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
            let mut file = fs::File::create_new(&path)?;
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
