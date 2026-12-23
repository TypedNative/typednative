use super::*;

pub struct Lock(PathBuf);
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.0);
    }
}
pub fn lock(prefix: &Path) -> Result<Lock> {
    let name = prefix
        .file_name()
        .context("expected a dedicated directory")?;
    let parent = prefix.parent().unwrap();
    let mut parents = parent.ancestors().collect::<Vec<_>>();
    parents.reverse();
    for dir in parents {
        if !dir.exists() {
            fs::create_dir(dir)?;
        }
        inventory::check(dir)?;
    }
    if prefix.try_exists()? {
        inventory::check(prefix)?;
    }
    let path = parent.join(format!(".{}.install-lock", name.to_string_lossy()));
    fs::create_dir(&path).context("cannot acquire installer lock")?;
    Ok(Lock(path))
}

#[cfg(unix)]
fn edit_path(bin: &Path, remove: bool) -> Result<bool> {
    use std::os::unix::fs::PermissionsExt;
    let profile = PathBuf::from(env::var("HOME")?).join(".profile");
    let dir = bin.to_str().context("invalid path")?;
    ensure!(!dir.contains([':', '\n', '\r']), "invalid SDK path");
    let q = if dir
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"_@%+=,./-".contains(&b))
    {
        dir.to_owned()
    } else {
        format!("'{}'", dir.replace('\'', "'\"'\"'"))
    };
    let block=format!("\n# TypedNative SDK\ncase \":$PATH:\" in\n  *:{q}:*) ;;\n  *) export PATH={q}:\"$PATH\" ;;\nesac\n");
    let (old, mode) = match profile.symlink_metadata() {
        Ok(m) => {
            ensure!(m.is_file(), "expected a regular profile");
            (fs::read_to_string(&profile)?, m.permissions())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            (String::new(), fs::Permissions::from_mode(0o600))
        }
        Err(e) => return Err(e.into()),
    };
    if old.contains(&block) != remove {
        return Ok(false);
    }
    let new = if remove {
        old.replacen(&block, "", 1)
    } else {
        old + &block
    };
    let mut file = tempfile::NamedTempFile::new_in(profile.parent().unwrap())?;
    file.write_all(new.as_bytes())?;
    file.as_file().set_permissions(mode)?;
    file.persist(profile)?;
    Ok(true)
}
#[cfg(windows)]
fn edit_path(bin: &Path, remove: bool) -> Result<bool> {
    use winreg::{enums::*, RegKey, RegValue};
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags("Environment", KEY_QUERY_VALUE | KEY_SET_VALUE)?;
    let dir = bin.to_str().context("invalid path")?;
    ensure!(!dir.contains([';', '%']), "invalid SDK path");
    let (old, kind) = match key.get_raw_value("Path") {
        Ok(raw) => {
            ensure!(
                matches!(raw.vtype, REG_SZ | REG_EXPAND_SZ) && raw.bytes.len() % 2 == 0,
                "invalid user PATH"
            );
            let units: Vec<_> = raw
                .bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|v| u16::from_le_bytes(*v))
                .collect();
            (
                String::from_utf16(&units)?
                    .trim_end_matches('\0')
                    .to_owned(),
                raw.vtype,
            )
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (String::new(), REG_EXPAND_SZ),
        Err(e) => return Err(e.into()),
    };
    let mut parts: Vec<_> = if old.is_empty() {
        vec![]
    } else {
        old.split(';').collect()
    };
    if remove {
        if let Some(n) = parts.iter().position(|p| *p == dir) {
            parts.remove(n);
        } else {
            return Ok(false);
        }
    } else if parts
        .iter()
        .any(|p| p.trim_matches('"').eq_ignore_ascii_case(dir))
    {
        return Ok(false);
    } else {
        parts.insert(0, dir);
    }
    if parts.is_empty() {
        key.delete_value("Path")?;
    } else {
        let bytes = parts
            .join(";")
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        key.set_raw_value("Path", &RegValue { bytes, vtype: kind })?;
    }
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
    };
    // SAFETY: the nul-terminated wide string has static lifetime. No output is requested.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            windows_sys::w!("Environment") as isize,
            SMTO_ABORTIFHUNG,
            1500,
            std::ptr::null_mut(),
        );
    }
    Ok(true)
}

fn validate(prefix: &Path) -> Result<Value> {
    let entries = inventory::names(prefix)?;
    let record = json(&prefix.join("receipt.json"))?;
    ensure!(
        record["prefix"].as_str().map(Path::new) == Some(prefix) && record["path"].is_boolean(),
        "receipt mismatch"
    );
    if entries == ["receipt.json", "sdk"] {
        ensure!(record.get("format").is_none(), "invalid legacy receipt");
        version(
            record["tag"]
                .as_str()
                .and_then(|s| s.strip_prefix('v'))
                .context("missing SDK tag")?,
        )?;
        inventory::sdk(&prefix.join("sdk"), &record)?;
    } else {
        ensure!(
            entries == ["active", "manager", "receipt.json", "sdk", "versions"]
                && matches!(record["format"].as_u64(), Some(2 | 3)),
            "unrecognized installation"
        );
        ensure!(
            inventory::manager(prefix)? == record["files"],
            "manager receipt mismatch"
        );
        let versions = installed(prefix)?;
        ensure!(
            versions.contains(&active(prefix)?),
            "missing active version"
        );
        for v in versions {
            inventory::verify(prefix, &v)?;
        }
    }
    Ok(record)
}
fn bundle(root: &Path, cc: &Path) -> Result<()> {
    let cc = fs::canonicalize(cc)?;
    let query = |arg: &str| -> Result<String> {
        let out = Command::new(&cc).arg(arg).output()?;
        ensure!(out.status.success(), "Clang query failed");
        Ok(String::from_utf8(out.stdout)?.trim().into())
    };
    let triple = query("-dumpmachine")?;
    ensure!(
        triple.starts_with("x86_64-")
            && triple.contains(if cfg!(windows) {
                "windows-msvc"
            } else {
                "linux-gnu"
            }),
        "incompatible Clang"
    );
    let resource = PathBuf::from(query("-print-resource-dir")?);
    ensure!(
        resource.is_absolute() && resource.join("include/stddef.h").is_file(),
        "missing Clang headers"
    );
    let bin = root.join("manager/native/bin");
    fs::create_dir_all(&bin)?;
    let copy = bin.join(format!("clang{}", env::consts::EXE_SUFFIX));
    fs::copy(&cc, &copy)?;
    let headers = bin
        .parent()
        .unwrap()
        .join("lib/clang")
        .join(resource.file_name().unwrap())
        .join("include");
    inventory::copy_tree(&resource.join("include"), &headers, false)?;
    let linker = cc.with_file_name("lld-link.exe");
    if cfg!(windows) && linker.is_file() {
        fs::copy(linker, bin.join("lld-link.exe"))?;
    }
    let relocated = Command::new(copy).arg("-print-resource-dir").output()?;
    ensure!(
        relocated.status.success()
            && fs::canonicalize(
                Path::new(String::from_utf8(relocated.stdout)?.trim()).join("include")
            )? == fs::canonicalize(headers)?,
        "Clang is not relocatable"
    );
    Ok(())
}

fn migrate(prefix: &Path, stage: &Path, state: &Value) -> Result<()> {
    if state["format"] == 2 {
        inventory::copy_tree(&prefix.join("versions"), &stage.join("versions"), true)?;
        let native = prefix.join("manager/native");
        if native.exists() {
            inventory::copy_tree(&native, &stage.join("manager/native"), true)?;
        }
        select(stage, &active(prefix)?)?;
    } else {
        let v = &state["tag"].as_str().context("invalid legacy receipt")?[1..];
        version(v)?;
        let dir = stage.join("versions").join(v);
        inventory::copy_tree(&prefix.join("sdk"), &dir.join("sdk"), true)?;
        let r =
            json!({"tag":state["tag"],"revision":state["revision"],"manifest":state["manifest"]});
        fs::write(dir.join("receipt.json"), serde_json::to_vec(&r)?)?;
        inventory::verify(stage, v)?;
        select(stage, v)?;
    }
    Ok(())
}

fn activate(prefix: &Path, stage: Option<&Path>, old: bool, change_path: bool) -> Result<()> {
    let backup = tempfile::tempdir_in(prefix.parent().unwrap())?.keep();
    let saved = backup.join("previous");
    let bin = prefix.join("sdk").join("bin");
    let result = (|| -> Result<()> {
        if old {
            fs::rename(prefix, &saved)?;
        }
        if let Some(src) = stage {
            fs::rename(src, prefix)?;
        }
        if change_path {
            let changed = edit_path(&bin, stage.is_none())?;
            if !changed && stage.is_some() {
                // An existing user entry must survive removal.
                let receipt = prefix.join("receipt.json");
                let mut state = json(&receipt)?;
                state["path"] = false.into();
                fs::write(receipt, serde_json::to_vec(&state)?)?;
            }
        }
        Ok(())
    })();
    if result.is_err() {
        if let Some(src) = stage {
            if !src.exists() && prefix.exists() {
                fs::rename(prefix, src)?;
            }
        }
        if saved.exists() {
            fs::rename(&saved, prefix)
                .with_context(|| format!("restore manually from {}", saved.display()))?;
        }
    }
    fs::remove_dir_all(backup)?;
    result
}

pub fn default_prefix() -> Result<PathBuf> {
    Ok(if cfg!(windows) {
        PathBuf::from(env::var("LOCALAPPDATA")?)
            .join("TypedNative")
            .join("managed")
    } else {
        PathBuf::from(env::var("HOME")?).join(".local/share/typednative/managed")
    })
}

pub fn run(exe: &Path, args: &[String]) -> Result<i32> {
    run_with_progress(exe, args, &|_| {})
}

pub fn run_with_progress(
    exe: &Path,
    args: &[String],
    progress: &dyn Fn(&'static str),
) -> Result<i32> {
    let action = args.first().map(String::as_str).unwrap_or("--help");
    if action == "--zstd-license" {
        print!("{}", include_str!("../../../third_party/zstd/LICENSE"));
        return Ok(0);
    }
    if matches!(action, "--help" | "-h") {
        println!("tn-sdk install|update|migrate|uninstall [--prefix DIR] [--version vX.Y.Z] [--offline DIR] [--no-path] [--bundle-clang FILE]");
        #[cfg(windows)]
        println!("Double-click or run tn-sdk --gui [--prefix DIR] [--offline DIR] [--no-path]");
        println!("Show the bundled Zstandard license with --zstd-license");
        return Ok(0);
    }
    ensure!(
        matches!(action, "install" | "update" | "migrate" | "uninstall"),
        "invalid installer command"
    );
    let (mut prefix, mut offline, mut clang, mut requested, mut no_path) =
        (None, None, None, "latest", false);
    let mut opts = args[1..].iter();
    while let Some(flag) = opts.next() {
        if flag == "--no-path" && action == "install" {
            no_path = true;
            continue;
        }
        let arg = opts.next().context("missing option value")?;
        match flag.as_str() {
            "--prefix" => prefix = Some(PathBuf::from(arg)),
            "--offline" if matches!(action, "install" | "update") => offline = Some(Path::new(arg)),
            "--version" if matches!(action, "install" | "update") => {
                requested = arg.strip_prefix('v').unwrap_or(arg)
            }
            "--bundle-clang" if matches!(action, "install" | "migrate") => {
                clang = Some(Path::new(arg))
            }
            _ => bail!("invalid option {flag}"),
        }
    }
    let prefix = match prefix {
        Some(p) => {
            ensure!(
                !p.as_os_str().is_empty()
                    && !p.components().any(|c| c == std::path::Component::ParentDir),
                "invalid prefix"
            );
            std::path::absolute(p)?
        }
        None => default_prefix()?,
    };
    #[cfg(windows)]
    let prefix = PathBuf::from(
        prefix
            .to_str()
            .context("invalid prefix")?
            .replace('/', "\\"),
    );
    let _guard = lock(&prefix)?;
    let old = prefix.exists();
    let state = if old { validate(&prefix)? } else { Value::Null };
    if action == "uninstall" {
        if old {
            activate(&prefix, None, true, state["path"] == true)?;
        }
        return Ok(0);
    }
    ensure!(old || action == "install", "no SDK installation");
    let v = if state["format"] == 3 {
        ensure!(clang.is_none(), "Clang already configured");
        if action == "migrate" {
            return Ok(0);
        }
        install(
            &prefix,
            requested,
            offline,
            action == "update",
            false,
            progress,
        )?
    } else {
        let work = tempfile::tempdir_in(prefix.parent().unwrap())?;
        let stage = work.path().join("new");
        fs::create_dir_all(stage.join("versions"))?;
        fs::create_dir_all(stage.join("sdk/bin"))?;
        fs::create_dir_all(stage.join("manager"))?;
        fs::copy(exe, stage.join("sdk").join(BIN))?;
        fs::write(stage.join("manager/version"), "3\n")?;
        if old {
            migrate(&prefix, &stage, &state)?;
        }
        if let Some(cc) = clang {
            ensure!(state["format"] != 2, "cannot change bundled Clang");
            bundle(&stage, cc)?;
        }
        let v = if action == "migrate" {
            active(&stage)?
        } else {
            install(&stage, requested, offline, old, !old, progress)?
        };
        let path = if old { state["path"] == true } else { !no_path };
        let record =
            json!({"prefix":prefix,"path":path,"format":3,"files":inventory::manager(&stage)?});
        fs::write(stage.join("receipt.json"), serde_json::to_vec(&record)?)?;
        activate(&prefix, Some(&stage), old, !old && path)?;
        v
    };
    progress("Running tn doctor to check your toolchain...");
    println!("SDK launcher {}", prefix.join("sdk").join(BIN).display());
    let work = tempfile::tempdir()?;
    let status = Command::new(prefix.join("sdk").join(BIN))
        .arg(format!("+{v}"))
        .arg("doctor")
        .current_dir(work.path())
        .status()?;
    Ok(i32::from(!status.success()))
}

#[test]
fn failed_swap_restores_entire_prefix() -> Result<()> {
    let work = tempfile::tempdir()?;
    let prefix = work.path().join("managed");
    fs::create_dir(&prefix)?;
    fs::write(prefix.join("active"), "0.0.1")?;
    let stage = work.path().join("missing");
    assert!(activate(&prefix, Some(&stage), true, false).is_err());
    assert_eq!(active(&prefix)?, "0.0.1");
    Ok(())
}
