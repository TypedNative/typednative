//! Shared helpers for the driver's integration tests. Each file in `tests/` is its
//! own crate, so each pulls this module in with `mod common;`.
//!
//! The `allow` below is deliberate: every test binary uses only part of this
//! module, so an unused helper in one binary is expected, not a defect.
#![allow(dead_code)]

use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The repository root. Returned without the `..` segments: test executables are
/// spawned by their full path, and `crates/driver/../../target/...` can exceed the
/// Windows MAX_PATH (260) limit, so CreateProcess reports "path not found".
pub fn repo_root() -> PathBuf {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest
        .parent()
        .and_then(Path::parent)
        .unwrap_or(manifest)
        .to_path_buf()
}

/// Keeps a failing test's directory for inspection, passing the result through.
pub fn kept_on_error<T, E>(tree: &mut Tree, result: Result<T, E>) -> Result<T, E> {
    if result.is_err() {
        tree.keep();
    }
    result
}

/// `target/tn_tests/<name>-<pid>`: a test directory that no other test process
/// can share, so parallel test runs never write into one another's trees.
pub fn tree_dir(name: &str) -> PathBuf {
    repo_root()
        .join("target")
        .join("tn_tests")
        .join(format!("{name}-{}", std::process::id()))
}

/// A test's directory, owned for the length of the test. It is removed when its
/// owner ends normally. A panicking test (a failed assertion) keeps it for
/// inspection, and so does [`Tree::keep`].
pub struct Tree {
    path: PathBuf,
    keep: bool,
}

impl Tree {
    /// An empty directory for `name`, replacing any leftover of this process.
    pub fn new(name: &str) -> Tree {
        let path = tree_dir(name);
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create test tree");
        Tree { path, keep: false }
    }

    /// Keeps the directory after this owner ends, for a failure whose outcome is
    /// reported as data rather than a panic.
    pub fn keep(&mut self) {
        self.keep = true;
    }
}

impl AsRef<Path> for Tree {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl Deref for Tree {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        if !self.keep && !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}

/// Writes `text` to `path`, creating its parent directories.
pub fn write_file(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
    std::fs::write(path, text).expect("write source");
}

/// A `tn build` invocation with `cwd` as its working directory.
pub fn tn_build(cwd: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tn"));
    command.current_dir(cwd).arg("build").args(args);
    command
}

/// Runs a built executable and returns its stdout.
pub fn run_stdout(exe: &Path) -> String {
    let output = Command::new(exe).output().expect("run built executable");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// A program that prints `value` (no newline; `print` does not add one).
pub fn printing_program(value: i32) -> String {
    format!("function main(): void {{\n    print({value});\n}}\n")
}
