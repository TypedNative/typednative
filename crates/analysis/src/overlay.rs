//! Unsaved `.tn` buffers (LSP F0b).
//!
//! The overlay is keyed by a normalized absolute path. A file that exists on
//! disk is read by the ordinary loader and its text is replaced here; the root
//! input is read from the overlay directly, so an unsaved buffer works even if
//! the file does not exist. Ordinary projects keep package metadata disk-based;
//! snapshot projects consume supplied files and explicit directory metadata.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct Overlay {
    files: HashMap<PathBuf, String>,
    directories: HashSet<PathBuf>,
}

impl Overlay {
    pub fn new() -> Overlay {
        Overlay::default()
    }

    /// Records an explicit directory without consulting the host filesystem.
    /// Source ancestors are inferred by the snapshot reader separately.
    pub fn add_directory(&mut self, path: impl AsRef<Path>) {
        self.directories
            .insert(pkg::fs::lexical_path(path.as_ref()));
    }

    /// Removes only explicit metadata; supplied descendants may still imply it.
    pub fn remove_directory(&mut self, path: impl AsRef<Path>) -> bool {
        self.directories
            .remove(&pkg::fs::lexical_path(path.as_ref()))
    }

    /// Explicit directory metadata, separate from the ordinary file overlay.
    pub fn directories(&self) -> impl Iterator<Item = &Path> {
        self.directories.iter().map(PathBuf::as_path)
    }

    /// Sets the text of `path`. The path is normalized, so a caller may pass a
    /// relative path, a file URI's path, or the same path the compiler reports.
    pub fn set(&mut self, path: impl AsRef<Path>, text: impl Into<String>) {
        self.files.insert(normalize(path.as_ref()), text.into());
    }

    /// Removes an overlay entry (the next analysis reads the disk again).
    pub fn remove(&mut self, path: impl AsRef<Path>) -> Option<String> {
        self.files.remove(&normalize(path.as_ref()))
    }

    /// True when this path has unsaved text.
    pub fn contains(&self, path: impl AsRef<Path>) -> bool {
        self.files.contains_key(&normalize(path.as_ref()))
    }

    /// Unions directory metadata and buffered files; an existing file wins.
    /// The workspace pull merges the per-project overlays (Phase 56 rev 54).
    pub fn merge(&mut self, other: &Overlay) {
        self.directories.extend(other.directories.iter().cloned());
        for (path, text) in &other.files {
            self.files
                .entry(path.clone())
                .or_insert_with(|| text.clone());
        }
    }

    /// The buffered text for `path`, when it has unsaved changes.
    pub fn get(&self, path: &Path) -> Option<&str> {
        self.files.get(&normalize(path)).map(String::as_str)
    }

    /// Module lookup keeps the requested relative spelling instead of letting
    /// a case-insensitive host canonicalize a wrong-case import into a match.
    pub(crate) fn get_exact(&self, path: &Path) -> Option<&str> {
        self.files.get(path).map(String::as_str)
    }

    /// Number of buffered files; explicit directories are separate metadata.
    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// Whether there are no buffered files, independent of directory metadata.
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// Buffered sources, including files that have not been saved to disk.
    pub fn iter(&self) -> impl Iterator<Item = (&Path, &str)> {
        self.files
            .iter()
            .map(|(path, text)| (path.as_path(), text.as_str()))
    }
}

/// A normalized absolute path, without resolving a missing file.
///
/// `canonicalize` wins when the file exists (it resolves a Windows `\\?\` path
/// and case consistently); otherwise `.`/`..` are folded lexically and the
/// nearest existing ancestor is canonicalized, preserving one spelling before
/// and after a file or directory move.
pub(crate) fn normalize(path: &Path) -> PathBuf {
    if let Ok(canonical) = std::fs::canonicalize(path) {
        return canonical;
    }
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };
    let mut out = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    // Preserve the existing ancestor's canonical spelling for missing files
    // too (notably Windows verbatim paths after a folder has been moved).
    for ancestor in out.ancestors().skip(1) {
        if let Ok(canonical) = std::fs::canonicalize(ancestor) {
            if let Ok(suffix) = out.strip_prefix(ancestor) {
                return canonical.join(suffix);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_relative_and_absolute_path_name_the_same_buffer() {
        let relative = Path::new("unsaved/main.tn");
        let absolute = std::env::current_dir().unwrap().join(relative);
        let mut overlay = Overlay::new();
        overlay.set("unsaved/main.tn", "function main(): void { }");
        assert!(overlay.contains(&absolute));
        assert!(overlay.get(&absolute).is_some());
        assert_eq!(
            overlay.remove(&absolute).as_deref(),
            Some("function main(): void { }")
        );
        assert!(overlay.is_empty());
    }
}
