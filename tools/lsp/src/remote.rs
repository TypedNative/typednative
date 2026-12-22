//! Client-owned remote filesystems, represented by never-written source paths.
use std::hash::{Hash, Hasher};
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;
use tower_lsp_server::lsp_types::Uri;

#[derive(Clone)]
pub(crate) struct RemoteRoot {
    pub uri: Uri,
    pub path: PathBuf,
    pub provider_tree: PathBuf,
    pub generation: Option<u64>,
}

impl RemoteRoot {
    pub fn new(uri: Uri, base: &Path) -> Option<Self> {
        let scheme = uri.scheme()?.as_str();
        if matches!(
            scheme,
            "file" | "untitled" | "typednative-stdlib" | "typednative-doc" | "typednative-generated"
        ) || uri.as_str().contains(['?', '#'])
        {
            return None;
        }
        let uri_path = uri.path().as_str();
        let authority = uri.as_str().strip_suffix(uri_path)?;
        let decoded = decode_path(uri_path)?;
        let relative = decoded.trim_matches('/');
        // Keep ordinary relative package paths meaningful across registered
        // roots of the same provider. A Windows drive gets its own subtree.
        let (tree, relative) = if relative.as_bytes().get(1) == Some(&b':')
            && relative.as_bytes()[0].is_ascii_alphabetic()
            && (relative.len() == 2 || relative.as_bytes().get(2) == Some(&b'/'))
        {
            (
                format!("drive_{}", relative.as_bytes()[0] as char),
                relative[2..].trim_start_matches('/'),
            )
        } else {
            ("tree".to_string(), relative)
        };
        if !relative.is_empty() && !valid_relative(relative) {
            return None;
        }
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        authority.hash(&mut hash);
        let provider_tree = analysis::normalize_path(
            &base
                .join(format!("provider_{:016x}", hash.finish()))
                .join(tree),
        );
        let path = provider_tree.join(relative);
        Some(Self {
            uri,
            path: analysis::normalize_path(&path),
            provider_tree,
            generation: None,
        })
    }

    pub fn source_path(&self, uri: &Uri) -> Option<PathBuf> {
        let prefix = format!("{}/", self.uri.as_str().trim_end_matches('/'));
        let suffix = uri.as_str().strip_prefix(&prefix)?;
        if suffix.contains(['?', '#']) {
            return None;
        }
        let relative = decode_path(suffix)?;
        valid_relative(&relative).then(|| self.path.join(relative))
    }

    pub fn directory_path(&self, uri: &Uri) -> Option<PathBuf> {
        if uri == &self.uri {
            Some(self.path.clone())
        } else {
            self.source_path(uri)
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Snapshot {
    pub root_uri: Uri,
    pub generation: u64,
    pub files: Vec<Source>,
    #[serde(default)]
    pub directories: Vec<Directory>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Directory {
    pub uri: Uri,
    pub relative_path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Source {
    pub uri: Uri,
    pub relative_path: String,
    pub text: String,
}

pub(crate) fn valid_relative(path: &str) -> bool {
    !path.is_empty()
        && !path.contains(['\\', ':'])
        && !path.chars().any(char::is_control)
        && !path.starts_with('/')
        && !path.ends_with('/')
        && !path.contains("//")
        && path.split('/').all(|part| part != "." && part != "..")
        && Path::new(path)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}

fn decode_path(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hi = (*bytes.get(index + 1)? as char).to_digit(16)?;
            let lo = (*bytes.get(index + 2)? as char).to_digit(16)?;
            let byte = ((hi << 4) | lo) as u8;
            if matches!(byte, b'/' | b'\\') {
                return None;
            }
            decoded.push(byte);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    #[test]
    fn source_uris_stay_inside_the_exact_authorized_root() {
        let root = RemoteRoot::new(
            Uri::from_str("memfs://host/project").unwrap(),
            Path::new("virtual"),
        )
        .unwrap();
        let valid = Uri::from_str("memfs://host/project/src/a%20b.tn").unwrap();
        assert_eq!(root.source_path(&valid), Some(root.path.join("src/a b.tn")));
        for uri in [
            "memfs://host/project2/main.tn",
            "memfs://other/project/main.tn",
            "memfs://host/project/%2e%2e/main.tn",
            "memfs://host/project/a%2fb.tn",
            "memfs://host/project/C%3a/secret.tn",
        ] {
            assert!(
                root.source_path(&Uri::from_str(uri).unwrap()).is_none(),
                "{uri}"
            );
        }
    }

    #[test]
    fn backing_paths_preserve_provider_directory_relationships() {
        let base = Path::new("virtual");
        let parent = RemoteRoot::new(Uri::from_str("memfs://host/project").unwrap(), base).unwrap();
        let child =
            RemoteRoot::new(Uri::from_str("memfs://host/project/nested").unwrap(), base).unwrap();
        assert_eq!(child.path, parent.path.join("nested"));
        assert_eq!(child.provider_tree, parent.provider_tree);
        let peer = RemoteRoot::new(Uri::from_str("memfs://host/library").unwrap(), base).unwrap();
        assert_eq!(parent.path.parent(), peer.path.parent());
        assert_eq!(peer.provider_tree, parent.provider_tree);
        let other = RemoteRoot::new(Uri::from_str("memfs://other/project").unwrap(), base).unwrap();
        assert_ne!(parent.path, other.path);
        assert_ne!(parent.provider_tree, other.provider_tree);
        let drive =
            RemoteRoot::new(Uri::from_str("memfs://host/C:/project").unwrap(), base).unwrap();
        assert!(!drive.path.starts_with(parent.path.parent().unwrap()));
        assert_ne!(drive.provider_tree, parent.provider_tree);
        let user_named = RemoteRoot::new(
            Uri::from_str("memfs://host/work/provider_notes/app").unwrap(),
            base,
        )
        .unwrap();
        assert_eq!(user_named.provider_tree, parent.provider_tree);
    }

    #[test]
    fn directories_allow_only_the_root_itself_or_contained_children() {
        let root = RemoteRoot::new(
            Uri::from_str("memfs://host/project").unwrap(),
            Path::new("virtual"),
        )
        .unwrap();
        assert_eq!(root.directory_path(&root.uri), Some(root.path.clone()));
        assert_eq!(
            root.directory_path(&Uri::from_str("memfs://host/project/empty").unwrap()),
            Some(root.path.join("empty"))
        );
        for uri in [
            "memfs://host/project2",
            "memfs://host/project/%2e%2e",
            "memfs://host/project/empty?query",
        ] {
            assert!(
                root.directory_path(&Uri::from_str(uri).unwrap()).is_none(),
                "{uri}"
            );
        }
    }

    #[test]
    fn readonly_editor_sources_cannot_be_remote_roots() {
        for uri in [
            "typednative-stdlib:/core",
            "typednative-doc:/E4305",
            "typednative-generated:/source",
        ] {
            assert!(
                RemoteRoot::new(Uri::from_str(uri).unwrap(), Path::new("virtual")).is_none(),
                "{uri}"
            );
        }
    }
}
