//! Scratch directories for tests that need the file system.
//!
//! A test process must not create its directory in the temp **root**. On Windows
//! the antivirus scans every new executable there, and a test run builds many - a
//! `.exe` per codegen case, a `.dll`/`.lib` per public-ABI case - so the root fills
//! with binaries that were never meant to be announced. Every scratch directory
//! therefore lives under one shared root:
//!
//! 1. `TN_TEST_SCRATCH`, when set (an absolute path, or one relative to the
//!    working directory);
//! 2. otherwise `<temp>/opencode`, the approved temp area on this machine.
//!
//! [`Scratch`] owns its directory: it is created on construction and removed when
//! the guard drops, so a run leaves nothing behind. `TN_TEST_SCRATCH` is also what
//! a CI or a sandbox sets when it wants the scratch outside the temp tree
//! entirely.

use std::ffi::OsStr;
use std::ops::Deref;
use std::path::{Path, PathBuf};

/// The shared root of every test scratch directory (see the module docs).
pub fn root() -> PathBuf {
    if let Some(dir) = std::env::var_os("TN_TEST_SCRATCH").filter(|dir| !dir.is_empty()) {
        let dir = PathBuf::from(dir);
        if dir.is_absolute() {
            return dir;
        }
        return std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(dir);
    }
    std::env::temp_dir().join("opencode")
}

/// An owned scratch directory, `<root>/<tag>-<pid>`.
///
/// The pid keeps concurrent test processes apart; the tag keeps the tests of one
/// process apart. It dereferences to its [`Path`], so a caller uses it exactly like
/// the `PathBuf` it replaces, and removes the directory when it drops.
pub struct Scratch {
    path: PathBuf,
    keep: bool,
}

impl Scratch {
    /// Creates (or recreates) the directory and takes ownership of it.
    pub fn new(tag: &str) -> Scratch {
        let path = root().join(format!("{tag}-{}", std::process::id()));
        // A previous run of this process cannot own the same pid, but a killed run
        // may have left the directory behind; start from an empty one.
        let _ = std::fs::remove_dir_all(&path);
        if let Err(e) = std::fs::create_dir_all(&path) {
            panic!("scratch directory {}: {e}", path.display());
        }
        Scratch { path, keep: false }
    }

    /// The directory itself.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// A scratch directory shared by every run of one test binary
    /// (`<root>/<tag>`, no pid). It is recreated empty each run, so a
    /// process-wide cached build does not leave one directory per run behind.
    /// Cargo serializes the binaries of one target directory, so two runs do not
    /// share it concurrently.
    pub fn stable(tag: &str) -> Scratch {
        let path = root().join(tag);
        let _ = std::fs::remove_dir_all(&path);
        if let Err(e) = std::fs::create_dir_all(&path) {
            panic!("scratch directory {}: {e}", path.display());
        }
        Scratch { path, keep: false }
    }

    /// Keeps the directory after the test ends, for a failure to inspect, and
    /// returns its path.
    pub fn keep(mut self) -> PathBuf {
        self.keep = true;
        self.path.clone()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if !self.keep {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}

impl Deref for Scratch {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<Path> for Scratch {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<OsStr> for Scratch {
    fn as_ref(&self) -> &OsStr {
        self.path.as_os_str()
    }
}

impl std::fmt::Display for Scratch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.path.display().fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nothing is created in the temp root, and the guard cleans up after itself.
    #[test]
    fn the_scratch_lives_below_the_shared_root_and_is_removed() {
        let scratch = Scratch::new("scratch_unit");
        let expected_root = std::env::temp_dir().join("opencode");
        assert!(
            scratch
                .path()
                .starts_with(if std::env::var_os("TN_TEST_SCRATCH").is_some() {
                    root()
                } else {
                    expected_root
                }),
            "{} is not under the shared root {}",
            scratch.path().display(),
            root().display()
        );
        let path = scratch.path().to_path_buf();
        assert!(path.is_dir());
        drop(scratch);
        assert!(!path.exists(), "the guard must remove its directory");
    }

    /// `keep` is the escape hatch a failing test uses.
    #[test]
    fn keep_survives_the_drop() {
        let path = Scratch::new("scratch_keep").keep();
        assert!(path.is_dir());
        std::fs::remove_dir_all(&path).expect("clean up the kept directory");
    }
}
