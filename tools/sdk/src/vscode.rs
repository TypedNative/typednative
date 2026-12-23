//! Optional first-use integration. Never invoke an editor from the download directory.
use super::*;

#[cfg(windows)]
pub fn locate() -> Option<PathBuf> {
    ["LOCALAPPDATA", "ProgramFiles"]
        .into_iter()
        .filter_map(|var| {
            let mut root = PathBuf::from(env::var_os(var)?);
            if var == "LOCALAPPDATA" {
                root.push("Programs");
            }
            Some(root.join("Microsoft VS Code/bin/code.cmd"))
        })
        .find(|p| p.is_absolute() && p.is_file())
}

#[cfg(not(windows))]
pub fn locate() -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .filter(|p| p.is_absolute())
        .map(|p| p.join("code"))
        .find(|p| p.is_file())
}

pub fn install(
    prefix: &Path,
    offline: Option<&Path>,
    code: &Path,
    progress: &dyn Fn(&'static str),
) -> Result<()> {
    progress("Checking the VS Code extension against the signed release...");
    let v = active(prefix)?;
    let release = release::Release::verify(&v, offline)?;
    let receipt = json(&prefix.join("versions").join(&v).join("receipt.json"))?;
    ensure!(
        release.receipt == receipt,
        "Release differs from the active SDK"
    );
    let work = tempfile::tempdir()?;
    let (name, version) = release.stage_vsix(offline, work.path())?;
    progress("Installing the verified extension in VS Code...");
    // The Windows launcher is a batch file. Its arguments are fixed tokens
    // and a strictly validated basename, never user-controlled folder names.
    let run = |args: &[&str]| -> Result<Vec<u8>> {
        let output = Command::new(code)
            .current_dir(work.path())
            .args(args)
            .output()
            .context("Cannot start the VS Code CLI")?;
        ensure!(
            output.status.success(),
            "VS Code command failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
        Ok(output.stdout)
    };
    run(&["--install-extension", &name])?;
    let list = run(&["--list-extensions", "--show-versions"])?;
    let expected = format!("typednative.typednative@{version}");
    ensure!(
        String::from_utf8_lossy(&list)
            .lines()
            .any(|line| line.trim() == expected),
        "Could not confirm {expected}. Check the Extensions view in VS Code."
    );
    Ok(())
}
