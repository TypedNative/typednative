//! Compiler-side analysis API for editor tooling (LSP F0b).
//!
//! The crate runs the front end (package resolution, parsing, module discovery,
//! name resolution and the type check) and the semantic analyses (HIR, MIR,
//! ownership, access, storage, drops) without codegen, linking or build-action
//! execution. `tools/lsp` consumes this API; the driver will consume it in the
//! next F0b slice.
//!
//! A [`Project`] is cheap to keep: each [`Project::analyze`] builds a fresh
//! compilation and returns it. Compiler state is `Send + Sync` (`Symbol` is an
//! `Arc<str>` and the shared parse/type caches use `Arc<Mutex<...>>`), so two
//! independent projects can be analyzed on separate threads; only cloned
//! diagnostics and query answers leave a worker.

#![deny(unsafe_code)]

mod actions;
mod ast_walk;
mod completion;
mod declaration;
mod file_ops;
mod folding;
mod format;
mod frontend;
pub mod global_allocator;
mod hierarchy;
mod highlight;
mod inlay;
mod invalidation;
mod lens;
mod members;
pub mod navigation;
mod options;
mod overlay;
mod query;
mod rename;
mod rewrite;
pub mod scope_names;
mod semantic;
mod signature;
pub mod stdlib_api;
mod symbols;
mod tokens;
mod type_cache;
mod typetext;

use std::any::Any;
use std::fmt;
use std::path::{Path, PathBuf};

pub use actions::{CodeActionCandidate, CodeActionEdit};
pub use completion::{CompletionCandidate, CompletionKind};
pub use diag::{Diagnostic, Label, Level};
pub use folding::{folding_ranges, FoldKind, FoldingRange};
pub use format::{format_source, format_source_with_options, FormatOptions};
pub use frontend::{
    shared_parse_cache, BuildCache, Frontend, FrontendData, Project, SharedParseCache,
};
pub use hierarchy::{CallConnection, CallHierarchyEntry, CallHierarchyIndex};
pub use highlight::{Highlight, HighlightKind};
pub use inlay::{InlayHint, InlayKind};
pub use lens::{code_lenses, CodeLensItem, LensKind};
pub use navigation::{DocumentLink, LinkTarget, TypeHierarchyEntry};
pub use options::AnalysisOptions;
pub use overlay::Overlay;
pub use query::{declared_type, Hover};
pub use rename::{RenameEdit, RenameFile, RenamePlan, RenameRefusal, RenameTarget};
pub use resolve::loader::ParseCacheStats;
pub use resolve::{DefId, DefKind, UseKind, UseSite};
pub use semantic::Semantic;
pub use signature::SignatureHelp;
pub use span::{BytePos, SourceFile, SourceId, SourceMap, Span};
pub use symbols::{DocumentSymbol, SymbolKind, WorkspaceSymbol};
pub use tokens::{SemanticKind, SemanticModifier, SemanticToken};
pub use type_cache::{shared_type_cache, SharedTypeCache, TypeCacheStats};

/// The compiler's normalized absolute path: `canonicalize` when the file
/// exists, otherwise a lexically folded absolute path. Editor tooling uses it
/// so a client URI, a relative path and a compiler path name one buffer.
pub fn normalize_path(path: &Path) -> PathBuf {
    overlay::normalize(path)
}

/// The content hash of a source text (Phase 56 rev 57). It keys the persistent
/// source cache: a watched file whose bytes hash to the analyzed text is a
/// cache hit and does not reanalyze its project.
pub fn content_hash(bytes: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

/// The content hash of a file on disk, or `None` when it cannot be read (a
/// deleted source).
pub fn file_content_hash(path: &Path) -> Option<u64> {
    std::fs::read(path).ok().map(|bytes| content_hash(&bytes))
}

/// A panic caught while analyzing. The `Project` is still usable; the next
/// analysis starts from fresh state.
#[derive(Clone, Debug)]
pub struct AnalysisPanic {
    pub message: String,
}

impl fmt::Display for AnalysisPanic {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for AnalysisPanic {}

impl Project {
    /// Runs the front end and, when it is coherent and error-free, the semantic
    /// analyses. A panic is caught so a worker can keep serving the editor.
    pub fn analyze(&self, overlay: &Overlay) -> Result<Semantic, AnalysisPanic> {
        run_catching(|| self.analyze_frontend(overlay).analyze_semantics())
    }
}

fn run_catching<T>(run: impl FnOnce() -> T) -> Result<T, AnalysisPanic> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)) {
        Ok(value) => Ok(value),
        Err(payload) => Err(AnalysisPanic {
            message: panic_message(payload.as_ref()),
        }),
    }
}

fn panic_message(payload: &(dyn Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        return (*message).to_string();
    }
    if let Some(message) = payload.downcast_ref::<String>() {
        return message.clone();
    }
    "analysis panicked".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_becomes_an_analysis_error() {
        let result = run_catching(|| -> u8 { panic!("forced analysis panic") });
        let panic = result.expect_err("the panic is caught");
        assert!(panic.message.contains("forced analysis panic"), "{panic}");
    }
}
