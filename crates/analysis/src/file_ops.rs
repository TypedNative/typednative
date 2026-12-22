//! File-operation queries (Phase 56 rev 45).
//!
//! Moving a TypedNative module changes its logical module path, so every import
//! whose module prefix names the old path must be rewritten. The edit set is
//! derived from the module graph and the import path spans; no textual search
//! is involved.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use resolve::modules::ModulePath;

use crate::frontend::Frontend;
use crate::rename::{RenameEdit, RenameFile, RenamePlan};

impl Frontend {
    /// The imports to rewrite when the module at `old` moves to `new`. An empty
    /// plan means the file is not a module of this compilation or the move does
    /// not change its module path.
    pub fn module_move_plan(&self, old: &Path, new: &Path) -> RenamePlan {
        self.module_moves_plan(&[(old.to_path_buf(), new.to_path_buf())])
    }

    /// A batch is simultaneous; the most specific source path wins when a
    /// batch includes both a directory and a file below it.
    pub fn module_moves_plan(&self, renames: &[(PathBuf, PathBuf)]) -> RenamePlan {
        let mut files: BTreeMap<PathBuf, Vec<RenameEdit>> = BTreeMap::new();
        if let Some(graph) = self
            .data
            .as_ref()
            .and_then(|data| data.module_graph.as_ref())
        {
            let renames: Vec<_> = renames
                .iter()
                .map(|(old, new)| (crate::normalize_path(old), crate::normalize_path(new)))
                .collect();
            for module in &graph.modules {
                let Some(source) = self.sources.try_file(module.source) else {
                    continue;
                };
                let path = crate::normalize_path(Path::new(source.name()));
                let Some((old, new)) = renames
                    .iter()
                    .filter(|(old, _)| path.starts_with(old))
                    .max_by_key(|(old, _)| old.components().count())
                else {
                    continue;
                };
                let suffix = path.strip_prefix(old).expect("matching path prefix");
                let destination = if suffix.as_os_str().is_empty() {
                    new.clone()
                } else {
                    new.join(suffix)
                };
                for file in self.module_file_move_plan(&path, &destination).files {
                    files.entry(file.path).or_default().extend(file.edits);
                }
            }
        }
        RenamePlan {
            files: files
                .into_iter()
                .map(|(path, mut edits)| {
                    edits.sort_by_key(|edit| (edit.span.lo.0, edit.span.hi.0));
                    edits.dedup();
                    RenameFile { path, edits }
                })
                .collect(),
        }
    }

    fn module_file_move_plan(&self, old: &Path, new: &Path) -> RenamePlan {
        let Some(data) = self.data.as_ref() else {
            return RenamePlan { files: Vec::new() };
        };
        let Some(graph) = data.module_graph.as_ref() else {
            return RenamePlan { files: Vec::new() };
        };
        let old = crate::normalize_path(old);
        let new = crate::normalize_path(new);
        let old_modules: HashSet<_> = graph
            .modules
            .iter()
            .filter(|module| {
                !module.path.is_empty()
                    && !self.source_is_read_only(module.source)
                    && self
                        .sources
                        .try_file(module.source)
                        .is_some_and(|file| crate::normalize_path(Path::new(file.name())) == old)
            })
            .map(|module| module.id)
            .collect();
        if old_modules.is_empty() {
            return RenamePlan { files: Vec::new() };
        }
        let mut files: BTreeMap<std::path::PathBuf, Vec<RenameEdit>> = BTreeMap::new();
        for import in &data.resolution.imports {
            let Some(end) = longest_module_prefix(graph, &import.path) else {
                continue;
            };
            let binding = ModulePath::new(import.path[..end].iter().cloned());
            if !graph
                .module_for(&binding)
                .is_some_and(|module| old_modules.contains(&module))
            {
                continue;
            }
            // Aliases share identity, but each import retains its own frozen
            // source-root mapping and logical spelling.
            let Some(new_path) = graph.relocated_module_path(&binding, &new) else {
                continue;
            };
            if new_path == binding {
                continue;
            }
            if import.path.len() < end || import.path_spans.len() < end {
                continue;
            }
            let Some(file) = self.sources.try_file(import.span.src) else {
                continue;
            };
            if self.source_is_read_only(import.span.src) {
                continue;
            }
            let span = import.path_spans[0].merge(import.path_spans[end - 1]);
            if span.is_empty() {
                continue;
            }
            files
                .entry(crate::normalize_path(Path::new(file.name())))
                .or_default()
                .push(RenameEdit {
                    span,
                    text: new_path.to_string(),
                });
        }
        let files = files
            .into_iter()
            .filter_map(|(path, mut edits)| {
                if edits.is_empty() {
                    return None;
                }
                edits.sort_by_key(|edit| (edit.span.lo.0, edit.span.hi.0));
                edits.dedup();
                Some(RenameFile { path, edits })
            })
            .collect();
        RenamePlan { files }
    }
}

/// The longest prefix of an import path that names a module in the graph.
fn longest_module_prefix(
    graph: &resolve::modules::ModuleGraph,
    path: &[symbol::Symbol],
) -> Option<usize> {
    (1..=path.len()).rev().find(|end| {
        graph
            .by_path
            .contains_key(&ModulePath::new(path[..*end].iter().cloned()))
    })
}
