//! The analysis worker: one thread owns the `!Send` compiler state.
//!
//! The async protocol layer sends requests over a channel and receives owned
//! protocol data; no compiler value crosses the thread boundary (Phase 56 D3).

use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};

use analysis::{AnalysisOptions, Overlay};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::oneshot;

use crate::position::{Position, Range};
use crate::protocol::{
    CallHierarchyItem, CodeActionCandidate, CompletionCandidate, Diagnostic, DocumentHighlight,
    DocumentLink, DocumentSymbol, Hover, IncomingCall, InlayHint, Location, OutgoingCall,
    PrepareRename, RenameEdits, RenameError, SelectionRange, SemanticToken, Severity,
    SignatureHelp, TextEdit, TypeHierarchyItem, WorkspaceSymbol,
};
use crate::session::Session;

/// A message the worker sends to the protocol layer.
#[derive(Debug)]
pub enum WorkerEvent {
    /// File operations clear removed URIs before publishing the new layout.
    ClearDiagnostics { uris: Vec<String> },
    /// Diagnostics for one generation, grouped by file. `final_stage` is true
    /// when the semantic stage (or a panic) produced them, false for the
    /// front-end stage (Phase 56 rev 44).
    Diagnostics {
        generation: u64,
        files: BTreeMap<PathBuf, Vec<Diagnostic>>,
        final_stage: bool,
    },
    /// An analysis stage started; the server reports progress for it.
    Stage {
        generation: u64,
        stage: AnalysisStage,
    },
    /// The real source files and content hashes of a completed front end; the
    /// server keeps them as the persistent source cache (Phase 56 rev 57).
    Sources {
        generation: u64,
        hashes: Vec<(PathBuf, u64)>,
    },
    /// The running analysis generation was cancelled; no diagnostics are
    /// published and the previous ones stay visible (Phase 56 rev 52).
    AnalysisCancelled { generation: u64 },
    /// A non-fatal server message.
    Message { error: bool, message: String },
}

/// The two analysis stages the worker runs (Phase 56 rev 44).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnalysisStage {
    FrontEnd,
    Semantic,
}

enum Request {
    ClearDiagnostics(Vec<String>),
    SetInput(PathBuf),
    SetVirtualInput(PathBuf),
    SetSnapshotInput(PathBuf),
    Configure {
        rename_outside_root_package: bool,
        rename_split_shared_implementers: bool,
    },
    ConfigureAnalysis {
        options: AnalysisOptions,
    },
    Update {
        generation: u64,
        overlay: Overlay,
        cancellation: diag::cancel::Token,
    },
    Hover {
        generation: u64,
        path: PathBuf,
        position: Position,
        reply: oneshot::Sender<Option<Hover>>,
    },
    TypeDefinition {
        generation: u64,
        path: PathBuf,
        position: Position,
        reply: oneshot::Sender<Option<Location>>,
    },
    Declaration {
        generation: u64,
        path: PathBuf,
        position: Position,
        reply: oneshot::Sender<Option<Location>>,
    },
    Implementation {
        generation: u64,
        path: PathBuf,
        position: Position,
        reply: oneshot::Sender<Vec<Location>>,
    },
    PrepareTypeHierarchy {
        generation: u64,
        path: PathBuf,
        position: Position,
        reply: oneshot::Sender<Vec<TypeHierarchyItem>>,
    },
    Supertypes {
        generation: u64,
        data: String,
        reply: oneshot::Sender<Vec<TypeHierarchyItem>>,
    },
    Subtypes {
        generation: u64,
        data: String,
        reply: oneshot::Sender<Vec<TypeHierarchyItem>>,
    },
    SelectionRanges {
        generation: u64,
        path: PathBuf,
        positions: Vec<Position>,
        reply: oneshot::Sender<Vec<SelectionRange>>,
    },
    DocumentLinks {
        generation: u64,
        path: PathBuf,
        reply: oneshot::Sender<Vec<DocumentLink>>,
    },
    VirtualSource {
        generation: u64,
        uri: String,
        reply: oneshot::Sender<Option<String>>,
    },
    StdlibSource {
        uri: String,
        reply: oneshot::Sender<Option<String>>,
    },
    CodeLenses {
        generation: u64,
        path: PathBuf,
        reply: oneshot::Sender<Vec<crate::protocol::CodeLens>>,
    },
    FoldingRanges {
        generation: u64,
        path: PathBuf,
        reply: oneshot::Sender<Vec<analysis::FoldingRange>>,
    },
    Definition {
        generation: u64,
        path: PathBuf,
        position: Position,
        reply: oneshot::Sender<Option<Location>>,
    },
    References {
        generation: u64,
        path: PathBuf,
        position: Position,
        include_declaration: bool,
        reply: oneshot::Sender<Vec<Location>>,
    },
    DocumentHighlights {
        generation: u64,
        path: PathBuf,
        position: Position,
        reply: oneshot::Sender<Vec<DocumentHighlight>>,
    },
    PrepareCallHierarchy {
        generation: u64,
        path: PathBuf,
        position: Position,
        reply: oneshot::Sender<Vec<CallHierarchyItem>>,
    },
    IncomingCalls {
        generation: u64,
        data: String,
        reply: oneshot::Sender<Vec<IncomingCall>>,
    },
    OutgoingCalls {
        generation: u64,
        data: String,
        reply: oneshot::Sender<Vec<OutgoingCall>>,
    },
    /// Test seam (Phase 56 rev 58): the number of call-hierarchy indexes the
    /// session has built. Not part of the LSP surface.
    CallHierarchyBuilds {
        reply: oneshot::Sender<u64>,
    },
    SignatureHelp {
        generation: u64,
        path: PathBuf,
        position: Position,
        reply: oneshot::Sender<Option<SignatureHelp>>,
    },
    Formatting {
        generation: u64,
        path: PathBuf,
        range: Option<Range>,
        options: analysis::FormatOptions,
        reply: oneshot::Sender<Vec<TextEdit>>,
    },
    WorkspaceSymbols {
        generation: u64,
        query: String,
        reply: oneshot::Sender<Vec<WorkspaceSymbol>>,
    },
    WorkspaceDiagnostics {
        generation: u64,
        roots: Vec<PathBuf>,
        inputs: Vec<PathBuf>,
        overlay: Overlay,
        snapshot_roots: Vec<PathBuf>,
        reply: oneshot::Sender<BTreeMap<PathBuf, Vec<Diagnostic>>>,
    },
    DocumentSymbols {
        generation: u64,
        path: PathBuf,
        reply: oneshot::Sender<Vec<DocumentSymbol>>,
    },
    SemanticTokens {
        generation: u64,
        path: PathBuf,
        range: Option<Range>,
        reply: oneshot::Sender<Vec<SemanticToken>>,
    },
    InlayHints {
        generation: u64,
        path: PathBuf,
        range: Range,
        reply: oneshot::Sender<Vec<InlayHint>>,
    },
    Completion {
        generation: u64,
        path: PathBuf,
        position: Position,
        reply: oneshot::Sender<Vec<CompletionCandidate>>,
    },
    Rename {
        generation: u64,
        path: PathBuf,
        position: Position,
        new_name: String,
        reply: oneshot::Sender<Result<RenameEdits, RenameError>>,
    },
    PrepareRename {
        generation: u64,
        path: PathBuf,
        position: Position,
        reply: oneshot::Sender<Result<PrepareRename, RenameError>>,
    },
    WillRenameFiles {
        generation: u64,
        renames: Vec<(PathBuf, PathBuf)>,
        reply: oneshot::Sender<RenameEdits>,
    },
    CodeActions {
        generation: u64,
        path: PathBuf,
        range: Range,
        reply: oneshot::Sender<Vec<CodeActionCandidate>>,
    },
    Shutdown,
}

#[derive(Default)]
struct WorkerLifecycle {
    latest: Option<(u64, diag::cancel::Token)>,
    active: Option<(u64, diag::cancel::Token)>,
    stopped: bool,
    #[cfg(test)]
    before_analysis: Option<AnalysisPause>,
}

#[cfg(test)]
struct AnalysisPause {
    entered: std::sync::mpsc::SyncSender<diag::cancel::Token>,
    release: Receiver<()>,
}

struct RequestSender {
    channel: Sender<Request>,
    lifecycle: Arc<Mutex<WorkerLifecycle>>,
}

impl RequestSender {
    fn send(&self, request: Request) -> Result<(), std::sync::mpsc::SendError<()>> {
        let lifecycle = self.lifecycle.lock().unwrap();
        if lifecycle.stopped {
            return Err(std::sync::mpsc::SendError(()));
        }
        self.channel
            .send(request)
            .map_err(|_| std::sync::mpsc::SendError(()))
    }
}

/// The protocol layer's handle to the analysis worker.
pub struct Worker {
    navigation_origin: u64,
    tx: RequestSender,
    join: Option<std::thread::JoinHandle<()>>,
    cancellation: Arc<Mutex<WorkerLifecycle>>,
}

impl Worker {
    pub fn spawn(events: UnboundedSender<WorkerEvent>, latest: Arc<AtomicU64>) -> Worker {
        let (tx, rx) = std::sync::mpsc::channel();
        let cancellation = Arc::new(Mutex::new(WorkerLifecycle::default()));
        let running = cancellation.clone();
        let navigation_origin = crate::protocol::new_navigation_origin();
        // The compiler's recursive passes (parsing, constant folding, type
        // checking, HIR/MIR lowering) recurse in proportion to the source's
        // nesting and dependency depth. `tests/drop/deep_owned_chain.tn` (33
        // nested constructors) already overflows the default thread stack; the
        // driver runs the same passes on a 256 MiB thread
        // (`driver/src/main.rs::COMPILER_STACK_BYTES`), and the analysis worker
        // must match it or the editor dies with STATUS_STACK_OVERFLOW.
        let join = std::thread::Builder::new()
            .name("typednative-lsp-analysis".to_string())
            .stack_size(256 * 1024 * 1024)
            .spawn(move || run(rx, events, latest, navigation_origin, running))
            .expect("start the analysis worker");
        Worker {
            navigation_origin,
            tx: RequestSender {
                channel: tx,
                lifecycle: cancellation.clone(),
            },
            join: Some(join),
            cancellation,
        }
    }

    pub fn navigation_origin(&self) -> u64 {
        self.navigation_origin
    }

    pub async fn virtual_source(&self, generation: u64, uri: String) -> Option<String> {
        let (reply, response) = oneshot::channel();
        self.tx
            .send(Request::VirtualSource {
                generation,
                uri,
                reply,
            })
            .ok()?;
        response.await.ok().flatten()
    }

    pub fn set_input(&self, input: PathBuf) {
        let _ = self.tx.send(Request::SetInput(input));
    }

    pub fn clear_diagnostics(&self, uris: Vec<String>) {
        let _ = self.tx.send(Request::ClearDiagnostics(uris));
    }

    /// Sets an untitled buffer as the active compilation input (Phase 56 rev 53).
    pub fn set_virtual_input(&self, input: PathBuf) {
        let _ = self.tx.send(Request::SetVirtualInput(input));
    }

    pub fn set_snapshot_input(&self, input: PathBuf) {
        let _ = self.tx.send(Request::SetSnapshotInput(input));
    }

    /// The initialization-time rename opt-ins (Phase 56 rev 18).
    pub fn configure_rename(
        &self,
        rename_outside_root_package: bool,
        rename_split_shared_implementers: bool,
    ) {
        let _ = self.tx.send(Request::Configure {
            rename_outside_root_package,
            rename_split_shared_implementers,
        });
    }

    /// The analysis options read from the command line or the client's
    /// initialization/configuration settings (Phase 56 rev 37).
    pub fn configure_analysis(&self, options: AnalysisOptions) {
        let _ = self.tx.send(Request::ConfigureAnalysis { options });
    }

    pub fn update(&self, generation: u64, overlay: Overlay) {
        let cancellation = diag::cancel::Token::default();
        {
            let mut current = self.cancellation.lock().unwrap();
            if current.stopped {
                return;
            }
            current.latest = Some((generation, cancellation.clone()));
        }
        let _ = self.tx.send(Request::Update {
            generation,
            overlay,
            cancellation,
        });
    }

    /// Cancel a matching running owner, even with newer queued work. Otherwise
    /// only a matching latest generation can be signalled; stale owners do nothing.
    pub fn cancel(&self, generation: u64) {
        let current = self.cancellation.lock().unwrap();
        let target = current
            .active
            .as_ref()
            .filter(|(owner, _)| *owner == generation)
            .or_else(|| {
                current
                    .latest
                    .as_ref()
                    .filter(|(owner, _)| *owner == generation)
            });
        if let Some((_, token)) = target {
            token.cancel();
        }
    }

    /// Stop this project even while in-flight queries retain an `Arc<Worker>`.
    /// Idempotent and nonblocking: Drop joins after cooperative work exits.
    pub fn stop(&self) {
        let mut current = self.cancellation.lock().unwrap();
        if current.stopped {
            return;
        }
        current.stopped = true;
        if let Some((_, token)) = &current.latest {
            token.cancel();
        }
        if let Some((_, token)) = &current.active {
            token.cancel();
        }
        // Bypass the stopped sender to wake an idle receiver.
        let _ = self.tx.channel.send(Request::Shutdown);
    }

    pub async fn hover(&self, generation: u64, path: PathBuf, position: Position) -> Option<Hover> {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::Hover {
                generation,
                path,
                position,
                reply,
            })
            .is_err()
        {
            return None;
        }
        response.await.ok().flatten()
    }

    pub async fn type_definition(
        &self,
        generation: u64,
        path: PathBuf,
        position: Position,
    ) -> Option<Location> {
        let (reply, response) = oneshot::channel();
        self.tx
            .send(Request::TypeDefinition {
                generation,
                path,
                position,
                reply,
            })
            .ok()?;
        response.await.ok().flatten()
    }

    pub async fn declaration(
        &self,
        generation: u64,
        path: PathBuf,
        position: Position,
    ) -> Option<Location> {
        let (reply, response) = oneshot::channel();
        self.tx
            .send(Request::Declaration {
                generation,
                path,
                position,
                reply,
            })
            .ok()?;
        response.await.ok().flatten()
    }

    pub async fn implementations(
        &self,
        generation: u64,
        path: PathBuf,
        position: Position,
    ) -> Vec<Location> {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::Implementation {
                generation,
                path,
                position,
                reply,
            })
            .is_err()
        {
            return Vec::new();
        }
        response.await.unwrap_or_default()
    }

    pub async fn prepare_type_hierarchy(
        &self,
        generation: u64,
        path: PathBuf,
        position: Position,
    ) -> Vec<TypeHierarchyItem> {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::PrepareTypeHierarchy {
                generation,
                path,
                position,
                reply,
            })
            .is_err()
        {
            return Vec::new();
        }
        response.await.unwrap_or_default()
    }

    pub async fn supertypes(&self, generation: u64, data: String) -> Vec<TypeHierarchyItem> {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::Supertypes {
                generation,
                data,
                reply,
            })
            .is_err()
        {
            return Vec::new();
        }
        response.await.unwrap_or_default()
    }

    pub async fn subtypes(&self, generation: u64, data: String) -> Vec<TypeHierarchyItem> {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::Subtypes {
                generation,
                data,
                reply,
            })
            .is_err()
        {
            return Vec::new();
        }
        response.await.unwrap_or_default()
    }

    pub async fn selection_ranges(
        &self,
        generation: u64,
        path: PathBuf,
        positions: Vec<Position>,
    ) -> Vec<SelectionRange> {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::SelectionRanges {
                generation,
                path,
                positions,
                reply,
            })
            .is_err()
        {
            return Vec::new();
        }
        response.await.unwrap_or_default()
    }

    pub async fn document_links(&self, generation: u64, path: PathBuf) -> Vec<DocumentLink> {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::DocumentLinks {
                generation,
                path,
                reply,
            })
            .is_err()
        {
            return Vec::new();
        }
        response.await.unwrap_or_default()
    }

    pub async fn stdlib_source(&self, uri: String) -> Option<String> {
        let (reply, response) = oneshot::channel();
        self.tx.send(Request::StdlibSource { uri, reply }).ok()?;
        response.await.ok().flatten()
    }

    pub async fn code_lenses(
        &self,
        generation: u64,
        path: PathBuf,
    ) -> Vec<crate::protocol::CodeLens> {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::CodeLenses {
                generation,
                path,
                reply,
            })
            .is_err()
        {
            return Vec::new();
        }
        response.await.unwrap_or_default()
    }

    pub async fn folding_ranges(
        &self,
        generation: u64,
        path: PathBuf,
    ) -> Vec<analysis::FoldingRange> {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::FoldingRanges {
                generation,
                path,
                reply,
            })
            .is_err()
        {
            return Vec::new();
        }
        response.await.unwrap_or_default()
    }

    pub async fn definition(
        &self,
        generation: u64,
        path: PathBuf,
        position: Position,
    ) -> Option<Location> {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::Definition {
                generation,
                path,
                position,
                reply,
            })
            .is_err()
        {
            return None;
        }
        response.await.ok().flatten()
    }

    pub async fn references(
        &self,
        generation: u64,
        path: PathBuf,
        position: Position,
        include_declaration: bool,
    ) -> Vec<Location> {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::References {
                generation,
                path,
                position,
                include_declaration,
                reply,
            })
            .is_err()
        {
            return Vec::new();
        }
        response.await.unwrap_or_default()
    }

    pub async fn document_highlights(
        &self,
        generation: u64,
        path: PathBuf,
        position: Position,
    ) -> Vec<DocumentHighlight> {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::DocumentHighlights {
                generation,
                path,
                position,
                reply,
            })
            .is_err()
        {
            return Vec::new();
        }
        response.await.unwrap_or_default()
    }

    pub async fn prepare_call_hierarchy(
        &self,
        generation: u64,
        path: PathBuf,
        position: Position,
    ) -> Vec<CallHierarchyItem> {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::PrepareCallHierarchy {
                generation,
                path,
                position,
                reply,
            })
            .is_err()
        {
            return Vec::new();
        }
        response.await.unwrap_or_default()
    }

    pub async fn incoming_calls(&self, generation: u64, data: String) -> Vec<IncomingCall> {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::IncomingCalls {
                generation,
                data,
                reply,
            })
            .is_err()
        {
            return Vec::new();
        }
        response.await.unwrap_or_default()
    }

    pub async fn outgoing_calls(&self, generation: u64, data: String) -> Vec<OutgoingCall> {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::OutgoingCalls {
                generation,
                data,
                reply,
            })
            .is_err()
        {
            return Vec::new();
        }
        response.await.unwrap_or_default()
    }

    /// The number of call-hierarchy indexes the session has built (Phase 56
    /// rev 58 test seam).
    pub async fn call_hierarchy_builds(&self) -> u64 {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::CallHierarchyBuilds { reply })
            .is_err()
        {
            return 0;
        }
        response.await.unwrap_or(0)
    }

    pub async fn signature_help(
        &self,
        generation: u64,
        path: PathBuf,
        position: Position,
    ) -> Option<SignatureHelp> {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::SignatureHelp {
                generation,
                path,
                position,
                reply,
            })
            .is_err()
        {
            return None;
        }
        response.await.ok().flatten()
    }

    pub async fn formatting(
        &self,
        generation: u64,
        path: PathBuf,
        range: Option<Range>,
        options: analysis::FormatOptions,
    ) -> Vec<TextEdit> {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::Formatting {
                generation,
                path,
                range,
                options,
                reply,
            })
            .is_err()
        {
            return Vec::new();
        }
        response.await.unwrap_or_default()
    }

    pub async fn document_symbols(&self, generation: u64, path: PathBuf) -> Vec<DocumentSymbol> {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::DocumentSymbols {
                generation,
                path,
                reply,
            })
            .is_err()
        {
            return Vec::new();
        }
        response.await.unwrap_or_default()
    }

    pub async fn workspace_symbols(&self, generation: u64, query: String) -> Vec<WorkspaceSymbol> {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::WorkspaceSymbols {
                generation,
                query,
                reply,
            })
            .is_err()
        {
            return Vec::new();
        }
        response.await.unwrap_or_default()
    }

    pub async fn workspace_diagnostics(
        &self,
        generation: u64,
        roots: Vec<PathBuf>,
        inputs: Vec<PathBuf>,
        overlay: Overlay,
        snapshot_roots: Vec<PathBuf>,
    ) -> BTreeMap<PathBuf, Vec<Diagnostic>> {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::WorkspaceDiagnostics {
                generation,
                roots,
                inputs,
                overlay,
                snapshot_roots,
                reply,
            })
            .is_err()
        {
            return BTreeMap::new();
        }
        response.await.unwrap_or_default()
    }

    pub async fn semantic_tokens(
        &self,
        generation: u64,
        path: PathBuf,
        range: Option<Range>,
    ) -> Vec<SemanticToken> {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::SemanticTokens {
                generation,
                path,
                range,
                reply,
            })
            .is_err()
        {
            return Vec::new();
        }
        response.await.unwrap_or_default()
    }

    pub async fn inlay_hints(
        &self,
        generation: u64,
        path: PathBuf,
        range: Range,
    ) -> Vec<InlayHint> {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::InlayHints {
                generation,
                path,
                range,
                reply,
            })
            .is_err()
        {
            return Vec::new();
        }
        response.await.unwrap_or_default()
    }

    pub async fn completion(
        &self,
        generation: u64,
        path: PathBuf,
        position: Position,
    ) -> Vec<CompletionCandidate> {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::Completion {
                generation,
                path,
                position,
                reply,
            })
            .is_err()
        {
            return Vec::new();
        }
        response.await.unwrap_or_default()
    }

    pub async fn rename(
        &self,
        generation: u64,
        path: PathBuf,
        position: Position,
        new_name: String,
    ) -> Result<RenameEdits, RenameError> {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::Rename {
                generation,
                path,
                position,
                new_name,
                reply,
            })
            .is_err()
        {
            return Err(RenameError::NoDefinition);
        }
        response.await.unwrap_or(Err(RenameError::NoDefinition))
    }

    pub async fn prepare_rename(
        &self,
        generation: u64,
        path: PathBuf,
        position: Position,
    ) -> Result<PrepareRename, RenameError> {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::PrepareRename {
                generation,
                path,
                position,
                reply,
            })
            .is_err()
        {
            return Err(RenameError::NoDefinition);
        }
        response.await.unwrap_or(Err(RenameError::NoDefinition))
    }

    pub async fn will_rename_files(
        &self,
        generation: u64,
        renames: Vec<(PathBuf, PathBuf)>,
    ) -> RenameEdits {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::WillRenameFiles {
                generation,
                renames,
                reply,
            })
            .is_err()
        {
            return Vec::new();
        }
        response.await.unwrap_or_default()
    }

    pub async fn code_actions(
        &self,
        generation: u64,
        path: PathBuf,
        range: Range,
    ) -> Vec<CodeActionCandidate> {
        let (reply, response) = oneshot::channel();
        if self
            .tx
            .send(Request::CodeActions {
                generation,
                path,
                range,
                reply,
            })
            .is_err()
        {
            return Vec::new();
        }
        response.await.unwrap_or_default()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop();
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn run(
    rx: Receiver<Request>,
    events: UnboundedSender<WorkerEvent>,
    latest: Arc<AtomicU64>,
    navigation_origin: u64,
    cancellation_state: Arc<Mutex<WorkerLifecycle>>,
) {
    let mut session = Session::new(AnalysisOptions::default());
    session.set_navigation_origin(navigation_origin);
    while let Ok(request) = rx.recv() {
        if cancellation_state.lock().unwrap().stopped {
            break;
        }
        match request {
            Request::ClearDiagnostics(uris) => {
                let _ = events.send(WorkerEvent::ClearDiagnostics { uris });
            }
            Request::SetInput(input) => session.set_input(input),
            Request::SetVirtualInput(input) => session.set_virtual_input(input),
            Request::SetSnapshotInput(input) => session.set_snapshot_input(input),
            Request::Configure {
                rename_outside_root_package,
                rename_split_shared_implementers,
            } => session.configure_rename(
                rename_outside_root_package,
                rename_split_shared_implementers,
            ),
            Request::ConfigureAnalysis { options } => session.set_options(options),
            Request::Update {
                generation,
                overlay,
                cancellation,
            } => {
                {
                    let mut current = cancellation_state.lock().unwrap();
                    if current.stopped {
                        break;
                    }
                    current.active = Some((generation, cancellation.clone()));
                }
                #[cfg(test)]
                let pause = cancellation_state.lock().unwrap().before_analysis.take();
                #[cfg(test)]
                if let Some(pause) = pause {
                    let _ = pause.entered.send(cancellation.clone());
                    let _ = pause.release.recv();
                }
                cancellation.with(|| analyze(&mut session, &events, &latest, generation, &overlay));
                cancellation_state.lock().unwrap().active = None;
            }
            Request::Hover {
                generation,
                path,
                position,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.hover(&path, position)
                } else {
                    None
                };
                let _ = reply.send(answer);
            }
            Request::TypeDefinition {
                generation,
                path,
                position,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.type_definition(&path, position)
                } else {
                    None
                };
                let _ = reply.send(answer);
            }
            Request::Declaration {
                generation,
                path,
                position,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.declaration(&path, position)
                } else {
                    None
                };
                let _ = reply.send(answer);
            }
            Request::Implementation {
                generation,
                path,
                position,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.implementations(&path, position)
                } else {
                    Vec::new()
                };
                let _ = reply.send(answer);
            }
            Request::PrepareTypeHierarchy {
                generation,
                path,
                position,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.prepare_type_hierarchy(&path, position)
                } else {
                    Vec::new()
                };
                let _ = reply.send(answer);
            }
            Request::Supertypes {
                generation,
                data,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.type_hierarchy_supertypes(&data)
                } else {
                    Vec::new()
                };
                let _ = reply.send(answer);
            }
            Request::Subtypes {
                generation,
                data,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.type_hierarchy_subtypes(&data)
                } else {
                    Vec::new()
                };
                let _ = reply.send(answer);
            }
            Request::SelectionRanges {
                generation,
                path,
                positions,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.selection_ranges(&path, &positions)
                } else {
                    Vec::new()
                };
                let _ = reply.send(answer);
            }
            Request::DocumentLinks {
                generation,
                path,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.document_links(&path)
                } else {
                    Vec::new()
                };
                let _ = reply.send(answer);
            }
            Request::VirtualSource {
                generation,
                uri,
                reply,
            } => {
                let answer = if latest.load(Ordering::Relaxed) == generation {
                    session.virtual_source(&uri)
                } else {
                    None
                };
                let _ = reply.send(answer);
            }
            Request::StdlibSource { uri, reply } => {
                let _ = reply.send(session.stdlib_source(&uri));
            }
            Request::CodeLenses {
                generation,
                path,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.code_lenses(&path)
                } else {
                    Vec::new()
                };
                let _ = reply.send(answer);
            }
            Request::FoldingRanges {
                generation,
                path,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.folding_ranges(&path)
                } else {
                    Vec::new()
                };
                let _ = reply.send(answer);
            }
            Request::Definition {
                generation,
                path,
                position,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.definition(&path, position)
                } else {
                    None
                };
                let _ = reply.send(answer);
            }
            Request::References {
                generation,
                path,
                position,
                include_declaration,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.references(&path, position, include_declaration)
                } else {
                    Vec::new()
                };
                let _ = reply.send(answer);
            }
            Request::DocumentHighlights {
                generation,
                path,
                position,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.document_highlights(&path, position)
                } else {
                    Vec::new()
                };
                let _ = reply.send(answer);
            }
            Request::PrepareCallHierarchy {
                generation,
                path,
                position,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.prepare_call_hierarchy(&path, position)
                } else {
                    Vec::new()
                };
                let _ = reply.send(answer);
            }
            Request::IncomingCalls {
                generation,
                data,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.incoming_calls(&data)
                } else {
                    Vec::new()
                };
                let _ = reply.send(answer);
            }
            Request::OutgoingCalls {
                generation,
                data,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.outgoing_calls(&data)
                } else {
                    Vec::new()
                };
                let _ = reply.send(answer);
            }
            Request::CallHierarchyBuilds { reply } => {
                let _ = reply.send(session.call_hierarchy_builds());
            }
            Request::SignatureHelp {
                generation,
                path,
                position,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.signature_help(&path, position)
                } else {
                    None
                };
                let _ = reply.send(answer);
            }
            Request::Formatting {
                generation,
                path,
                range,
                options,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.formatting_with(&path, range, options)
                } else {
                    Vec::new()
                };
                let _ = reply.send(answer);
            }
            Request::WorkspaceSymbols {
                generation,
                query,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.workspace_symbols(&query)
                } else {
                    Vec::new()
                };
                let _ = reply.send(answer);
            }
            Request::WorkspaceDiagnostics {
                generation,
                roots,
                inputs,
                overlay,
                snapshot_roots,
                reply,
            } => {
                let answer = catch_unwind(AssertUnwindSafe(|| {
                    session.workspace_diagnostics_with_snapshots(
                        generation,
                        &roots,
                        &inputs,
                        &overlay,
                        &snapshot_roots,
                    )
                }))
                .unwrap_or_default();
                let _ = reply.send(answer);
            }
            Request::DocumentSymbols {
                generation,
                path,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.document_symbols(&path)
                } else {
                    Vec::new()
                };
                let _ = reply.send(answer);
            }
            Request::SemanticTokens {
                generation,
                path,
                range,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.semantic_tokens_in(&path, range)
                } else {
                    Vec::new()
                };
                let _ = reply.send(answer);
            }
            Request::InlayHints {
                generation,
                path,
                range,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.inlay_hints(&path, range)
                } else {
                    Vec::new()
                };
                let _ = reply.send(answer);
            }
            Request::Completion {
                generation,
                path,
                position,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.completion(&path, position)
                } else {
                    Vec::new()
                };
                let _ = reply.send(answer);
            }
            Request::Rename {
                generation,
                path,
                position,
                new_name,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.rename(&path, position, &new_name)
                } else {
                    Err(RenameError::NoDefinition)
                };
                let _ = reply.send(answer);
            }
            Request::PrepareRename {
                generation,
                path,
                position,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.prepare_rename(&path, position)
                } else {
                    Err(RenameError::NoDefinition)
                };
                let _ = reply.send(answer);
            }
            Request::WillRenameFiles {
                generation,
                renames,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.module_move_edits(&renames)
                } else {
                    Vec::new()
                };
                let _ = reply.send(answer);
            }
            Request::CodeActions {
                generation,
                path,
                range,
                reply,
            } => {
                let answer = if generation == latest.load(Ordering::Relaxed) {
                    session.code_actions(&path, range)
                } else {
                    Vec::new()
                };
                let _ = reply.send(answer);
            }
            Request::Shutdown => break,
        }
    }
}

fn analyze(
    session: &mut Session,
    events: &UnboundedSender<WorkerEvent>,
    latest: &AtomicU64,
    generation: u64,
    overlay: &Overlay,
) {
    let _ = events.send(WorkerEvent::Stage {
        generation,
        stage: AnalysisStage::FrontEnd,
    });
    // Test seam: hold the worker after the front-end stage begins, so the
    // stdio cancellation test can send the progress cancel deterministically.
    if let Some(milliseconds) = std::env::var("TN_LSP_TEST_ANALYSIS_PAUSE_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
    {
        std::thread::sleep(std::time::Duration::from_millis(milliseconds));
    }
    if diag::cancel::is_cancelled() {
        finish_cancelled(session, events, generation);
        return;
    }
    let frontend = catch_unwind(AssertUnwindSafe(|| {
        session.analyze_frontend(generation, overlay)
    }));
    // A generation cancelled during the front end publishes nothing: its
    // diagnostics may be a partial set built from a partially parsed crate.
    if diag::cancel::is_cancelled() {
        finish_cancelled(session, events, generation);
        return;
    }
    match frontend {
        Ok(Some(files)) => {
            let _ = events.send(WorkerEvent::Sources {
                generation,
                hashes: session.source_hashes(),
            });
            send_diagnostics(events, generation, files, false)
        }
        Ok(None) => return,
        Err(payload) => {
            report_panic(session, events, generation, &payload);
            return;
        }
    }
    if latest.load(Ordering::Relaxed) != generation {
        return;
    }
    if diag::cancel::is_cancelled() {
        finish_cancelled(session, events, generation);
        return;
    }
    let _ = events.send(WorkerEvent::Stage {
        generation,
        stage: AnalysisStage::Semantic,
    });
    let semantic = catch_unwind(AssertUnwindSafe(|| session.analyze_semantics(generation)));
    if diag::cancel::is_cancelled() {
        finish_cancelled(session, events, generation);
        return;
    }
    match semantic {
        Ok(Some(files)) => send_diagnostics(events, generation, files, true),
        Ok(None) => {}
        Err(payload) => report_panic(session, events, generation, &payload),
    }
}

fn finish_cancelled(session: &mut Session, events: &UnboundedSender<WorkerEvent>, generation: u64) {
    session.cancel(generation);
    let _ = events.send(WorkerEvent::AnalysisCancelled { generation });
}

fn send_diagnostics(
    events: &UnboundedSender<WorkerEvent>,
    generation: u64,
    files: BTreeMap<PathBuf, Vec<Diagnostic>>,
    final_stage: bool,
) {
    let _ = events.send(WorkerEvent::Diagnostics {
        generation,
        files,
        final_stage,
    });
}

fn report_panic(
    session: &Session,
    events: &UnboundedSender<WorkerEvent>,
    generation: u64,
    payload: &Box<dyn std::any::Any + Send>,
) {
    let message = panic_message(payload.as_ref());
    let mut files = BTreeMap::new();
    if let Some(input) = session.input() {
        files.insert(
            input.to_path_buf(),
            vec![Diagnostic {
                range: Range::zero(),
                severity: Severity::Error,
                code: "E9000".to_string(),
                code_description: Some("typednative-doc:/diagnostics/E9000".to_string()),
                message: format!("internal compiler error during analysis: {message}"),
                source: "typednative".to_string(),
                related: Vec::new(),
                unnecessary: false,
                deprecated: false,
            }],
        );
    }
    send_diagnostics(events, generation, files, true);
    let _ = events.send(WorkerEvent::Message {
        error: true,
        message: format!("analysis panicked: {message}"),
    });
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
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

    fn paused_worker() -> (
        Worker,
        tokio::sync::mpsc::UnboundedReceiver<WorkerEvent>,
        Arc<AtomicU64>,
        diag::cancel::Token,
        Sender<()>,
    ) {
        let (events, received) = tokio::sync::mpsc::unbounded_channel();
        let latest = Arc::new(AtomicU64::new(1));
        let worker = Worker::spawn(events, latest.clone());
        let (entered, active) = std::sync::mpsc::sync_channel(0);
        let (release, released) = std::sync::mpsc::channel();
        worker.cancellation.lock().unwrap().before_analysis = Some(AnalysisPause {
            entered,
            release: released,
        });
        worker.update(1, Overlay::default());
        let old = match active.recv_timeout(std::time::Duration::from_secs(20)) {
            Ok(token) => token,
            Err(error) => {
                let _ = release.send(());
                panic!("worker did not register its active invocation: {error}");
            }
        };
        (worker, received, latest, old, release)
    }

    #[test]
    fn explicit_cancel_targets_the_active_owner_then_ignores_it_after_completion() {
        let (worker, _events, latest, old, release_old) = paused_worker();
        latest.store(2, Ordering::Relaxed);
        worker.update(2, Overlay::default());
        let queued = worker
            .cancellation
            .lock()
            .unwrap()
            .latest
            .as_ref()
            .unwrap()
            .1
            .clone();
        let ordinary_edit_cancelled_old = old.with(diag::cancel::is_cancelled);
        worker.cancel(1);
        let active_owner_cancelled = old.with(diag::cancel::is_cancelled);
        let newer_queued_cancelled = queued.with(diag::cancel::is_cancelled);

        let (entered, next_active) = std::sync::mpsc::sync_channel(0);
        let (release_next, released) = std::sync::mpsc::channel();
        worker.cancellation.lock().unwrap().before_analysis = Some(AnalysisPause {
            entered,
            release: released,
        });
        release_old.send(()).unwrap();
        let active_two = match next_active.recv_timeout(std::time::Duration::from_secs(20)) {
            Ok(token) => token,
            Err(error) => {
                let _ = release_next.send(());
                worker.stop();
                panic!("replacement invocation did not start: {error}");
            }
        };
        latest.store(3, Ordering::Relaxed);
        worker.update(3, Overlay::default());
        let newest = worker
            .cancellation
            .lock()
            .unwrap()
            .latest
            .as_ref()
            .unwrap()
            .1
            .clone();
        worker.cancel(1);
        let stale_cancelled_active_two = active_two.with(diag::cancel::is_cancelled);
        let stale_cancelled_newest = newest.with(diag::cancel::is_cancelled);
        worker.stop();
        release_next.send(()).unwrap();
        drop(worker);

        assert!(!ordinary_edit_cancelled_old);
        assert!(
            active_owner_cancelled,
            "visible running owner must remain cancellable"
        );
        assert!(
            !newer_queued_cancelled,
            "cancel(1) must never signal generation 2"
        );
        assert!(
            !stale_cancelled_active_two,
            "completed owner 1 cannot cancel active 2"
        );
        assert!(
            !stale_cancelled_newest,
            "completed owner 1 cannot cancel queued 3"
        );
    }

    #[test]
    fn drop_cancels_an_old_active_token_after_a_new_update_is_queued() {
        let (mut worker, mut events, latest, old, release) = paused_worker();
        latest.store(2, Ordering::Relaxed);
        worker.update(2, Overlay::default());
        let ordinary_edit_cancelled_old = old.with(diag::cancel::is_cancelled);
        // Retain the join separately so even a failing regression can release
        // the deterministic pause before joining the real analysis thread.
        let join = worker.join.take().unwrap();
        drop(worker);
        let drop_cancelled_old = old.with(diag::cancel::is_cancelled);
        release.send(()).unwrap();
        join.join().unwrap();
        assert!(!ordinary_edit_cancelled_old);
        assert!(
            drop_cancelled_old,
            "Drop must signal the actual old invocation"
        );
        while let Ok(event) = events.try_recv() {
            assert!(!matches!(event, WorkerEvent::Stage { generation: 2, .. }));
        }
    }

    #[tokio::test]
    async fn stop_discards_queued_updates_and_queries_while_a_handle_is_retained() {
        let (worker, mut events, latest, old, release) = paused_worker();
        let worker = Arc::new(worker);
        let retained = worker.clone();
        latest.store(3, Ordering::Relaxed);
        worker.update(2, Overlay::default());
        worker.update(3, Overlay::default());
        worker.cancel(0);
        worker.cancel(2);
        let stale_cancel_signalled_old = old.with(diag::cancel::is_cancelled);
        let newest = worker
            .cancellation
            .lock()
            .unwrap()
            .latest
            .as_ref()
            .unwrap()
            .1
            .clone();
        let (reply, queued_query) = oneshot::channel();
        assert!(worker
            .tx
            .send(Request::Hover {
                generation: 3,
                path: PathBuf::from("unused.tn"),
                position: Position {
                    line: 0,
                    character: 0
                },
                reply,
            })
            .is_ok());
        worker.stop();
        worker.stop();
        let stop_signalled_old = old.with(diag::cancel::is_cancelled);
        let stop_signalled_newest = newest.with(diag::cancel::is_cancelled);
        worker.update(4, Overlay::default());
        let recorded_generation = worker
            .cancellation
            .lock()
            .unwrap()
            .latest
            .as_ref()
            .unwrap()
            .0;
        let rejected_send = worker
            .tx
            .send(Request::SetInput(PathBuf::from("unused.tn")))
            .is_err();
        drop(worker);
        release.send(()).unwrap();
        let queued = tokio::time::timeout(std::time::Duration::from_secs(20), queued_query)
            .await
            .expect("stopping must close queued query replies");
        assert!(
            queued.is_err(),
            "the queued query must be discarded, not executed"
        );
        assert!(!stale_cancel_signalled_old);
        assert!(stop_signalled_old);
        assert!(stop_signalled_newest);
        assert_eq!(recorded_generation, 3, "updates after stop must be ignored");
        assert!(rejected_send);
        assert!(retained
            .hover(
                3,
                PathBuf::from("unused.tn"),
                Position {
                    line: 0,
                    character: 0
                }
            )
            .await
            .is_none());
        // The retained Arc prevents Drop: only explicit stop can end the loop.
        while let Some(event) =
            tokio::time::timeout(std::time::Duration::from_secs(20), events.recv())
                .await
                .expect("stopped worker must exit even with a retained handle")
        {
            assert!(
                !matches!(
                    event,
                    WorkerEvent::Stage {
                        generation: 2..,
                        ..
                    }
                ),
                "no queued generation may start after stop"
            );
        }
        drop(retained);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn superseding_a_cancelled_generation_starts_fresh_and_ignores_a_late_cancel() {
        let scratch = test_support::scratch::Scratch::new("lsp-worker-cancel-generations");
        let path = scratch.path().join("main.tn");
        std::fs::write(&path, "function main(): void { let n: i32 = true; }\n").unwrap();
        let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
        let latest = Arc::new(AtomicU64::new(1));
        let worker = Worker::spawn(events, latest.clone());
        worker.set_input(path);
        worker.update(1, Overlay::default());
        worker.cancel(1);
        latest.store(2, Ordering::Relaxed);
        worker.update(2, Overlay::default());
        worker.cancel(1);
        loop {
            let event = tokio::time::timeout(std::time::Duration::from_secs(20), received.recv())
                .await
                .expect("the replacement analysis finishes")
                .unwrap();
            if let WorkerEvent::Diagnostics {
                generation: 2,
                files,
                final_stage: true,
            } = event
            {
                assert!(files
                    .values()
                    .flatten()
                    .any(|diagnostic| diagnostic.code == "E0301"));
                break;
            }
            assert!(
                !matches!(event, WorkerEvent::AnalysisCancelled { generation: 2 }),
                "an old cancel must not affect the replacement generation"
            );
        }
    }

    #[test]
    fn a_panic_payload_becomes_a_message() {
        assert_eq!(panic_message(&"forced"), "forced");
        assert_eq!(panic_message(&"forced".to_string()), "forced");
    }
}
