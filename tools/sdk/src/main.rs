//! Native installer and versioned tn launcher.
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
};
#[cfg(windows)]
mod gui;
mod inventory;
mod release;
mod setup;
mod vscode;
mod zstd;

const BIN: &str = if cfg!(windows) {
    "bin/tn.exe"
} else {
    "bin/tn"
};
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn digest(mut r: impl Read) -> Result<String> {
    let mut h = Sha256::new();
    std::io::copy(&mut r, &mut h)?;
    Ok(format!("{:x}", h.finalize()))
}
fn json(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
fn version(s: &str) -> Result<[u64; 3]> {
    let err = "expected exact SDK version X.Y.Z";
    let mut parts = s.split('.');
    let mut result = [0; 3];
    for n in &mut result {
        let x = parts.next().context(err)?;
        *n = x.parse().context(err)?;
        ensure!(n.to_string() == x, err);
    }
    ensure!(parts.next().is_none(), err);
    Ok(result)
}
fn active(prefix: &Path) -> Result<String> {
    let path = prefix.join("active");
    inventory::check(&path)?;
    let v = fs::read_to_string(path)?.trim().to_owned();
    version(&v)?;
    Ok(v)
}
fn installed(prefix: &Path) -> Result<Vec<String>> {
    let mut versions = inventory::names(&prefix.join("versions"))?;
    for v in &versions {
        version(v)?;
    }
    versions.sort_by_key(|v| version(v).unwrap());
    Ok(versions)
}
fn select(prefix: &Path, v: &str) -> Result<()> {
    version(v)?;
    let mut f = tempfile::NamedTempFile::new_in(prefix)?;
    writeln!(f, "{v}")?;
    f.as_file().sync_all()?;
    f.persist(prefix.join("active"))?;
    Ok(())
}
fn compiler(prefix: &Path, v: &str) -> PathBuf {
    prefix.join("versions").join(v).join("sdk").join(BIN)
}
fn selection(prefix: &Path, args: &[String]) -> Result<(String, &'static str)> {
    if let Some(v) = args.first().and_then(|a| a.strip_prefix('+')) {
        version(v)?;
        return Ok((v.into(), "explicit"));
    }
    let mut dir = env::current_dir()?;
    if matches!(
        args.first().map(String::as_str),
        Some("check" | "build" | "run" | "test" | "fmt" | "lint")
    ) {
        if let Some(path) = args
            .iter()
            .take_while(|a| *a != "--")
            .find(|a| a.ends_with(".tn") && Path::new(a).is_file())
        {
            dir = fs::canonicalize(path)?;
            dir.pop();
        }
    }
    for parent in dir.ancestors() {
        let path = parent.join("package.tn.json");
        if path.is_file() {
            let data = json(&path)?;
            ensure!(data.is_object(), "invalid project manifest");
            if let Some(sdk) = data.get("sdk") {
                let v = sdk.as_str().context("invalid SDK pin")?;
                version(v)?;
                return Ok((v.into(), "project"));
            }
            if let Some(req) = data["compiler"].as_str() {
                let req = req.trim();
                let v = req
                    .strip_prefix("==")
                    .or_else(|| req.strip_prefix('='))
                    .unwrap_or(req)
                    .trim();
                if version(v).is_ok() {
                    return Ok((v.into(), "project"));
                }
            }
            break;
        }
    }
    Ok((active(prefix)?, "global"))
}
fn command(prefix: &Path, v: &str) -> Result<Command> {
    let binary = compiler(prefix, v);
    ensure!(binary.is_file(), "missing SDK {v}. Run tn sdk install {v}");
    let mut cmd = Command::new(binary);
    let native = prefix.join("manager/native/bin");
    if native.parent().unwrap().exists() {
        ensure!(
            native
                .join(format!("clang{}", env::consts::EXE_SUFFIX))
                .is_file(),
            "incomplete bundled Clang"
        );
        let old = env::var_os("PATH").unwrap_or_default();
        cmd.env(
            "PATH",
            env::join_paths(std::iter::once(native).chain(env::split_paths(&old)))?,
        );
    }
    Ok(cmd)
}
fn launch(prefix: &Path, args: &[String]) -> Result<i32> {
    if matches!(args.first().map(String::as_str), Some("--help" | "-h")) {
        println!("Managed launcher: tn [+X.Y.Z] COMMAND or tn sdk --help");
    }
    if args.first().is_some_and(|s| s == "sdk") {
        return manage(prefix, &args[1..]);
    }
    let (v, source) = selection(prefix, args)?;
    let args = if source == "explicit" {
        &args[1..]
    } else {
        args
    };
    let mut cmd = command(prefix, &v)?;
    if args.first().is_some_and(|s| s == "doctor") {
        let machine = args.iter().any(|s| s == "--json");
        if !machine {
            println!("SDK {v} ({source}) {}", compiler(prefix, &v).display());
        }
        if v == "0.0.1"
            && !String::from_utf8_lossy(&command(prefix, &v)?.arg("--help").output()?.stdout)
                .contains("doctor ")
        {
            let work = tempfile::tempdir()?;
            fs::write(work.path().join("probe.tn"), "function main(): void {}\n")?;
            let output = cmd
                .current_dir(work.path())
                .env("TN_DAEMON", "0")
                .env("TN_RUNTIME_CACHE_DIR", work.path().join("rt"))
                .args(["build", "probe.tn", "-o", "probe.exe"])
                .output()?;
            let ok = output.status.success() && work.path().join("probe.exe").is_file();
            if machine {
                println!(
                    "{}",
                    json!({
                      "version":v,"source":source,"host":release::TARGET,"legacy":true,"ok":ok,
                      "error":(!ok).then(||String::from_utf8_lossy(&output.stderr))
                    })
                );
            } else if !ok {
                eprintln!("{}", String::from_utf8_lossy(&output.stderr));
            } else {
                println!("Native compilation succeeded");
            }
            return Ok(i32::from(!ok));
        }
    }
    cmd.args(args);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        Err(cmd.exec().into())
    }
    #[cfg(windows)]
    {
        Ok(cmd.status()?.code().unwrap_or(1))
    }
}
fn install(
    prefix: &Path,
    requested: &str,
    offline: Option<&Path>,
    update: bool,
    initial: bool,
    progress: &dyn Fn(&'static str),
) -> Result<String> {
    let v = if requested == "latest" {
        ensure!(
            offline.is_none(),
            "offline installation requires an exact version"
        );
        release::available()?.remove(0)
    } else {
        requested.into()
    };
    let n = version(&v)?;
    if update {
        ensure!(
            n >= version(&active(prefix)?)?,
            "refusing downgrade, use tn sdk use instead"
        );
    }
    progress("Checking the release signature and signed Git tag...");
    let release = release::Release::verify(&v, offline)?;
    let versions = prefix.join("versions");
    inventory::check(&versions)?;
    let dest = versions.join(&v);
    if dest.try_exists()? {
        progress("Checking installed files...");
        ensure!(
            inventory::verify(prefix, &v)? == release.receipt,
            "release changed under the same tag"
        );
    } else {
        let work = tempfile::tempdir_in(prefix.parent().unwrap())?;
        let new = work.path().join("new");
        fs::create_dir(&new)?;
        let sdk = new.join("sdk");
        progress("Verifying and unpacking the SDK...");
        release.unpack(&sdk, offline)?;
        let output = Command::new(sdk.join(BIN))
            .arg("--version")
            .current_dir(work.path())
            .output()?;
        ensure!(
            output.status.success()
                && String::from_utf8(output.stdout)?.trim() == format!("tn {v}"),
            "compiler version mismatch"
        );
        fs::write(
            new.join("receipt.json"),
            serde_json::to_vec(&release.receipt)?,
        )?;
        fs::rename(new, dest)?;
    }
    if update || initial {
        select(prefix, &v)?;
    }
    println!("Installed {v}");
    Ok(v)
}
fn manage(prefix: &Path, args: &[String]) -> Result<i32> {
    let action = args.first().map(String::as_str).unwrap_or("--help");
    match action {
        "--help" | "-h" => {
            println!("tn sdk list [--json] | available | install VERSION | update [VERSION]");
            println!("tn sdk use VERSION | uninstall VERSION");
            println!(
                "tn sdk vscode [--offline DIR]  Install the signed extension for the active SDK"
            );
            println!("Install and update accept --offline DIR.");
        }
        "vscode" => {
            let offline = match &args[1..] {
                [] => None,
                [flag, dir] if flag == "--offline" => Some(Path::new(dir)),
                _ => bail!("expected tn sdk vscode [--offline DIR]"),
            };
            let code = vscode::locate().context("Cannot find VS Code. Install it or use Install from VSIX with the verified extension.")?;
            vscode::install(prefix, offline, &code, &|step| println!("{step}"))?;
            println!("Restart VS Code and run TypedNative: New Project...");
        }
        "available" => println!("{}", release::available()?.join("\n")),
        "list" => {
            let versions = installed(prefix)?;
            let current = active(prefix)?;
            let (chosen, source) = selection(prefix, &[])?;
            if args.get(1).is_some_and(|s| s == "--json") {
                println!(
                    "{}",
                    json!({"installed":versions,"active":current,"selected":chosen,"source":source})
                );
            } else {
                for v in versions {
                    println!("{v} {}", if current == v { "active" } else { "installed" });
                }
                println!("Selected {chosen} ({source})");
            }
        }
        "install" | "update" | "use" | "uninstall" => {
            let _lock = setup::lock(prefix)?;
            let mut rest = &args[1..];
            let v = if action == "update" && rest.first().is_none_or(|s| s.starts_with("--")) {
                "latest"
            } else {
                let v = rest.first().context("expected version")?;
                rest = &rest[1..];
                v
            };
            if matches!(action, "install" | "update") {
                let offline = match rest {
                    [] => None,
                    [flag, dir] if flag == "--offline" => Some(Path::new(dir)),
                    _ => bail!("expected --offline DIR"),
                };
                install(prefix, v, offline, action == "update", false, &|_| {})?;
            } else {
                ensure!(rest.is_empty(), "unexpected arguments");
                inventory::verify(prefix, v)?;
                if action == "use" {
                    select(prefix, v)?;
                    println!("Active SDK {v}");
                } else {
                    ensure!(active(prefix)? != v, "cannot remove active SDK");
                    let work = tempfile::tempdir_in(prefix.parent().unwrap())?;
                    fs::rename(prefix.join("versions").join(v), work.path().join("removed"))?;
                    work.close()?;
                }
            }
        }
        _ => bail!("unknown SDK command {action}"),
    }
    Ok(0)
}
fn run() -> Result<i32> {
    ensure!(
        cfg!(all(
            target_arch = "x86_64",
            any(windows, all(target_os = "linux", target_env = "gnu"))
        )),
        "unsupported SDK platform"
    );
    let exe = env::current_exe()?;
    let args = env::args().skip(1).collect::<Vec<_>>();
    if exe.ends_with(Path::new("sdk").join(BIN)) {
        launch(exe.ancestors().nth(3).context("missing prefix")?, &args)
    } else {
        #[cfg(windows)]
        if let Some((flag, rest)) = args.split_first() {
            if flag == "--gui" {
                return gui::run(&exe, rest);
            }
        } else if gui::double_click() {
            return gui::run(&exe, &[]);
        }
        setup::run(&exe, &args)
    }
}
fn main() {
    std::process::exit(run().unwrap_or_else(|e| {
        eprintln!("TypedNative SDK: {e:#}");
        2
    }))
}

#[test]
fn exact_versions_and_exclusive_activation() -> Result<()> {
    for invalid in ["1.0", "1.2.03", "+1.0.0", "1.2.3/..", "latest", "1.0.0.0"] {
        assert!(version(invalid).is_err());
    }
    let work = tempfile::tempdir()?;
    let prefix = work.path().join("sdk");
    fs::create_dir(&prefix)?;
    let _guard = setup::lock(&prefix)?;
    assert!(setup::lock(&prefix).is_err());
    select(&prefix, "1.2.3")?;
    assert!(select(&prefix, "../9").is_err());
    assert_eq!(active(&prefix)?, "1.2.3");
    Ok(())
}
