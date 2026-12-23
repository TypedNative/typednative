//! Owned protocol data exchanged between the worker and the LSP layer.
//!
//! Compiler arenas never leave the worker thread; only these values do.

use std::fmt;
use std::path::PathBuf;

use analysis::{CompletionKind, InlayKind, SemanticKind, SymbolKind};

use crate::position::{Position, Range};

/// Explicit ownership of a read-only source URI. Bare stdlib URIs are kept
/// only for the legacy content request, never for project query routing.
pub fn navigation_origin(uri: &str) -> Option<(u64, u64)> {
    let (base, scope) = uri.split_once('?')?;
    if !base.starts_with("typednative-generated:/") && !base.starts_with("typednative-stdlib:/") {
        return None;
    }
    // vscode-uri serializes query separators as percent escapes.
    let scope = scope
        .replace("%3D", "=")
        .replace("%3d", "=")
        .replace("%26", "&");
    let (origin, generation) = scope.strip_prefix("origin=")?.split_once("&generation=")?;
    Some((origin.parse().ok()?, generation.parse().ok()?))
}

pub(crate) fn new_navigation_origin() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: std::sync::OnceLock<AtomicU64> = std::sync::OnceLock::new();
    // A restarted server must not reuse a previous process's source identities.
    let next = NEXT.get_or_init(|| {
        AtomicU64::new(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system clock after epoch")
                .as_micros() as u64,
        )
    });
    next.fetch_add(1, Ordering::Relaxed)
}

/// LSP diagnostic severity (the protocol's four levels).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
    Information,
    Hint,
}

/// A source location: a real file, or a synthetic document with an explicit
/// URI (`typednative-stdlib:/core.cmp`, Phase 56 rev 33).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    /// The real file; empty when `uri` names a virtual document.
    pub path: PathBuf,
    /// The document URI when `path` does not name a file.
    pub uri: Option<String>,
    pub range: Range,
}

/// A published diagnostic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub range: Range,
    pub severity: Severity,
    pub code: String,
    /// The virtual document for a code with a written explanation
    /// (`typednative-doc:/diagnostics/<code>`, Phase 56 rev 49).
    pub code_description: Option<String>,
    pub message: String,
    pub source: String,
    pub related: Vec<Related>,
    /// The compiler reports a discarded `Result` (W0302); the client marks it
    /// with `DiagnosticTag.Unnecessary` (Phase 56 rev 38).
    pub unnecessary: bool,
    /// The compiler reports a use of a `@deprecated` declaration (W3202); the
    /// client marks it with `DiagnosticTag.Deprecated` (Phase 56 rev 64).
    pub deprecated: bool,
}

/// One related-information entry: a secondary label or a child note with a
/// source span. The message is the compiler's own note text (`note[N0000]: ...`,
/// `performance note[P1900]: ...`) so the editor does not lose it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Related {
    pub location: Location,
    pub message: String,
}

/// A Hover answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hover {
    pub contents: String,
    pub range: Option<Range>,
}

/// One node of the file outline (Phase 56 section 5.11).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentSymbol {
    pub name: String,
    pub detail: Option<String>,
    pub kind: SymbolKind,
    pub range: Range,
    pub selection: Range,
    pub children: Vec<DocumentSymbol>,
}

/// One workspace-symbol answer (Phase 56 section 5.19).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceSymbol {
    pub name: String,
    pub kind: SymbolKind,
    pub container: Option<String>,
    pub location: Location,
}

/// One call-hierarchy item (Phase 56 section 5.20).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallHierarchyItem {
    pub name: String,
    pub kind: SymbolKind,
    pub detail: Option<String>,
    pub path: PathBuf,
    pub uri: Option<String>,
    /// The whole declaration.
    pub range: Range,
    /// The declared identifier.
    pub selection: Range,
    /// The definition, echoed by the follow-up requests.
    pub data: String,
}

/// A caller and the call sites in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncomingCall {
    pub from: CallHierarchyItem,
    pub from_ranges: Vec<Range>,
}

/// A callee and the call sites that reach it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutgoingCall {
    pub to: CallHierarchyItem,
    pub from_ranges: Vec<Range>,
}

/// One semantic token, already split to a single line (Phase 56 section 5.12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SemanticToken {
    pub range: Range,
    pub kind: SemanticKind,
    /// A bitset of `analysis::SemanticModifier` values.
    pub modifiers: u32,
}

/// One inlay hint (Phase 56 section 5.13).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlayHint {
    pub position: Position,
    pub label: String,
    pub kind: InlayKind,
}

/// One completion candidate (Phase 56 section 5.14).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletionCandidate {
    pub label: String,
    pub kind: CompletionKind,
    pub detail: Option<String>,
    pub range: Range,
    /// Overrides the label as the inserted text (a snippet template).
    pub insert_text: Option<String>,
    /// Extra changes in the same file, such as an auto-import.
    pub additional_edits: Vec<TextEdit>,
    /// Documentation shown by `completionItem/resolve`.
    pub documentation: Option<String>,
}

/// The kind of a document highlight (Phase 56 section 5.16).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HighlightKind {
    Text,
    Read,
    Write,
}

/// One occurrence of the symbol at the cursor in its own file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentHighlight {
    pub range: Range,
    pub kind: HighlightKind,
}

/// One candidate signature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignatureCandidate {
    /// `function <name>(<parameter>, ...): <return>`.
    pub label: String,
    /// Each declared parameter, exactly as it appears in `label`.
    pub parameters: Vec<String>,
    /// The declaration's documentation block, when it has one.
    pub documentation: Option<String>,
}

/// One node of the type hierarchy (Phase 56 rev 33).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeHierarchyItem {
    pub name: String,
    pub kind: analysis::SymbolKind,
    pub detail: Option<String>,
    /// The declaration's name location.
    pub location: Location,
    /// The identifier range inside `location`.
    pub selection: Range,
    /// The definition key the client echoes in the follow-up requests.
    pub data: String,
}

/// One node of a selection-range chain: the range and its parent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SelectionRange {
    pub range: Range,
    pub parent: Option<Box<SelectionRange>>,
}

/// A document link's target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    File(PathBuf),
    Virtual(String),
}

/// One document link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentLink {
    pub range: Range,
    pub target: Option<LinkTarget>,
    pub tooltip: Option<String>,
}

/// The signatures of the call around the cursor (Phase 56 section 5.17).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignatureHelp {
    /// The candidate signatures, in overload-group order.
    pub candidates: Vec<SignatureCandidate>,
    /// The selected signature's index in `candidates`.
    pub active_signature: u32,
    /// The parameter the cursor is on, when the selected declaration has one.
    pub active_parameter: Option<u32>,
}

/// A single text substitution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextEdit {
    pub range: Range,
    pub new_text: String,
}

/// The edits of a rename, grouped by file.
pub type RenameEdits = Vec<(PathBuf, Vec<TextEdit>)>;

/// A `prepareRename` answer: the identifier span and its current text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrepareRename {
    pub range: Range,
    pub placeholder: String,
}

/// One quick fix and the diagnostic that produced it. The edits are grouped by
/// real file because a visibility fix edits the declaration in its own file
/// (Phase 56 rev 47).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeActionCandidate {
    pub title: String,
    pub files: Vec<(PathBuf, Vec<TextEdit>)>,
    pub preferred: bool,
    pub diagnostic: Option<Diagnostic>,
}

/// A rename refusal, rendered by the protocol layer as a request error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenameError {
    /// The declaration category is outside F3.
    Unsupported(String),
    /// The new name is not a valid identifier or is reserved.
    InvalidName(String),
    /// The position does not name a declaration or an import alias.
    NoDefinition,
    /// The declaration or an edit is outside the root package.
    OutsideRootPackage,
    /// The declaration or an edit has no real source file.
    NoSource,
    /// A use has no exact identifier span.
    Inexact,
}

impl fmt::Display for RenameError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RenameError::Unsupported(kind) => {
                write!(formatter, "rename of {kind} is not supported")
            }
            RenameError::InvalidName(reason) => write!(formatter, "invalid new name: {reason}"),
            RenameError::NoDefinition => {
                formatter.write_str("no renameable declaration at this position")
            }
            RenameError::OutsideRootPackage => formatter
                .write_str("the rename would edit a declaration or file outside the root package"),
            RenameError::NoSource => {
                formatter.write_str("the rename would edit a generated or synthetic source")
            }
            RenameError::Inexact => {
                formatter.write_str("a use has no exact identifier span; the edit is refused")
            }
        }
    }
}

/// One code lens: the range of the function name and what it targets
/// (Phase 56 rev 27, Section 5.25).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeLens {
    pub range: Range,
    pub kind: analysis::LensKind,
    pub function: String,
}

/// Compatibility at the wire boundary: lsp-types 0.97 calls the standard
/// `workspace.diagnostics` capability `diagnostic`. Keep tower's initialize
/// lifecycle intact by normalizing the key before typed deserialization.
/// Its optional file-operation scheme serializes as null; omit it so clients
/// apply the standard wildcard semantics instead of rejecting every scheme.
pub struct DiagnosticRefreshService<S>(pub S);

impl<S> tower::Service<tower_lsp_server::jsonrpc::Request> for DiagnosticRefreshService<S>
where
    S: tower::Service<
        tower_lsp_server::jsonrpc::Request,
        Response = Option<tower_lsp_server::jsonrpc::Response>,
    >,
    S::Future: Send + 'static,
    S::Error: 'static,
{
    type Response = S::Response;
    type Error = S::Error;
    type Future = std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Self::Response, Self::Error>> + Send>,
    >;
    fn poll_ready(
        &mut self,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<(), Self::Error>> {
        self.0.poll_ready(cx)
    }
    fn call(&mut self, request: tower_lsp_server::jsonrpc::Request) -> Self::Future {
        if request.method() != "initialize" {
            return Box::pin(self.0.call(request));
        }
        let (method, id, mut params) = request.into_parts();
        if let Some(workspace) = params
            .as_mut()
            .and_then(|params| params.pointer_mut("/capabilities/workspace"))
            .and_then(serde_json::Value::as_object_mut)
        {
            if let Some(capability) = workspace.get("diagnostics").cloned() {
                workspace.insert("diagnostic".into(), capability);
            }
        }
        let mut request = tower_lsp_server::jsonrpc::Request::build(method);
        if let Some(params) = params {
            request = request.params(params);
        }
        if let Some(id) = id {
            request = request.id(id);
        }
        let future = self.0.call(request.finish());
        Box::pin(async move {
            Ok(future.await?.map(|response| {
                let (id, mut body) = response.into_parts();
                if let Ok(result) = &mut body {
                    for method in ["willRename", "didRename"] {
                        if let Some(filters) = result
                            .pointer_mut(&format!(
                                "/capabilities/workspace/fileOperations/{method}/filters"
                            ))
                            .and_then(serde_json::Value::as_array_mut)
                        {
                            for filter in filters {
                                if let Some(filter) = filter.as_object_mut() {
                                    if filter.get("scheme").is_some_and(serde_json::Value::is_null)
                                    {
                                        filter.remove("scheme");
                                    }
                                }
                            }
                        }
                    }
                }
                tower_lsp_server::jsonrpc::Response::from_parts(id, body)
            }))
        })
    }
}
