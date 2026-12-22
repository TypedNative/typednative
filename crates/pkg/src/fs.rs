//! Read-only package inputs. Snapshots never consult the host filesystem.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub is_file: bool,
    pub is_dir: bool,
    pub is_symlink: bool,
}

pub trait FileSystem {
    fn read(&self, path: &Path) -> io::Result<Vec<u8>>;
    fn is_file(&self, path: &Path) -> bool;
    fn is_dir(&self, path: &Path) -> bool;
    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf>;
    fn read_dir(&self, path: &Path) -> io::Result<Vec<Entry>>;
    fn is_snapshot(&self) -> bool {
        false
    }
    fn is_regular_file(&self, path: &Path) -> bool {
        self.is_file(path)
    }
    fn read_to_string(&self, path: &Path) -> io::Result<String> {
        String::from_utf8(self.read(path)?)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }
}

pub struct Host;

impl FileSystem for Host {
    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        std::fs::read(path)
    }
    fn is_file(&self, path: &Path) -> bool {
        path.is_file()
    }
    fn is_dir(&self, path: &Path) -> bool {
        path.is_dir()
    }
    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        std::fs::canonicalize(path).map(crate::graph::plain_path)
    }
    fn read_dir(&self, path: &Path) -> io::Result<Vec<Entry>> {
        std::fs::read_dir(path)?
            .map(|entry| {
                let entry = entry?;
                let kind = entry.file_type()?;
                Ok(Entry {
                    path: entry.path(),
                    is_file: kind.is_file(),
                    is_dir: kind.is_dir(),
                    is_symlink: kind.is_symlink(),
                })
            })
            .collect()
    }
    fn is_regular_file(&self, path: &Path) -> bool {
        std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file())
    }
}

/// Complete supplied files and optional explicit directories, plus their ancestors.
/// Paths are case-sensitive, absolute and lexically normalized, without host IO.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    files: BTreeMap<PathBuf, Vec<u8>>,
    directories: BTreeSet<PathBuf>,
}

impl Snapshot {
    pub fn new(files: impl IntoIterator<Item = (PathBuf, Vec<u8>)>) -> Self {
        Self::with_directories(files, std::iter::empty())
    }

    /// Supplement source-inferred directories with validated catalogue entries,
    /// including existing empty directories. No host metadata is inspected.
    pub fn with_directories(
        files: impl IntoIterator<Item = (PathBuf, Vec<u8>)>,
        directories: impl IntoIterator<Item = PathBuf>,
    ) -> Self {
        let mut snapshot = Self::default();
        for (path, bytes) in files {
            let path = lexical_path(&path);
            snapshot
                .directories
                .extend(path.ancestors().skip(1).map(Path::to_path_buf));
            snapshot.files.insert(path, bytes);
        }
        for path in directories {
            snapshot
                .directories
                .extend(lexical_path(&path).ancestors().map(Path::to_path_buf));
        }
        snapshot
    }
}

impl FileSystem for Snapshot {
    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        self.files
            .get(&lexical_path(path))
            .cloned()
            .ok_or_else(missing)
    }
    fn is_file(&self, path: &Path) -> bool {
        self.files.contains_key(&lexical_path(path))
    }
    fn is_dir(&self, path: &Path) -> bool {
        self.directories.contains(&lexical_path(path))
    }
    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        let path = lexical_path(path);
        if self.is_file(&path) || self.is_dir(&path) {
            Ok(path)
        } else {
            Err(missing())
        }
    }
    fn read_dir(&self, path: &Path) -> io::Result<Vec<Entry>> {
        let path = lexical_path(path);
        if !self.is_dir(&path) {
            return Err(missing());
        }
        Ok(self
            .files
            .keys()
            .filter(|p| p.parent() == Some(path.as_path()))
            .map(|p| Entry {
                path: p.clone(),
                is_file: true,
                is_dir: false,
                is_symlink: false,
            })
            .chain(
                self.directories
                    .iter()
                    .filter(|p| p.parent() == Some(path.as_path()))
                    .map(|p| Entry {
                        path: p.clone(),
                        is_file: false,
                        is_dir: true,
                        is_symlink: false,
                    }),
            )
            .collect())
    }
    fn is_snapshot(&self) -> bool {
        true
    }
}

fn missing() -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        "path is absent from the supplied snapshot",
    )
}

/// Fold dot segments without resolving symlinks or looking at the host tree.
pub fn lexical_path(path: &Path) -> PathBuf {
    let plain = crate::graph::plain_path(path.to_path_buf());
    let absolute = if plain.is_absolute() {
        plain
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(plain)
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
    out
}
