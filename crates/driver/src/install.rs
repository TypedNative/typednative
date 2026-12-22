//! Phase 44 section 27: `target.install_dir(relative)`. After a successful `tn build`, copy the
//! built executable and each declared scope directory into the install directory, which is the
//! layout Phase 51 section 2.21 item 2 resolves (the executable's directory is the resource base).

use std::path::Path;

use diag::{Diagnostic, Handler};

use crate::cli::{Command, Options};

/// Installs the built program when the target declared an install directory. Does nothing for a
/// check or a run, for a shared build, or when the build already failed.
pub(crate) fn install_built_program(
    handler: &Handler,
    opts: &Options,
    target: &link::Target,
    package_output: Option<&Path>,
) {
    let Some(relative) = &target.install else {
        return;
    };
    if opts.command != Command::Build || opts.shared || handler.error_count() > 0 {
        return;
    }
    // `package_output` is `<root>/target/<profile>`; a build without a package has no install.
    let Some(root) = package_output.and_then(Path::parent).and_then(Path::parent) else {
        return;
    };
    let exe = link::output_path(
        opts.input.as_deref(),
        opts.output.as_deref(),
        package_output,
    );
    let destination = root.join(relative);
    if let Err(message) = install(&destination, Path::new(&exe), root, &target.scopes) {
        handler.emit(
            Diagnostic::error(
                "E4443",
                format!("install into `{relative}` failed: {message} (Phase 44 section 27 item 3)"),
            )
            .unlocated(),
        );
    }
}

fn install(
    destination: &Path,
    exe: &Path,
    root: &Path,
    scopes: &[(String, String)],
) -> Result<(), String> {
    let context = |what: &str, path: &Path, error: std::io::Error| {
        format!("{what} `{}`: {error}", path.display())
    };
    std::fs::create_dir_all(destination).map_err(|e| context("create", destination, e))?;
    let name = exe
        .file_name()
        .ok_or_else(|| format!("the output `{}` has no file name", exe.display()))?;
    let placed = destination.join(name);
    std::fs::copy(exe, &placed).map_err(|e| context("copy to", &placed, e))?;
    let mut done: Vec<&str> = Vec::new();
    for (_, path) in scopes {
        // `project` is the executable's own directory; a path seen once is copied once.
        if path == "." || path.is_empty() || done.contains(&path.as_str()) {
            continue;
        }
        done.push(path);
        let target = path
            .split('/')
            .filter(|part| !part.is_empty() && *part != ".")
            .fold(destination.to_path_buf(), |acc, part| acc.join(part));
        if target.exists() {
            std::fs::remove_dir_all(&target).map_err(|e| context("remove", &target, e))?;
        }
        copy_tree(&root.join(path), &target)?;
    }
    Ok(())
}

/// Copies regular files and directories; a link is neither followed nor copied.
fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| format!("create `{}`: {e}", to.display()))?;
    let entries = std::fs::read_dir(from).map_err(|e| format!("read `{}`: {e}", from.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("read `{}`: {e}", from.display()))?;
        let kind = entry
            .file_type()
            .map_err(|e| format!("inspect `{}`: {e}", entry.path().display()))?;
        let source = entry.path();
        let placed = to.join(entry.file_name());
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            copy_tree(&source, &placed)?;
        } else if kind.is_file() {
            std::fs::copy(&source, &placed)
                .map_err(|e| format!("copy `{}`: {e}", source.display()))?;
        }
    }
    Ok(())
}
