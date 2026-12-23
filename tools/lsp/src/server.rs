//! The tower-lsp adapter (Phase 56 sections 4, 5 and 10).
#![allow(clippy::mutable_key_type)] // `Uri` is an immutable, interned string.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use analysis::{normalize_path, AnalysisOptions, Overlay};
use serde_json::Value;
use std::str::FromStr;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use tower_lsp_server::jsonrpc::{Error, ErrorCode, Result};
use tower_lsp_server::lsp_types::Uri as Url;
use tower_lsp_server::lsp_types::{
    CallHierarchyIncomingCall, CallHierarchyIncomingCallsParams, CallHierarchyItem,
    CallHierarchyOutgoingCall, CallHierarchyOutgoingCallsParams, CallHierarchyPrepareParams,
    CallHierarchyServerCapability, CodeAction, CodeActionKind, CodeActionOptions,
    CodeActionOrCommand, CodeActionParams, CodeActionProviderCapability, CodeActionResponse,
    CodeDescription, CodeLens as LspCodeLens, CodeLensOptions, CodeLensParams, Command,
    CompletionItem, CompletionItemKind, CompletionOptions, CompletionParams, CompletionResponse,
    CompletionTextEdit, DeclarationCapability, Diagnostic as LspDiagnostic, DiagnosticOptions,
    DiagnosticServerCapabilities, DiagnosticSeverity, DiagnosticTag, DidChangeConfigurationParams,
    DidChangeTextDocumentParams, DidChangeWatchedFilesParams, DidChangeWorkspaceFoldersParams,
    DidCloseTextDocumentParams, DidOpenTextDocumentParams, DidSaveTextDocumentParams,
    DocumentDiagnosticParams, DocumentDiagnosticReport, DocumentDiagnosticReportResult,
    DocumentFormattingParams, DocumentHighlight as LspDocumentHighlight, DocumentHighlightKind,
    DocumentHighlightParams, DocumentLink as LspDocumentLink, DocumentLinkOptions,
    DocumentLinkParams, DocumentRangeFormattingParams, DocumentSymbol as LspDocumentSymbol,
    DocumentSymbolParams, DocumentSymbolResponse, Documentation, ExecuteCommandOptions,
    ExecuteCommandParams, FileOperationFilter, FileOperationPattern, FileOperationPatternKind,
    FileOperationRegistrationOptions, FoldingRange, FoldingRangeKind, FoldingRangeParams,
    FoldingRangeProviderCapability, FullDocumentDiagnosticReport, GotoDefinitionParams,
    GotoDefinitionResponse, Hover as LspHover, HoverContents, HoverParams, HoverProviderCapability,
    ImplementationProviderCapability, InitializeParams, InitializeResult,
    InlayHint as LspInlayHint, InlayHintKind, InlayHintLabel, InlayHintOptions, InlayHintParams,
    InlayHintServerCapabilities, InsertTextFormat, Location as LspLocation, MarkupContent,
    MarkupKind, MessageType, NumberOrString, OneOf, ParameterInformation, ParameterLabel,
    PositionEncodingKind, PrepareRenameResponse, ProgressParams, ProgressParamsValue,
    ProgressToken, ReferenceParams, Registration, RelatedFullDocumentDiagnosticReport,
    RelatedUnchangedDocumentDiagnosticReport, RenameFilesParams, RenameOptions, RenameParams,
    SaveOptions, SelectionRange as LspSelectionRange, SelectionRangeParams,
    SelectionRangeProviderCapability, SemanticTokenModifier, SemanticTokenType, SemanticTokens,
    SemanticTokensDeltaParams, SemanticTokensEdit, SemanticTokensFullDeltaResult,
    SemanticTokensFullOptions, SemanticTokensLegend, SemanticTokensOptions, SemanticTokensParams,
    SemanticTokensRangeParams, SemanticTokensRangeResult, SemanticTokensResult,
    SemanticTokensServerCapabilities, ServerCapabilities, ServerInfo,
    SignatureHelp as LspSignatureHelp, SignatureHelpOptions, SignatureHelpParams,
    SignatureInformation, SymbolInformation, SymbolKind as LspSymbolKind,
    TextDocumentPositionParams, TextDocumentSyncCapability, TextDocumentSyncKind,
    TextDocumentSyncOptions, TextDocumentSyncSaveOptions, TextEdit as LspTextEdit,
    TypeDefinitionProviderCapability, TypeHierarchyItem as LspTypeHierarchyItem,
    TypeHierarchyPrepareParams, TypeHierarchySubtypesParams, TypeHierarchySupertypesParams,
    UnchangedDocumentDiagnosticReport, WorkDoneProgress, WorkDoneProgressBegin,
    WorkDoneProgressCreateParams, WorkDoneProgressEnd, WorkDoneProgressOptions,
    WorkDoneProgressReport, WorkspaceDiagnosticParams, WorkspaceDiagnosticReport,
    WorkspaceDiagnosticReportResult, WorkspaceDocumentDiagnosticReport, WorkspaceEdit,
    WorkspaceFileOperationsServerCapabilities, WorkspaceFoldersServerCapabilities,
    WorkspaceFullDocumentDiagnosticReport, WorkspaceLocation, WorkspaceServerCapabilities,
    WorkspaceSymbol, WorkspaceSymbolOptions, WorkspaceSymbolParams,
    WorkspaceUnchangedDocumentDiagnosticReport,
};
use tower_lsp_server::{Client, LanguageServer, UriExt};

use crate::position::{Position, Range};
use crate::protocol::{
    CallHierarchyItem as ProtocolCallHierarchyItem, CodeActionCandidate, CompletionCandidate,
    Diagnostic, DocumentHighlight as ProtocolHighlight, DocumentLink as ProtocolDocumentLink,
    DocumentSymbol, HighlightKind, Hover, IncomingCall as ProtocolIncomingCall, InlayHint,
    LinkTarget, Location, OutgoingCall as ProtocolOutgoingCall, RenameEdits, RenameError,
    SelectionRange as ProtocolSelectionRange, SemanticToken, Severity,
    SignatureHelp as ProtocolSignatureHelp, TextEdit,
    TypeHierarchyItem as ProtocolTypeHierarchyItem, WorkspaceSymbol as ProtocolWorkspaceSymbol,
};
use crate::worker::{AnalysisStage, Worker, WorkerEvent};

/// A project key: a workspace folder's normalized root, or the empty path for
/// the default project (a file outside every folder or an untitled buffer).
type ProjectId = PathBuf;

/// One folder's worker: its own `Session`, generation counter and analysis
/// thread. Analyses of different folders run simultaneously (Phase 56 rev 54).
#[derive(Clone)]
struct ProjectWorker {
    worker: Arc<Worker>,
    latest: Arc<AtomicU64>,
}

/// The language server backend.
pub struct Backend {
    client: Client,
    state: Arc<Mutex<State>>,
    /// One worker per project key (Phase 56 rev 54).
    projects: Arc<Mutex<HashMap<ProjectId, ProjectWorker>>>,
    /// The analysis options the next generation uses: the command-line
    /// defaults, overridden by `initializationOptions` and
    /// `workspace/didChangeConfiguration` (Phase 56 rev 37).
    options: Arc<Mutex<AnalysisOptions>>,
}

/// Documents whose client URI has no local path: `untitled:` buffers and every
/// other non-`file:` URI (a remote workspace, a virtual FS). Each gets an
/// absolute virtual analysis path under the compiler's temporary directory;
/// every result maps back to the client URI. The pair of maps is the server's
/// document abstraction for those URIs.
#[derive(Default, Clone)]
struct VirtualDocuments {
    by_path: HashMap<PathBuf, Url>,
    by_uri: HashMap<Url, PathBuf>,
}

impl VirtualDocuments {
    fn path(&self, uri: &Url) -> Option<PathBuf> {
        self.by_uri.get(uri).cloned()
    }

    fn register(&mut self, uri: Url, path: PathBuf) {
        self.by_uri.insert(uri.clone(), path.clone());
        self.by_path.insert(path, uri);
    }

    fn remove(&mut self, uri: &Url, path: &Path) {
        self.by_uri.remove(uri);
        self.by_path.remove(path);
    }

    fn contains_path(&self, path: &Path) -> bool {
        self.by_path.contains_key(path)
    }

    fn map(&self) -> &HashMap<PathBuf, Url> {
        &self.by_path
    }

    fn clone_map(&self) -> HashMap<PathBuf, Url> {
        self.by_path.clone()
    }
}

#[derive(Default)]
struct State {
    /// Empty workspace reports retire diagnostics retained by workspace-pull clients.
    closed_virtual_uris: HashSet<Url>,
    initialized: bool,
    diagnostic_refresh_supported: bool,
    diagnostic_refresh_pending: bool,
    diagnostic_refresh_serial: u64,
    diagnostic_refresh_lifecycle_dirty: bool,
    diagnostic_refresh_publication: Option<(ProjectId, u64)>,
    /// Client-enumerated non-file roots and their last accepted disk snapshot.
    remote: HashMap<ProjectId, crate::remote::RemoteRoot>,
    remote_sources: HashMap<ProjectId, Overlay>,
    /// Removed remote roots retained only to authorize relocation of their open buffers.
    retired_remote_roots: HashMap<Url, crate::remote::RemoteRoot>,
    pending_file_renames: Option<PendingFileRenames>,
    /// The default project's current input (a file outside every folder or an
    /// untitled buffer). A folder project's input lives in `folder_inputs`.
    input: Option<PathBuf>,
    /// The overlay of each project; a file belongs to the project selected by
    /// `project_for_path`, and the untitled/default files to the empty key.
    overlays: HashMap<ProjectId, Overlay>,
    /// The newest analysis generation per project.
    generations: HashMap<ProjectId, u64>,
    /// Never reuse an analysis identity when a workspace folder is recreated.
    next_generation: u64,
    /// The analyzed real source files and content hashes of each project's last
    /// completed front end (Phase 56 rev 57). A watched file whose bytes still
    /// hash to the analyzed text is a cache hit.
    project_sources: HashMap<ProjectId, HashMap<PathBuf, u64>>,
    /// Diagnostics of each project's last publication, per file.
    files_by_project: HashMap<ProjectId, BTreeMap<PathBuf, Vec<Diagnostic>>>,
    /// The files each project published in its last generation.
    published_by_project: HashMap<ProjectId, HashSet<PathBuf>>,
    /// The merged diagnostics of every project (pull requests, rev 20).
    files: BTreeMap<PathBuf, Vec<Diagnostic>>,
    diagnostic_generation: u64,
    /// The result id of each project's last publication (rev 55). A document
    /// report and every related document of the same project share it.
    diagnostic_generations: HashMap<ProjectId, u64>,
    /// Bumped on every scheduled change; keys the workspace-scan cache.
    scan_generation: u64,
    /// Multi-root workspaces (rev 23/54): every registered folder and the
    /// project input chosen for it. Every folder is analyzed; `active_root` is
    /// only the most recently focused one (fallback and progress display).
    roots: Vec<PathBuf>,
    folder_inputs: HashMap<PathBuf, PathBuf>,
    /// The input each project's worker currently analyzes (the folder's entry
    /// point or the last file opened/edited in it; the default project holds a
    /// file outside every folder or an untitled buffer).
    current_inputs: HashMap<ProjectId, PathBuf>,
    active_root: Option<PathBuf>,
    /// The `.tn` files the client has open, most recently opened last. The file
    /// being edited becomes its project's input so a module outside the entry
    /// point's import graph still gets diagnostics (rev 29).
    open_files: Vec<PathBuf>,
    /// Authoritative client text, including clean buffers excluded from analysis overlays.
    open_buffers: HashMap<PathBuf, String>,
    /// Open remote sources whose catalogue root was removed; one snapshot-only project per buffer.
    orphaned_inputs: HashSet<PathBuf>,
    orphan_provider_trees: HashMap<PathBuf, PathBuf>,
    /// The client supports dynamic registration for type hierarchy (the
    /// pinned `lsp-types` 0.94 has no static `typeHierarchyProvider` field).
    type_hierarchy_registration: bool,
    /// The client preserves `data` and resolves code actions separately
    /// (Phase 56 rev 41). When false, actions carry their edit eagerly.
    code_action_resolve: bool,
    /// The client supports `window/workDoneProgress/create` (Phase 56 rev 44).
    progress_supported: bool,
    /// The client supports `workspaceSymbol/resolve` (Phase 56 rev 61). When
    /// true, `workspace/symbol` returns nested symbols without a range and the
    /// resolve handler fills the location.
    symbol_resolve: bool,
    /// The create request succeeded; `$/progress` may be sent.
    progress_created: bool,
    /// The project and generation whose analysis owns the active progress
    /// token. With parallel folders only one project reports at a time.
    progress_generation: Option<(ProjectId, u64)>,
    /// The last full token answer per document, for `semanticTokens/full/delta`
    /// (Phase 56 rev 35).
    semantic: HashMap<Url, SemanticCache>,
    /// Non-local documents (untitled and every other non-`file:` client URI):
    /// the virtual path the analysis and overlay use, and the client URI every
    /// result about it must carry.
    documents: VirtualDocuments,
}

/// One document's last semantic-token answer: the result id the client will
/// send back and the encoded data that id names.
struct SemanticCache {
    result_id: String,
    data: Vec<tower_lsp_server::lsp_types::SemanticToken>,
}

impl Backend {
    pub fn new(client: Client) -> Backend {
        Backend::with_options(client, AnalysisOptions::default())
    }

    /// The server with the command line's analysis options as the defaults.
    pub fn with_options(client: Client, options: AnalysisOptions) -> Backend {
        let backend = Backend {
            client: client.clone(),
            state: Arc::new(Mutex::new(State::default())),
            projects: Arc::new(Mutex::new(HashMap::new())),
            options: Arc::new(Mutex::new(options.clone())),
        };
        backend.ensure_project(&ProjectId::new(), &options);
        backend
    }

    /// Starts the analysis of one project's input (initialize and a folder
    /// added to the workspace), sending the input before the update.
    fn start_project_analysis(&self, project: ProjectId, input: PathBuf) {
        let (generation, overlay, _virtual_input) = {
            let mut state = self.state.lock().unwrap();
            state.current_inputs.insert(project.clone(), input.clone());
            state.project_sources.remove(&project);
            if project.is_empty() {
                state.input = Some(input.clone());
            }
            let generation = bump_generation(&mut state, &project);
            let overlay = analysis_overlay(&state, &project);
            let virtual_input =
                state.remote.contains_key(&project) || state.documents.contains_path(&input);
            (generation, overlay, virtual_input)
        };
        let project_worker = self.project_worker(&project);
        self.configure_input(&project_worker.worker, &project, input);
        project_worker.latest.store(generation, Ordering::Relaxed);
        project_worker.worker.update(generation, overlay);
    }

    fn remove_project(&self, project: &Path) {
        let removed = {
            let mut projects = self.projects.lock().unwrap();
            if let Some(worker) = projects.get(project) {
                worker.worker.stop();
            }
            projects.remove(project)
        };
        drop(removed);
    }

    fn configure_input(&self, worker: &Worker, project: &Path, input: PathBuf) {
        let state = self.state.lock().unwrap();
        if state.orphaned_inputs.contains(&input) || state.remote.contains_key(project) {
            worker.set_snapshot_input(input);
        } else if state.documents.contains_path(&input) {
            worker.set_virtual_input(input);
        } else {
            worker.set_input(input);
        }
    }

    /// The worker of `project`, created on first use with the current options.
    fn ensure_project(&self, project: &Path, options: &AnalysisOptions) -> ProjectWorker {
        let mut projects = self.projects.lock().unwrap();
        if let Some(project_worker) = projects.get(project) {
            return project_worker.clone();
        }
        let (events, events_rx) = unbounded_channel();
        let latest = Arc::new(AtomicU64::new(0));
        let worker = Worker::spawn(events, latest.clone());
        worker.configure_analysis(options.clone());
        worker.configure_rename(
            options.rename_outside_root_package,
            options.rename_split_shared_implementers,
        );
        let project_worker = ProjectWorker {
            worker: Arc::new(worker),
            latest,
        };
        projects.insert(project.to_path_buf(), project_worker.clone());
        drop(projects);
        let pump_state = self.state.clone();
        let pump_client = self.client.clone();
        let pump_project = project.to_path_buf();
        let origin = project_worker.worker.navigation_origin();
        tokio::spawn(async move {
            event_pump(pump_client, pump_state, pump_project, events_rx, origin).await;
        });
        project_worker
    }

    fn project_worker(&self, project: &Path) -> ProjectWorker {
        let options = self.options.lock().unwrap().clone();
        self.ensure_project(project, &options)
    }

    /// The project that owns `path`: the longest registered folder prefix, or
    /// the default project.
    fn project_for(&self, path: &Path) -> ProjectId {
        if let Some((origin, _)) = path.to_str().and_then(crate::protocol::navigation_origin) {
            if let Some((project, _)) = self
                .projects
                .lock()
                .unwrap()
                .iter()
                .find(|(_, worker)| worker.worker.navigation_origin() == origin)
            {
                return project.clone();
            }
        }
        let state = self.state.lock().unwrap();
        project_for_path(&state, path)
    }

    fn project_generation(&self, project: &Path) -> u64 {
        self.state
            .lock()
            .unwrap()
            .generations
            .get(project)
            .copied()
            .unwrap_or(0)
    }

    /// The worker and generation for a request about `path`.
    fn worker_and_generation(&self, path: &Path) -> (ProjectWorker, u64) {
        let project = self.project_for(path);
        (
            self.project_worker(&project),
            self.project_generation(&project),
        )
    }

    fn navigation_worker(&self, uri: &str) -> Option<(ProjectWorker, u64)> {
        let (origin, generation) = crate::protocol::navigation_origin(uri)?;
        let (project, worker) = {
            let projects = self.projects.lock().unwrap();
            let (project, worker) = projects
                .iter()
                .find(|(_, worker)| worker.worker.navigation_origin() == origin)?;
            (project.clone(), worker.clone())
        };
        let active = self
            .state
            .lock()
            .unwrap()
            .current_inputs
            .contains_key(&project);
        (active && worker.latest.load(Ordering::Relaxed) == generation)
            .then_some((worker, generation))
    }

    /// A definition id is local to one project's analysis generation.
    fn hierarchy_worker(&self, data: Option<Value>) -> Option<(ProjectWorker, HierarchyData)> {
        let data: HierarchyData = serde_json::from_value(data?).ok()?;
        if !self
            .state
            .lock()
            .unwrap()
            .current_inputs
            .contains_key(&data.project)
            || self.project_generation(&data.project) != data.generation
        {
            return None;
        }
        let worker = self.projects.lock().unwrap().get(&data.project)?.clone();
        Some((worker, data))
    }

    /// Every current project worker, in project-key order (the empty default
    /// project first).
    fn all_projects(&self) -> Vec<(ProjectId, ProjectWorker)> {
        let projects = self.projects.lock().unwrap();
        let mut all: Vec<_> = projects
            .iter()
            .map(|(project, worker)| (project.clone(), worker.clone()))
            .collect();
        all.sort_by(|left, right| left.0.cmp(&right.0));
        all
    }

    /// Applies the analysis/rename options to every existing project worker.
    fn configure_projects(&self, options: &AnalysisOptions) {
        let workers: Vec<ProjectWorker> = self.projects.lock().unwrap().values().cloned().collect();
        for project_worker in workers {
            project_worker.worker.configure_analysis(options.clone());
            project_worker.worker.configure_rename(
                options.rename_outside_root_package,
                options.rename_split_shared_implementers,
            );
        }
    }

    /// The path of an already-open document: a normalized local file path or
    /// the virtual path assigned to a non-local URI (`untitled:`, a remote or
    /// virtual FS).
    fn document_path(&self, uri: &Url) -> Option<PathBuf> {
        if is_readonly_uri(uri) {
            self.navigation_worker(uri.as_str())?;
            return Some(PathBuf::from(uri.as_str()));
        }
        if let Some(path) = file_uri_path(uri) {
            return Some(path);
        }
        if !is_virtual_uri(uri) {
            return None;
        }
        self.state.lock().unwrap().documents.path(uri)
    }

    /// Registers a non-local document the first time it is opened. A
    /// non-TypedNative document is ignored.
    fn open_document_path(&self, uri: &Url, language_id: &str) -> Option<PathBuf> {
        if is_readonly_uri(uri) {
            return None;
        }
        if let Some(path) = file_uri_path(uri) {
            return Some(path);
        }
        if !is_virtual_uri(uri) || language_id != "typednative" {
            return None;
        }
        let mut state = self.state.lock().unwrap();
        state.closed_virtual_uris.remove(uri);
        if let Some(path) = state.documents.path(uri) {
            return Some(path.clone());
        }
        let path = state
            .remote
            .values()
            .filter_map(|root| {
                root.source_path(uri)
                    .map(|path| (root.uri.as_str().len(), path))
            })
            .max_by_key(|(length, _)| *length)
            .map(|(_, path)| path)
            .unwrap_or_else(|| normalize_path(&virtual_document_path(uri)));
        state.documents.register(uri.clone(), path.clone());
        Some(path)
    }

    /// The virtual document map for the protocol converters (a small clone; a
    /// lock is never held across an await).
    fn virtual_uris(&self) -> HashMap<PathBuf, Url> {
        self.state.lock().unwrap().documents.clone_map()
    }

    fn schedule(&self, change: Change) {
        let mut input_action: Option<(ProjectId, PathBuf, bool)> = None;
        let mut updates: Vec<(ProjectId, u64, Overlay)> = Vec::new();
        {
            let mut state = self.state.lock().unwrap();
            match change {
                Change::Open { path, text } => {
                    let project = project_for_path(&state, &path);
                    if !project.is_empty() {
                        state.active_root = Some(project.clone());
                    }
                    if is_tn(&path) && !state.open_files.contains(&path) {
                        state.open_files.push(path.clone());
                    }
                    if project.is_empty() {
                        state.input = Some(path.clone());
                    }
                    state.open_buffers.insert(path.clone(), text.clone());
                    set_buffer_text(&mut state, &project, &path, text);
                    input_action = focus_input(&mut state, &project, &path);
                    let generation = bump_generation(&mut state, &project);
                    updates.push((
                        project.clone(),
                        generation,
                        analysis_overlay(&state, &project),
                    ));
                }
                Change::Edit { path, changes } => {
                    let project = project_for_path(&state, &path);
                    if !project.is_empty() {
                        state.active_root = Some(project.clone());
                    }
                    let mut text = state
                        .open_buffers
                        .get(&path)
                        .cloned()
                        .or_else(|| {
                            state
                                .overlays
                                .get(&project)
                                .and_then(|overlay| overlay.get(&path))
                                .map(str::to_owned)
                        })
                        .or_else(|| {
                            (!state.documents.contains_path(&path))
                                .then(|| std::fs::read_to_string(&path).ok())
                                .flatten()
                        })
                        .unwrap_or_default();
                    apply_content_changes(&mut text, &changes);
                    state.open_buffers.insert(path.clone(), text.clone());
                    set_buffer_text(&mut state, &project, &path, text);
                    input_action = focus_input(&mut state, &project, &path);
                    let generation = bump_generation(&mut state, &project);
                    updates.push((
                        project.clone(),
                        generation,
                        analysis_overlay(&state, &project),
                    ));
                }
                Change::Save { path, text } => {
                    if let Some(text) = &text {
                        state.open_buffers.insert(path.clone(), text.clone());
                    }
                    let project = project_for_path(&state, &path);
                    if !project.is_empty() {
                        state.active_root = Some(project.clone());
                    }
                    if state
                        .remote
                        .get(&project)
                        .is_some_and(|root| root.generation.is_some())
                    {
                        let saved = text.clone().or_else(|| {
                            state
                                .overlays
                                .get(&project)
                                .and_then(|overlay| overlay.get(&path))
                                .map(str::to_owned)
                        });
                        if let Some(saved) = saved {
                            state
                                .remote_sources
                                .entry(project.clone())
                                .or_default()
                                .set(&path, saved);
                        }
                    }
                    let remove = match text {
                        None => true,
                        Some(text) => {
                            project_overlay(&mut state, &project).get(&path) == Some(text.as_str())
                        }
                    };
                    // A virtual document has no local disk copy to fall back to.
                    if remove && !state.documents.contains_path(&path) {
                        project_overlay(&mut state, &project).remove(&path);
                    }
                    input_action = focus_input(&mut state, &project, &path);
                    let generation = bump_generation(&mut state, &project);
                    updates.push((
                        project.clone(),
                        generation,
                        analysis_overlay(&state, &project),
                    ));
                }
                Change::Close { path } => {
                    state.open_buffers.remove(&path);
                    let project = project_for_path(&state, &path);
                    project_overlay(&mut state, &project).remove(&path);
                    state.open_files.retain(|open| open != &path);
                    if state.current_inputs.get(&project) == Some(&path) {
                        let fallback = state
                            .open_files
                            .iter()
                            .rev()
                            .find(|open| project_for_path(&state, open) == project)
                            .cloned()
                            .or_else(|| {
                                if project.is_empty() {
                                    None
                                } else {
                                    state.folder_inputs.get(&project).cloned()
                                }
                            });
                        match fallback {
                            Some(fallback) => {
                                state
                                    .current_inputs
                                    .insert(project.clone(), fallback.clone());
                                if project.is_empty() {
                                    state.input = Some(fallback.clone());
                                }
                                input_action = Some((
                                    project.clone(),
                                    fallback.clone(),
                                    state.documents.contains_path(&fallback),
                                ));
                            }
                            None => {
                                state.current_inputs.remove(&project);
                                if project.is_empty() {
                                    state.input = None;
                                }
                            }
                        }
                    }
                    if state.active_root.as_ref() == Some(&project) {
                        state.active_root = state.roots.first().cloned();
                    }
                    if state.current_inputs.contains_key(&project) {
                        let generation = bump_generation(&mut state, &project);
                        updates.push((
                            project.clone(),
                            generation,
                            analysis_overlay(&state, &project),
                        ));
                    }
                }
                Change::Refresh => {
                    let projects: Vec<ProjectId> = state.current_inputs.keys().cloned().collect();
                    for project in projects {
                        let generation = bump_generation(&mut state, &project);
                        updates.push((
                            project.clone(),
                            generation,
                            analysis_overlay(&state, &project),
                        ));
                    }
                }
                Change::RefreshProject(project) => {
                    if state.current_inputs.contains_key(&project) {
                        let generation = bump_generation(&mut state, &project);
                        updates.push((
                            project.clone(),
                            generation,
                            analysis_overlay(&state, &project),
                        ));
                    }
                }
            }
            state.scan_generation += 1;
        }
        if let Some((project, input, _virtual_input)) = input_action {
            let project_worker = self.project_worker(&project);
            self.configure_input(&project_worker.worker, &project, input);
        }
        for (project, generation, overlay) in updates {
            let project_worker = self.project_worker(&project);
            project_worker.latest.store(generation, Ordering::Relaxed);
            project_worker.worker.update(generation, overlay);
        }
    }

    /// The custom `typednative/stdlibContent` request the VS Code
    /// `TextDocumentContentProvider` uses for a synthetic standard-library
    /// document (Phase 56 rev 33).
    pub async fn stdlib_content(&self, params: Value) -> Result<Value> {
        let uri = params
            .get("uri")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::invalid_params("the request needs a `uri` string"))?;
        if crate::protocol::navigation_origin(uri).is_some() {
            return self.source_content(params).await;
        }
        if uri.contains('?') {
            return Ok(Value::Null);
        }
        for (_, project_worker) in self.all_projects() {
            if let Some(text) = project_worker.worker.stdlib_source(uri.to_string()).await {
                return Ok(Value::String(text));
            }
        }
        Ok(Value::Null)
    }

    /// Read-only content from the exact worker and generation named by the URI.
    pub async fn source_content(&self, params: Value) -> Result<Value> {
        let uri = params
            .get("uri")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::invalid_params("the request needs a `uri` string"))?;
        let Some((worker, generation)) = self.navigation_worker(uri) else {
            return Ok(Value::Null);
        };
        Ok(worker
            .worker
            .virtual_source(generation, uri.to_string())
            .await
            .map(Value::String)
            .unwrap_or(Value::Null))
    }

    /// Full client filesystem snapshot for one explicitly registered remote root.
    pub async fn remote_workspace(&self, params: Value) -> Result<Value> {
        let snapshot: crate::remote::Snapshot = serde_json::from_value(params)
            .map_err(|_| Error::invalid_params("invalid remote workspace snapshot"))?;
        let (project, generation, input, overlay, removed, peers) = {
            let mut state = self.state.lock().unwrap();
            let root = state
                .remote
                .values()
                .find(|root| root.uri == snapshot.root_uri)
                .cloned()
                .ok_or_else(|| Error::invalid_params("remote root is not registered"))?;
            if root
                .generation
                .is_some_and(|current| snapshot.generation <= current)
            {
                return Ok(serde_json::json!({"accepted":false}));
            }
            let mut baseline = Overlay::new();
            let mut sources = Vec::new();
            let mut seen = HashSet::new();
            for source in snapshot.files {
                let owner = state
                    .remote
                    .values()
                    .filter(|candidate| candidate.source_path(&source.uri).is_some())
                    .max_by_key(|candidate| candidate.uri.as_str().len());
                if owner.is_none_or(|owner| owner.uri != root.uri) {
                    return Err(Error::invalid_params(
                        "source belongs to a different workspace root",
                    ));
                }
                let path = root
                    .source_path(&source.uri)
                    .filter(|path| {
                        crate::remote::valid_relative(&source.relative_path)
                            && *path == root.path.join(&source.relative_path)
                    })
                    .ok_or_else(|| {
                        Error::invalid_params(
                            "source URI and relative path must stay inside the root",
                        )
                    })?;
                if !seen.insert(path.clone()) {
                    return Err(Error::invalid_params("duplicate remote source"));
                }
                if !is_tn(&path)
                    && !matches!(
                        path.file_name().and_then(|name| name.to_str()),
                        Some("package.tn.json" | "tn.lock")
                    )
                {
                    return Err(Error::invalid_params("unsupported remote source kind"));
                }
                baseline.set(&path, source.text);
                sources.push((path, source.uri));
            }
            if seen
                .iter()
                .any(|path| path.ancestors().skip(1).any(|parent| seen.contains(parent)))
            {
                return Err(Error::invalid_params(
                    "a remote file cannot contain another source",
                ));
            }
            let mut directories = HashSet::new();
            for directory in snapshot.directories {
                let owner = state
                    .remote
                    .values()
                    .filter(|candidate| candidate.directory_path(&directory.uri).is_some())
                    .max_by_key(|candidate| candidate.uri.as_str().len());
                if owner.is_none_or(|owner| owner.uri != root.uri) {
                    return Err(Error::invalid_params(
                        "directory belongs to a different workspace root",
                    ));
                }
                let path = root
                    .directory_path(&directory.uri)
                    .filter(|path| {
                        (directory.relative_path.is_empty()
                            || crate::remote::valid_relative(&directory.relative_path))
                            && *path == root.path.join(&directory.relative_path)
                    })
                    .ok_or_else(|| {
                        Error::invalid_params(
                            "directory URI and relative path must stay inside the root",
                        )
                    })?;
                if !directories.insert(path.clone())
                    || path.ancestors().any(|parent| seen.contains(parent))
                {
                    return Err(Error::invalid_params(
                        "duplicate directory or remote file/directory conflict",
                    ));
                }
                baseline.add_directory(path);
            }
            // Validate everything before mutating any live source or URI mapping.
            let tree = root.provider_tree.clone();
            let project = root.path;
            let open = state.overlays.get(&project);
            let removed: Vec<_> = state
                .documents
                .by_path
                .keys()
                .filter(|path| folder_for_roots(&state.roots, path).as_ref() == Some(&project))
                .filter(|path| {
                    !seen.contains(*path) && !open.is_some_and(|open| open.contains(*path))
                })
                .cloned()
                .collect();
            let removed_uris = removed
                .iter()
                .filter_map(|path| {
                    state
                        .documents
                        .by_path
                        .get(path)
                        .map(|uri| uri.as_str().to_string())
                })
                .collect();
            for path in &removed {
                if let Some(uri) = state.documents.by_path.get(path).cloned() {
                    state.documents.remove(&uri, path);
                }
                state.files.remove(path);
                for files in state.files_by_project.values_mut() {
                    files.remove(path);
                }
            }
            for (path, uri) in &sources {
                state.closed_virtual_uris.remove(uri);
                state.documents.register(uri.clone(), path.clone());
            }
            let mut candidates: Vec<_> = sources
                .iter()
                .map(|(path, _)| path.clone())
                .filter(|path| is_tn(path))
                .collect();
            candidates.sort();
            let preferred = [
                project.join("src/main.tn"),
                project.join("main.tn"),
                project.join("src/lib.tn"),
                project.join("lib.tn"),
            ]
            .into_iter()
            .find(|path| seen.contains(path))
            .or_else(|| candidates.first().cloned());
            if let Some(preferred) = &preferred {
                state
                    .folder_inputs
                    .insert(project.clone(), preferred.clone());
            } else {
                state.folder_inputs.remove(&project);
            }
            let input = state
                .current_inputs
                .get(&project)
                .filter(|input| {
                    seen.contains(*input)
                        || state
                            .overlays
                            .get(&project)
                            .is_some_and(|open| open.contains(input))
                })
                .cloned()
                .or(preferred);
            if let Some(input) = &input {
                state.current_inputs.insert(project.clone(), input.clone());
            } else {
                state.current_inputs.remove(&project);
            }
            state
                .remote
                .get_mut(&project)
                .expect("registered root")
                .generation = Some(snapshot.generation);
            state.remote_sources.insert(project.clone(), baseline);
            state.project_sources.remove(&project);
            state.scan_generation += 1;
            let generation = bump_generation(&mut state, &project);
            let overlay = analysis_overlay(&state, &project);
            // A changed catalogue can satisfy a previously unresolved dependency too.
            let peers: Vec<_> = state
                .current_inputs
                .iter()
                .filter(|(peer, _)| {
                    *peer != &project && provider_tree(&state, peer) == Some(tree.as_path())
                })
                .map(|(peer, input)| (peer.clone(), input.clone()))
                .collect();
            let peers = peers
                .into_iter()
                .map(|(peer, input)| {
                    let generation = bump_generation(&mut state, &peer);
                    let overlay = analysis_overlay(&state, &peer);
                    (peer, input, generation, overlay)
                })
                .collect::<Vec<_>>();
            (project, generation, input, overlay, removed_uris, peers)
        };
        let worker = self.project_worker(&project);
        worker.latest.store(generation, Ordering::Relaxed);
        worker.worker.clear_diagnostics(removed);
        if let Some(input) = input {
            worker.worker.set_snapshot_input(input);
            worker.worker.update(generation, overlay);
        }
        for (project, input, generation, overlay) in peers {
            let worker = self.project_worker(&project);
            worker.latest.store(generation, Ordering::Relaxed);
            self.configure_input(&worker.worker, &project, input);
            worker.worker.update(generation, overlay);
        }
        queue_diagnostic_refresh(&self.client, &self.state, None);
        Ok(serde_json::json!({"accepted":true}))
    }

    /// The custom `typednative/explain` request behind a diagnostic's
    /// `codeDescription` link and the `typednative-doc:` virtual document
    /// (Phase 56 rev 49).
    pub async fn explain_code(&self, params: Value) -> Result<Value> {
        let code = params
            .get("code")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::invalid_params("the request needs a `code` string"))?;
        Ok(diag::explain::explanation(code)
            .map(|entry| Value::String(diag::explain::render_markdown(entry)))
            .unwrap_or(Value::Null))
    }

    /// The custom `typednative/diagnosticsInRange` request (Phase 56 rev 56):
    /// the published diagnostics of the document's project that intersect a
    /// UTF-16 range, without re-running the analysis.
    pub async fn diagnostics_in_range(&self, params: Value) -> Result<Value> {
        let uri = params
            .get("textDocument")
            .and_then(|document| document.get("uri"))
            .and_then(Value::as_str)
            .ok_or_else(|| Error::invalid_params("the request needs `textDocument.uri`"))?;
        let uri = Url::from_str(uri)
            .map_err(|_| Error::invalid_params("`textDocument.uri` is not a URL"))?;
        let range = params
            .get("range")
            .cloned()
            .ok_or_else(|| Error::invalid_params("the request needs a `range`"))?;
        let range: tower_lsp_server::lsp_types::Range = serde_json::from_value(range)
            .map_err(|_| Error::invalid_params("`range` is malformed"))?;
        let range = from_lsp_range(range);
        if (range.end.line, range.end.character) < (range.start.line, range.start.character) {
            return Err(Error::invalid_params("`range.end` precedes `range.start`"));
        }
        let Some(path) = self.document_path(&uri) else {
            return Ok(serde_json::json!({ "resultId": "0", "items": [] }));
        };
        let project = self.project_for(&path);
        let (items, result_id, uris) = {
            let state = self.state.lock().unwrap();
            let items = state
                .files_by_project
                .get(&project)
                .and_then(|files| files.get(&path))
                .map(|diagnostics| {
                    diagnostics
                        .iter()
                        .filter(|diagnostic| range_intersects(diagnostic.range, range))
                        .cloned()
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            (
                items,
                state
                    .diagnostic_generations
                    .get(&project)
                    .copied()
                    .unwrap_or(0)
                    .to_string(),
                state.documents.clone_map(),
            )
        };
        Ok(serde_json::json!({
            "resultId": result_id,
            "items": to_lsp_diagnostics(items, &uris),
        }))
    }

    /// Test seam (Phase 56 rev 58): the number of call-hierarchy indexes the
    /// project sessions have built. The protocol test uses it to prove that a
    /// repeated query at one generation reuses one index; it is not an LSP
    /// method.
    pub async fn call_hierarchy_builds(&self) -> u64 {
        let mut total = 0u64;
        for (_, project_worker) in self.all_projects() {
            total = total.saturating_add(project_worker.worker.call_hierarchy_builds().await);
        }
        total
    }

    /// The `window/workDoneProgress/cancel` notification (Phase 56 rev 52).
    /// A matching analysis token requests cancellation of the running
    /// generation; the worker polls the flag at its stages and item loops.
    pub async fn cancel_progress(&self, params: Value) {
        let token = params.get("token").and_then(Value::as_str);
        if token != Some("typednative/analysis") {
            return;
        }
        let owner = {
            let state = self.state.lock().unwrap();
            state.progress_generation.clone()
        };
        if let Some((project, generation)) = owner {
            let worker = self.projects.lock().unwrap().get(&project).cloned();
            if let Some(worker) = worker {
                worker.worker.cancel(generation);
            }
        }
    }
}

enum Change {
    Open {
        path: PathBuf,
        text: String,
    },
    Edit {
        path: PathBuf,
        changes: Vec<(Option<Range>, String)>,
    },
    Save {
        path: PathBuf,
        text: Option<String>,
    },
    Close {
        path: PathBuf,
    },
    Refresh,
    RefreshProject(ProjectId),
}

impl LanguageServer for Backend {
    async fn initialize(&self, params: InitializeParams) -> Result<InitializeResult> {
        let (root, input) = choose_project(&params);
        // Multi-root workspaces (rev 23/54): register every folder and the
        // project input chosen for it. Every folder is analyzed; the first
        // folder is the initial focus for fallback and progress display.
        let mut roots = workspace_roots(&params);
        let remote_roots = remote_workspace_roots(&params);
        for remote in &remote_roots {
            if !roots.contains(&remote.path) {
                roots.push(remote.path.clone());
            }
        }
        let mut folder_inputs = HashMap::new();
        for folder in &roots {
            if let Some(chosen) = project_input(folder) {
                folder_inputs.insert(folder.clone(), chosen);
            }
        }
        let mut default_input = None;
        if let Some(input) = &input {
            match folder_for_roots(&roots, input) {
                Some(project) => {
                    folder_inputs.insert(project, input.clone());
                }
                None => default_input = Some(input.clone()),
            }
        }
        // Phase 56 rev 18/37: the editor's initialization options opt into the
        // rename behaviors that are unsafe by default and select the analysis
        // switches (no-GC, strict memory, partial moves, target CPU/features).
        let initialization = params.initialization_options.as_ref();
        let mut options = self.options.lock().unwrap().clone();
        if let Some(initialization) = initialization {
            options.rename_outside_root_package = initialization
                .get("renameOutsideRootPackage")
                .and_then(Value::as_bool)
                .unwrap_or(options.rename_outside_root_package);
            options.rename_split_shared_implementers = initialization
                .get("renameSplitSharedImplementers")
                .and_then(Value::as_bool)
                .unwrap_or(options.rename_split_shared_implementers);
            apply_analysis_settings(&mut options, initialization);
        }
        *self.options.lock().unwrap() = options.clone();
        self.configure_projects(&options);
        let type_hierarchy_registration = params
            .capabilities
            .text_document
            .as_ref()
            .and_then(|document| document.type_hierarchy.as_ref())
            .and_then(|hierarchy| hierarchy.dynamic_registration)
            .unwrap_or(false);
        // A client that preserves `data` and resolves `edit` lazily gets the
        // action without its edit; every other client gets the eager edit so
        // the fix still applies (Phase 56 rev 41).
        let code_action_resolve = params
            .capabilities
            .text_document
            .as_ref()
            .and_then(|document| document.code_action.as_ref())
            .map(|code_action| {
                code_action.data_support == Some(true)
                    && code_action
                        .resolve_support
                        .as_ref()
                        .is_some_and(|support| support.properties.iter().any(|p| p == "edit"))
            })
            .unwrap_or(false);
        let progress_supported = params
            .capabilities
            .window
            .as_ref()
            .and_then(|window| window.work_done_progress)
            .unwrap_or(false);
        let diagnostic_refresh_supported = params
            .capabilities
            .workspace
            .as_ref()
            .and_then(|workspace| workspace.diagnostic.as_ref())
            .and_then(|diagnostic| diagnostic.refresh_support)
            .unwrap_or(false);
        let symbol_resolve = params
            .capabilities
            .workspace
            .as_ref()
            .and_then(|workspace| workspace.symbol.as_ref())
            .and_then(|symbol| symbol.resolve_support.as_ref())
            .is_some();
        {
            let mut state = self.state.lock().unwrap();
            state.roots = roots.clone();
            for remote in remote_roots {
                state.remote.insert(remote.path.clone(), remote);
            }
            state.folder_inputs = folder_inputs.clone();
            state.active_root = root.or_else(|| roots.first().cloned());
            state.type_hierarchy_registration = type_hierarchy_registration;
            state.code_action_resolve = code_action_resolve;
            state.progress_supported = progress_supported;
            state.symbol_resolve = symbol_resolve;
            state.diagnostic_refresh_supported = diagnostic_refresh_supported;
            for (project, input) in &folder_inputs {
                state.current_inputs.insert(project.clone(), input.clone());
                state.overlays.entry(project.clone()).or_default();
            }
            if let Some(input) = &default_input {
                state.current_inputs.insert(ProjectId::new(), input.clone());
                state.input = Some(input.clone());
            }
        }
        // Prepare inputs without starting analysis before the handshake completes.
        for (project, input) in &folder_inputs {
            self.project_worker(project).worker.set_input(input.clone());
        }
        if let Some(input) = default_input {
            self.project_worker(&ProjectId::new())
                .worker
                .set_input(input);
        }
        Ok(InitializeResult {
            capabilities: ServerCapabilities {
                position_encoding: Some(PositionEncodingKind::UTF16),
                workspace: Some(WorkspaceServerCapabilities {
                    workspace_folders: Some(WorkspaceFoldersServerCapabilities {
                        supported: Some(true),
                        change_notifications: Some(OneOf::Left(true)),
                    }),
                    file_operations: Some(WorkspaceFileOperationsServerCapabilities {
                        will_rename: Some(FileOperationRegistrationOptions {
                            filters: rename_file_filters(),
                        }),
                        did_rename: Some(FileOperationRegistrationOptions {
                            filters: rename_file_filters(),
                        }),
                        ..Default::default()
                    }),
                }),
                text_document_sync: Some(TextDocumentSyncCapability::Options(
                    TextDocumentSyncOptions {
                        open_close: Some(true),
                        change: Some(TextDocumentSyncKind::INCREMENTAL),
                        will_save: None,
                        will_save_wait_until: None,
                        save: Some(TextDocumentSyncSaveOptions::SaveOptions(SaveOptions {
                            include_text: Some(true),
                        })),
                    },
                )),
                hover_provider: Some(HoverProviderCapability::Simple(true)),
                definition_provider: Some(OneOf::Left(true)),
                declaration_provider: Some(DeclarationCapability::Simple(true)),
                implementation_provider: Some(ImplementationProviderCapability::Simple(true)),
                type_definition_provider: Some(TypeDefinitionProviderCapability::Simple(true)),
                selection_range_provider: Some(SelectionRangeProviderCapability::Simple(true)),
                document_link_provider: Some(DocumentLinkOptions {
                    resolve_provider: Some(false),
                    work_done_progress_options: WorkDoneProgressOptions {
                        work_done_progress: None,
                    },
                }),
                // `lsp-types` 0.94.1 has no static `typeHierarchyProvider`
                // field; the server registers the request dynamically in
                // `initialized` and records the intent here for clients and
                // tests that read `experimental`.
                experimental: Some(serde_json::json!({
                    "typednative": {
                        "typeHierarchyProvider": true,
                        "diagnosticsInRange": true
                    }
                })),
                code_lens_provider: Some(CodeLensOptions {
                    resolve_provider: Some(false),
                }),
                folding_range_provider: Some(FoldingRangeProviderCapability::Simple(true)),
                references_provider: Some(OneOf::Left(true)),
                document_highlight_provider: Some(OneOf::Left(true)),
                signature_help_provider: Some(SignatureHelpOptions {
                    trigger_characters: Some(vec!["(".to_string(), ",".to_string()]),
                    retrigger_characters: Some(vec![",".to_string()]),
                    work_done_progress_options: WorkDoneProgressOptions {
                        work_done_progress: None,
                    },
                }),
                document_formatting_provider: Some(OneOf::Left(true)),
                document_range_formatting_provider: Some(OneOf::Left(true)),
                workspace_symbol_provider: Some(OneOf::Right(WorkspaceSymbolOptions {
                    work_done_progress_options: WorkDoneProgressOptions {
                        work_done_progress: None,
                    },
                    resolve_provider: Some(true),
                })),
                document_symbol_provider: Some(OneOf::Left(true)),
                call_hierarchy_provider: Some(CallHierarchyServerCapability::Simple(true)),
                diagnostic_provider: Some(DiagnosticServerCapabilities::Options(
                    DiagnosticOptions {
                        identifier: Some("typednative".to_string()),
                        inter_file_dependencies: true,
                        workspace_diagnostics: true,
                        work_done_progress_options: WorkDoneProgressOptions {
                            work_done_progress: None,
                        },
                    },
                )),
                semantic_tokens_provider: Some(
                    SemanticTokensServerCapabilities::SemanticTokensOptions(
                        SemanticTokensOptions {
                            work_done_progress_options: WorkDoneProgressOptions {
                                work_done_progress: None,
                            },
                            legend: semantic_legend(),
                            range: Some(true),
                            full: Some(SemanticTokensFullOptions::Delta { delta: Some(true) }),
                        },
                    ),
                ),
                inlay_hint_provider: Some(OneOf::Right(InlayHintServerCapabilities::Options(
                    InlayHintOptions {
                        work_done_progress_options: WorkDoneProgressOptions {
                            work_done_progress: None,
                        },
                        resolve_provider: Some(false),
                    },
                ))),
                completion_provider: Some(CompletionOptions {
                    resolve_provider: Some(true),
                    trigger_characters: Some(vec![
                        ".".to_string(),
                        "@".to_string(),
                        ":".to_string(),
                    ]),
                    ..Default::default()
                }),
                rename_provider: Some(OneOf::Right(RenameOptions {
                    prepare_provider: Some(true),
                    work_done_progress_options: WorkDoneProgressOptions {
                        work_done_progress: None,
                    },
                })),
                code_action_provider: Some(CodeActionProviderCapability::Options(
                    CodeActionOptions {
                        work_done_progress_options: WorkDoneProgressOptions {
                            work_done_progress: None,
                        },
                        code_action_kinds: Some(vec![
                            CodeActionKind::QUICKFIX,
                            CodeActionKind::REFACTOR_REWRITE,
                        ]),
                        resolve_provider: Some(true),
                    },
                )),
                execute_command_provider: Some(ExecuteCommandOptions {
                    commands: vec!["typednative.reanalyze".to_string()],
                    work_done_progress_options: WorkDoneProgressOptions {
                        work_done_progress: None,
                    },
                }),
                ..Default::default()
            },
            server_info: Some(ServerInfo {
                name: "typednative-lsp".to_string(),
                version: Some(env!("CARGO_PKG_VERSION").to_string()),
            }),
        })
    }

    async fn initialized(&self, _params: tower_lsp_server::lsp_types::InitializedParams) {
        self.state.lock().unwrap().initialized = true;
        let (register, progress) = {
            let state = self.state.lock().unwrap();
            (state.type_hierarchy_registration, state.progress_supported)
        };
        if register {
            let _ = self
                .client
                .register_capability(vec![Registration {
                    id: "typednative-type-hierarchy".to_string(),
                    method: "textDocument/prepareTypeHierarchy".to_string(),
                    register_options: Some(serde_json::json!({
                        "documentSelector": [{ "language": "typednative" }]
                    })),
                }])
                .await;
        }
        if progress {
            let token = analysis_progress_token();
            let created = self
                .client
                .send_request::<tower_lsp_server::lsp_types::request::WorkDoneProgressCreate>(
                    WorkDoneProgressCreateParams {
                        token: token.clone(),
                    },
                )
                .await
                .is_ok();
            if created {
                self.state.lock().unwrap().progress_created = true;
            }
        }
        // Before the handshake completes the protocol client suppresses diagnostics.
        let inputs = {
            let state = self.state.lock().unwrap();
            state
                .current_inputs
                .iter()
                .filter(|(project, _)| !state.generations.contains_key(*project))
                .map(|(project, input)| (project.clone(), input.clone()))
                .collect::<Vec<_>>()
        };
        for (project, input) in inputs {
            self.start_project_analysis(project, input);
        }
    }

    async fn shutdown(&self) -> Result<()> {
        self.state.lock().unwrap().initialized = false;
        let workers: Vec<_> = self.projects.lock().unwrap().values().cloned().collect();
        for worker in workers {
            worker.worker.stop();
        }
        Ok(())
    }

    async fn did_open(&self, params: DidOpenTextDocumentParams) {
        let Some(path) =
            self.open_document_path(&params.text_document.uri, &params.text_document.language_id)
        else {
            return;
        };
        self.schedule(Change::Open {
            path,
            text: params.text_document.text,
        });
    }

    async fn did_change(&self, params: DidChangeTextDocumentParams) {
        if is_readonly_uri(&params.text_document.uri) {
            return;
        }
        let Some(path) = self.document_path(&params.text_document.uri) else {
            return;
        };
        let changes = params
            .content_changes
            .into_iter()
            .map(|change| (change.range.map(from_lsp_range), change.text))
            .collect();
        self.schedule(Change::Edit { path, changes });
    }

    async fn did_save(&self, params: DidSaveTextDocumentParams) {
        if is_readonly_uri(&params.text_document.uri) {
            return;
        }
        let Some(path) = self.document_path(&params.text_document.uri) else {
            return;
        };
        self.schedule(Change::Save {
            path,
            text: params.text,
        });
    }

    async fn did_close(&self, params: DidCloseTextDocumentParams) {
        if is_readonly_uri(&params.text_document.uri) {
            return;
        }
        let uri = params.text_document.uri;
        let Some(path) = self.document_path(&uri) else {
            return;
        };
        self.schedule(Change::Close { path: path.clone() });
        let project = self.project_for(&path);
        let orphan = {
            let mut state = self.state.lock().unwrap();
            let orphan = state.orphaned_inputs.remove(&path);
            state.orphan_provider_trees.remove(&path);
            if orphan {
                state.generations.remove(&project);
                state.overlays.remove(&project);
                state.project_sources.remove(&project);
                state.files_by_project.remove(&project);
                state.published_by_project.remove(&project);
                merge_project_files(&mut state);
            }
            orphan
        };
        if orphan {
            self.remove_project(&project);
        }
        if !self
            .state
            .lock()
            .unwrap()
            .current_inputs
            .contains_key(&project)
        {
            let origin = self
                .projects
                .lock()
                .unwrap()
                .get(&project)
                .map(|worker| worker.worker.navigation_origin());
            if let Some(origin) = origin {
                let client = self.client.clone();
                tokio::spawn(async move {
                    client
                        .send_notification::<SourceInvalidated>(
                            serde_json::json!({"origin":origin,"generation":null}),
                        )
                        .await;
                });
            }
        }

        // A non-local document has no file to re-read and no later analysis
        // event that names it: clear its diagnostics and mapping now.
        let remote = {
            let state = self.state.lock().unwrap();
            folder_for(&state, &path).is_some_and(|project| {
                state
                    .remote
                    .get(&project)
                    .is_some_and(|root| root.generation.is_some())
                    && state
                        .remote_sources
                        .get(&project)
                        .is_some_and(|baseline| baseline.contains(&path))
            })
        };
        if is_virtual_uri(&uri) && !remote {
            let project = self.project_for(&path);
            {
                let mut state = self.state.lock().unwrap();
                if let Some(files) = state.files_by_project.get_mut(&project) {
                    files.remove(&path);
                }
                if let Some(published) = state.published_by_project.get_mut(&project) {
                    published.remove(&path);
                }
                merge_project_files(&mut state);
                state.documents.remove(&uri, &path);
                state.closed_virtual_uris.insert(uri.clone());
            }
            // The handler must not wait on the client socket: a pending
            // notification could fill the channel while the client is not
            // polling it. The event pump's task sends the clear.
            let client = self.client.clone();
            tokio::spawn(async move {
                client.publish_diagnostics(uri, Vec::new(), None).await;
            });
        }
        queue_diagnostic_refresh(&self.client, &self.state, None);
    }

    async fn did_change_watched_files(&self, params: DidChangeWatchedFilesParams) {
        // A watched-file event reanalyzes only the projects whose analyzed
        // source actually changed (Phase 56 rev 57). The content hash is the
        // persistent source cache: unchanged bytes are a cache hit; a changed
        // imported file reanalyzes its project only, and a manifest can affect
        // every project. An unrelated file is ignored.
        let mut projects: HashSet<ProjectId> = HashSet::new();
        let mut refresh_all = false;
        {
            let state = self.state.lock().unwrap();
            for change in &params.changes {
                if !watched_file_matters(&change.uri) {
                    continue;
                }
                let Some(raw) = change.uri.to_file_path() else {
                    continue;
                };
                let path = normalize_path(&raw);
                if matches!(
                    path.file_name().and_then(|name| name.to_str()),
                    Some("package.tn.json") | Some("build.tn")
                ) {
                    refresh_all = true;
                    continue;
                }
                if !is_tn(&path) {
                    continue;
                }
                let project = project_for_path(&state, &path);
                // The buffer is the truth while it is open; a disk event does
                // not change the analyzed overlay.
                if state
                    .overlays
                    .get(&project)
                    .is_some_and(|overlay| overlay.get(&path).is_some())
                {
                    continue;
                }
                let cached = state
                    .project_sources
                    .get(&project)
                    .and_then(|sources| sources.get(&path))
                    .copied();
                let current = analysis::file_content_hash(&path);
                match cached {
                    Some(cached_hash) if current == Some(cached_hash) => continue,
                    Some(_) => {
                        projects.insert(project);
                    }
                    None => {
                        // A new or previously unread file can be a missing
                        // import target of the folder that owns it. An unowned
                        // path matters only when it is the default input.
                        if !project.is_empty() || state.current_inputs.get(&project) == Some(&path)
                        {
                            projects.insert(project);
                        }
                    }
                }
            }
        }
        if refresh_all {
            self.schedule(Change::Refresh);
        } else {
            for project in projects {
                self.schedule(Change::RefreshProject(project));
            }
        }
    }

    async fn did_change_configuration(&self, params: DidChangeConfigurationParams) {
        let settings = params.settings;
        let section = settings.get("typednative").unwrap_or(&settings);
        let mut options = self.options.lock().unwrap().clone();
        options.rename_outside_root_package = section
            .get("rename")
            .and_then(|rename| rename.get("outsideRootPackage"))
            .and_then(Value::as_bool)
            .unwrap_or(options.rename_outside_root_package);
        options.rename_split_shared_implementers = section
            .get("rename")
            .and_then(|rename| rename.get("splitSharedImplementers"))
            .and_then(Value::as_bool)
            .unwrap_or(options.rename_split_shared_implementers);
        apply_analysis_settings(&mut options, section);
        *self.options.lock().unwrap() = options.clone();
        self.configure_projects(&options);
        self.schedule(Change::Refresh);
    }

    async fn did_change_workspace_folders(&self, params: DidChangeWorkspaceFoldersParams) {
        let mut added_inputs: Vec<(ProjectId, PathBuf)> = Vec::new();
        let mut removed_projects: Vec<ProjectId> = Vec::new();
        let mut cleared_uris: Vec<Url> = Vec::new();
        {
            let mut state = self.state.lock().unwrap();
            let mut open_texts: Vec<_> = state
                .overlays
                .values()
                .flat_map(Overlay::iter)
                .map(|(path, text)| (path.to_path_buf(), text.to_string()))
                .collect();
            let old_inputs = state.current_inputs.clone();
            let old_roots = state.roots.clone();
            let old_provider_trees: HashMap<_, _> = state
                .remote
                .iter()
                .map(|(project, root)| (project.clone(), root.provider_tree.clone()))
                .chain(state.orphan_provider_trees.clone())
                .collect();
            for removed in params.event.removed {
                let path = file_uri_path(&removed.uri).or_else(|| {
                    state
                        .remote
                        .values()
                        .find(|root| root.uri == removed.uri)
                        .map(|root| root.path.clone())
                });
                if let Some(path) = path {
                    state.roots.retain(|root| root != &path);
                    state.folder_inputs.remove(&path);
                    state.current_inputs.remove(&path);
                    state.overlays.remove(&path);
                    state.generations.remove(&path);
                    state.project_sources.remove(&path);
                    if let Some(files) = state.files_by_project.remove(&path) {
                        for file in files.keys() {
                            if let Some(uri) = path_uri(state.documents.map(), file) {
                                cleared_uris.push(uri);
                            }
                        }
                    }
                    state.published_by_project.remove(&path);
                    if let Some(root) = state.remote.remove(&path) {
                        if state.open_files.iter().any(|file| file.starts_with(&path)) {
                            state.retired_remote_roots.insert(root.uri.clone(), root);
                        }
                    }
                    state.remote_sources.remove(&path);
                    removed_projects.push(path);
                }
            }
            for added in params.event.added {
                if let Some(root) =
                    crate::remote::RemoteRoot::new(added.uri.clone(), &virtual_document_base())
                {
                    if !state.roots.contains(&root.path) {
                        state.roots.push(root.path.clone());
                    }
                    state.remote.entry(root.path.clone()).or_insert(root);
                    continue;
                }
                if let Some(path) = added.uri.to_file_path() {
                    let path = normalize_path(&path);
                    if !state.roots.contains(&path) {
                        state.roots.push(path.clone());
                    }
                    if let Some(input) = project_input(&path) {
                        state.folder_inputs.insert(path.clone(), input.clone());
                        state.current_inputs.insert(path.clone(), input.clone());
                        state.overlays.entry(path.clone()).or_default();
                        added_inputs.push((path, input));
                    }
                }
            }
            // A model can open before its folder notification reaches the server.
            let relocated: Vec<_> = state
                .documents
                .by_path
                .iter()
                .filter_map(|(old, uri)| {
                    let target = state
                        .remote
                        .values()
                        .filter_map(|root| {
                            root.source_path(uri)
                                .map(|path| (root.uri.as_str().len(), path))
                        })
                        .max_by_key(|(length, _)| *length)?
                        .1;
                    (target != *old).then(|| (old.clone(), target, uri.clone()))
                })
                .collect();
            for (old, new, uri) in relocated {
                state.documents.remove(&uri, &old);
                state.documents.register(uri.clone(), new.clone());
                if let Some(text) = state.open_buffers.remove(&old) {
                    state.open_buffers.insert(new.clone(), text);
                }
                for path in &mut state.open_files {
                    if *path == old {
                        *path = new.clone();
                    }
                }
                for input in state.current_inputs.values_mut() {
                    if *input == old {
                        *input = new.clone();
                    }
                }
                for (path, _) in &mut open_texts {
                    if *path == old {
                        *path = new.clone();
                    }
                }
                for overlay in state.overlays.values_mut() {
                    if let Some(text) = overlay.remove(&old) {
                        overlay.set(&new, text);
                    }
                }
                state.files.remove(&old);
                for files in state.files_by_project.values_mut() {
                    files.remove(&old);
                }
                for files in state.published_by_project.values_mut() {
                    files.remove(&old);
                }
                cleared_uris.push(uri);
            }
            let roots = state.roots.clone();
            let obsolete: Vec<_> = state
                .documents
                .by_path
                .iter()
                .filter(|(source, _)| {
                    removed_projects.iter().any(|root| source.starts_with(root))
                        && folder_for_roots(&roots, source).is_none()
                        && !state.open_files.contains(source)
                })
                .map(|(path, uri)| (path.clone(), uri.clone()))
                .collect();
            for (path, uri) in obsolete {
                state.documents.remove(&uri, &path);
                cleared_uris.push(uri);
            }
            let open_files = state.open_files.clone();
            state.orphaned_inputs.retain(|path| {
                open_files.contains(path) && folder_for_roots(&roots, path).is_none()
            });
            for path in &open_files {
                if state.documents.contains_path(path)
                    && folder_for_roots(&roots, path).is_none()
                    && removed_projects.iter().any(|root| path.starts_with(root))
                {
                    state.orphaned_inputs.insert(path.clone());
                }
            }
            let orphans = state.orphaned_inputs.clone();
            state
                .orphan_provider_trees
                .retain(|path, _| orphans.contains(path));
            for path in &orphans {
                if let Some((_, tree)) = old_provider_trees
                    .iter()
                    .filter(|(root, _)| path.starts_with(root))
                    .max_by_key(|(root, _)| root.components().count())
                {
                    state
                        .orphan_provider_trees
                        .insert(path.clone(), tree.clone());
                }
            }
            // Move each unsaved buffer to its final longest-prefix owner.
            for overlay in state.overlays.values_mut() {
                for (path, _) in &open_texts {
                    overlay.remove(path);
                }
            }
            for (path, text) in open_texts {
                if state.open_files.contains(&path) {
                    let owner = folder_for_roots(&roots, &path).unwrap_or_else(|| {
                        if orphans.contains(&path) {
                            path.clone()
                        } else {
                            ProjectId::new()
                        }
                    });
                    state.overlays.entry(owner).or_default().set(path, text);
                }
            }
            let open_files = state.open_files.clone();
            state.current_inputs.retain(|project, input| {
                let owner = folder_for_roots(&roots, input).unwrap_or_else(|| {
                    if orphans.contains(input) {
                        input.clone()
                    } else {
                        ProjectId::new()
                    }
                });
                &owner == project
                    && (roots.contains(project)
                        || orphans.contains(input)
                        || (project.is_empty() && open_files.contains(input)))
            });
            for project in &roots {
                if !state.current_inputs.contains_key(project) {
                    let input = open_files
                        .iter()
                        .rev()
                        .find(|path| folder_for_roots(&roots, path).as_ref() == Some(project))
                        .cloned()
                        .or_else(|| {
                            state
                                .folder_inputs
                                .get(project)
                                .filter(|path| {
                                    folder_for_roots(&roots, path).as_ref() == Some(project)
                                })
                                .cloned()
                        });
                    if let Some(input) = input {
                        state.current_inputs.insert(project.clone(), input);
                    }
                }
            }
            for input in &orphans {
                state.current_inputs.insert(input.clone(), input.clone());
            }
            if let std::collections::hash_map::Entry::Vacant(entry) =
                state.current_inputs.entry(ProjectId::new())
            {
                if let Some(input) = open_files
                    .iter()
                    .rev()
                    .find(|path| {
                        folder_for_roots(&roots, path).is_none() && !orphans.contains(*path)
                    })
                    .cloned()
                {
                    entry.insert(input);
                }
            }
            for project in old_inputs
                .keys()
                .filter(|project| !state.current_inputs.contains_key(*project))
                .cloned()
                .collect::<Vec<_>>()
            {
                state.generations.remove(&project);
                state.project_sources.remove(&project);
                if let Some(files) = state.files_by_project.remove(&project) {
                    cleared_uris.extend(
                        files
                            .keys()
                            .filter_map(|path| path_uri(state.documents.map(), path)),
                    );
                }
                state.published_by_project.remove(&project);
                removed_projects.push(project);
            }
            state.input = state.current_inputs.get(&ProjectId::new()).cloned();
            let changed_roots: Vec<_> = old_roots
                .iter()
                .filter(|root| !roots.contains(root))
                .chain(roots.iter().filter(|root| !old_roots.contains(root)))
                .collect();
            added_inputs = state
                .current_inputs
                .iter()
                .filter(|(project, input)| {
                    (roots.contains(project) || orphans.contains(*project))
                        && (old_inputs.get(*project) != Some(*input)
                            || changed_roots.iter().any(|changed| {
                                project.starts_with(changed)
                                    || changed.starts_with(project)
                                    || provider_tree(&state, project).is_some_and(|tree| {
                                        provider_tree(&state, changed).or_else(|| {
                                            old_provider_trees.get(*changed).map(PathBuf::as_path)
                                        }) == Some(tree)
                                    })
                            }))
                })
                .map(|(project, input)| (project.clone(), input.clone()))
                .collect();
            if state.active_root.is_none()
                || !state
                    .roots
                    .iter()
                    .any(|root| state.active_root.as_ref() == Some(root))
            {
                state.active_root = state.roots.first().cloned();
            }
            merge_project_files(&mut state);
            state.scan_generation += 1;
        }
        removed_projects.sort();
        removed_projects.dedup();
        for project in removed_projects {
            self.remove_project(&project);
        }
        if !cleared_uris.is_empty() {
            let client = self.client.clone();
            tokio::spawn(async move {
                for uri in cleared_uris {
                    client.publish_diagnostics(uri, Vec::new(), None).await;
                }
            });
        }
        for (project, input) in added_inputs {
            self.start_project_analysis(project, input);
        }
        queue_diagnostic_refresh(&self.client, &self.state, None);
    }

    async fn diagnostic(
        &self,
        params: DocumentDiagnosticParams,
    ) -> Result<DocumentDiagnosticReportResult> {
        let Some(path) = self.document_path(&params.text_document.uri) else {
            return Ok(DocumentDiagnosticReportResult::Report(
                DocumentDiagnosticReport::Full(RelatedFullDocumentDiagnosticReport::default()),
            ));
        };
        // A request for another provider (or a project with no publication yet)
        // is an empty full report, not an error (LSP 3.17 pull diagnostics).
        if params
            .identifier
            .as_deref()
            .is_some_and(|identifier| identifier != "typednative")
        {
            return Ok(DocumentDiagnosticReportResult::Report(
                DocumentDiagnosticReport::Full(RelatedFullDocumentDiagnosticReport {
                    related_documents: None,
                    full_document_diagnostic_report: FullDocumentDiagnosticReport {
                        result_id: Some("0".to_string()),
                        items: Vec::new(),
                    },
                }),
            ));
        }
        let project = self.project_for(&path);
        let (items, related, result_id, uris) = {
            let state = self.state.lock().unwrap();
            let files = state.files_by_project.get(&project);
            let items = files
                .and_then(|files| files.get(&path))
                .cloned()
                .unwrap_or_default();
            let related: Vec<(PathBuf, Vec<Diagnostic>)> = files
                .map(|files| {
                    files
                        .iter()
                        .filter(|(file, diagnostics)| {
                            file.as_path() != path.as_path() && !diagnostics.is_empty()
                        })
                        .map(|(file, diagnostics)| (file.clone(), diagnostics.clone()))
                        .collect()
                })
                .unwrap_or_default();
            (
                items,
                related,
                state
                    .diagnostic_generations
                    .get(&project)
                    .copied()
                    .unwrap_or(0)
                    .to_string(),
                state.documents.clone_map(),
            )
        };
        if params.previous_result_id.as_deref() == Some(result_id.as_str()) {
            return Ok(DocumentDiagnosticReportResult::Report(
                DocumentDiagnosticReport::Unchanged(RelatedUnchangedDocumentDiagnosticReport {
                    related_documents: None,
                    unchanged_document_diagnostic_report: UnchangedDocumentDiagnosticReport {
                        result_id,
                    },
                }),
            ));
        }
        let mut related_documents = HashMap::new();
        for (file, diagnostics) in related {
            let Some(uri) = path_uri(&uris, &file) else {
                continue;
            };
            related_documents.insert(
                uri,
                tower_lsp_server::lsp_types::DocumentDiagnosticReportKind::Full(
                    FullDocumentDiagnosticReport {
                        result_id: Some(result_id.clone()),
                        items: to_lsp_diagnostics(diagnostics, &uris),
                    },
                ),
            );
        }
        Ok(DocumentDiagnosticReportResult::Report(
            DocumentDiagnosticReport::Full(RelatedFullDocumentDiagnosticReport {
                related_documents: (!related_documents.is_empty()).then_some(related_documents),
                full_document_diagnostic_report: FullDocumentDiagnosticReport {
                    result_id: Some(result_id),
                    items: to_lsp_diagnostics(items, &uris),
                },
            }),
        ))
    }

    async fn workspace_diagnostic(
        &self,
        params: WorkspaceDiagnosticParams,
    ) -> Result<WorkspaceDiagnosticReportResult> {
        let (
            roots,
            inputs,
            fallback,
            fallback_generation,
            scan_generation,
            uris,
            overlay,
            snapshot_roots,
        ) = {
            let state = self.state.lock().unwrap();
            (
                state.roots.clone(),
                state
                    .current_inputs
                    .values()
                    .filter(|input| !state.documents.contains_path(input))
                    .cloned()
                    .collect::<Vec<_>>(),
                state.files.clone(),
                state.diagnostic_generation,
                state.scan_generation,
                state.documents.clone_map(),
                {
                    let mut overlay = merged_overlay(&state.overlays);
                    for project in state.remote.keys() {
                        overlay.merge(&analysis_overlay(&state, project));
                    }
                    overlay
                },
                state
                    .remote
                    .values()
                    .map(|root| root.path.clone())
                    .collect::<Vec<_>>(),
            )
        };
        let (files, result_id) = if roots.is_empty() {
            (fallback, fallback_generation.to_string())
        } else {
            let files = self
                .project_worker(&ProjectId::new())
                .worker
                .workspace_diagnostics(scan_generation, roots, inputs, overlay, snapshot_roots)
                .await;
            (files, scan_generation.to_string())
        };
        // A rename/root transition invalidates the captured catalogue and URI map.
        // Never publish a completed old scan under the new workspace identity.
        if self.state.lock().unwrap().scan_generation != scan_generation {
            return Err(Error::content_modified());
        }
        let mut items = Vec::with_capacity(files.len());
        for (path, diagnostics) in files {
            let Some(uri) = path_uri(&uris, &path) else {
                continue;
            };
            let unchanged = params
                .previous_result_ids
                .iter()
                .any(|previous| previous.uri == uri && previous.value == result_id);
            if unchanged {
                items.push(WorkspaceDocumentDiagnosticReport::Unchanged(
                    WorkspaceUnchangedDocumentDiagnosticReport {
                        uri,
                        version: None,
                        unchanged_document_diagnostic_report: UnchangedDocumentDiagnosticReport {
                            result_id: result_id.clone(),
                        },
                    },
                ));
            } else {
                items.push(WorkspaceDocumentDiagnosticReport::Full(
                    WorkspaceFullDocumentDiagnosticReport {
                        uri,
                        version: None,
                        full_document_diagnostic_report: FullDocumentDiagnosticReport {
                            result_id: Some(result_id.clone()),
                            items: to_lsp_diagnostics(diagnostics, &uris),
                        },
                    },
                ));
            }
        }
        for uri in &self.state.lock().unwrap().closed_virtual_uris {
            items.push(WorkspaceDocumentDiagnosticReport::Full(
                WorkspaceFullDocumentDiagnosticReport {
                    uri: uri.clone(),
                    version: None,
                    full_document_diagnostic_report: FullDocumentDiagnosticReport {
                        result_id: Some(result_id.clone()),
                        items: Vec::new(),
                    },
                },
            ));
        }
        Ok(WorkspaceDiagnosticReportResult::Report(
            WorkspaceDiagnosticReport { items },
        ))
    }

    async fn hover(&self, params: HoverParams) -> Result<Option<LspHover>> {
        let Some(path) =
            self.document_path(&params.text_document_position_params.text_document.uri)
        else {
            return Ok(None);
        };
        let position = from_lsp_position(params.text_document_position_params.position);
        let (worker, generation) = self.worker_and_generation(&path);
        let answer = worker.worker.hover(generation, path, position).await;
        Ok(answer.map(to_lsp_hover))
    }

    async fn goto_definition(
        &self,
        params: GotoDefinitionParams,
    ) -> Result<Option<GotoDefinitionResponse>> {
        let Some(path) =
            self.document_path(&params.text_document_position_params.text_document.uri)
        else {
            return Ok(None);
        };
        let position = from_lsp_position(params.text_document_position_params.position);
        let (worker, generation) = self.worker_and_generation(&path);
        let answer = worker.worker.definition(generation, path, position).await;
        let uris = self.virtual_uris();
        Ok(answer.and_then(|location| {
            to_lsp_location(location, &uris).map(GotoDefinitionResponse::Scalar)
        }))
    }

    async fn goto_declaration(
        &self,
        params: GotoDefinitionParams,
    ) -> Result<Option<GotoDefinitionResponse>> {
        let Some(path) =
            self.document_path(&params.text_document_position_params.text_document.uri)
        else {
            return Ok(None);
        };
        let position = from_lsp_position(params.text_document_position_params.position);
        let (worker, generation) = self.worker_and_generation(&path);
        let answer = worker.worker.declaration(generation, path, position).await;
        let uris = self.virtual_uris();
        Ok(answer.and_then(|location| {
            to_lsp_location(location, &uris).map(GotoDefinitionResponse::Scalar)
        }))
    }

    async fn goto_implementation(
        &self,
        params: GotoDefinitionParams,
    ) -> Result<Option<GotoDefinitionResponse>> {
        let Some(path) =
            self.document_path(&params.text_document_position_params.text_document.uri)
        else {
            return Ok(None);
        };
        let position = from_lsp_position(params.text_document_position_params.position);
        let (worker, generation) = self.worker_and_generation(&path);
        let locations = worker
            .worker
            .implementations(generation, path, position)
            .await;
        let uris = self.virtual_uris();
        Ok(Some(GotoDefinitionResponse::Array(
            locations
                .into_iter()
                .filter_map(|location| to_lsp_location(location, &uris))
                .collect(),
        )))
    }

    async fn prepare_type_hierarchy(
        &self,
        params: TypeHierarchyPrepareParams,
    ) -> Result<Option<Vec<LspTypeHierarchyItem>>> {
        let Some(path) =
            self.document_path(&params.text_document_position_params.text_document.uri)
        else {
            return Ok(None);
        };
        let position = from_lsp_position(params.text_document_position_params.position);
        let project = self.project_for(&path);
        let (worker, generation) = self.worker_and_generation(&path);
        let items = worker
            .worker
            .prepare_type_hierarchy(generation, path, position)
            .await;
        let uris = self.virtual_uris();
        Ok(Some(
            items
                .into_iter()
                .filter_map(|item| to_lsp_type_hierarchy(item, &uris, &project, generation))
                .collect(),
        ))
    }

    async fn supertypes(
        &self,
        params: TypeHierarchySupertypesParams,
    ) -> Result<Option<Vec<LspTypeHierarchyItem>>> {
        let Some((worker, data)) = self.hierarchy_worker(params.item.data) else {
            return Ok(Some(Vec::new()));
        };
        let items = worker
            .worker
            .supertypes(data.generation, data.definition)
            .await;
        let uris = self.virtual_uris();
        Ok(Some(
            items
                .into_iter()
                .filter_map(|item| {
                    to_lsp_type_hierarchy(item, &uris, &data.project, data.generation)
                })
                .collect(),
        ))
    }

    async fn subtypes(
        &self,
        params: TypeHierarchySubtypesParams,
    ) -> Result<Option<Vec<LspTypeHierarchyItem>>> {
        let Some((worker, data)) = self.hierarchy_worker(params.item.data) else {
            return Ok(Some(Vec::new()));
        };
        let items = worker
            .worker
            .subtypes(data.generation, data.definition)
            .await;
        let uris = self.virtual_uris();
        Ok(Some(
            items
                .into_iter()
                .filter_map(|item| {
                    to_lsp_type_hierarchy(item, &uris, &data.project, data.generation)
                })
                .collect(),
        ))
    }

    async fn selection_range(
        &self,
        params: SelectionRangeParams,
    ) -> Result<Option<Vec<LspSelectionRange>>> {
        let Some(path) = self.document_path(&params.text_document.uri) else {
            return Ok(None);
        };
        let positions = params
            .positions
            .into_iter()
            .map(from_lsp_position)
            .collect();
        let (worker, generation) = self.worker_and_generation(&path);
        let ranges = worker
            .worker
            .selection_ranges(generation, path, positions)
            .await;
        Ok(Some(
            ranges.into_iter().map(to_lsp_selection_range).collect(),
        ))
    }

    async fn document_link(
        &self,
        params: DocumentLinkParams,
    ) -> Result<Option<Vec<LspDocumentLink>>> {
        let Some(path) = self.document_path(&params.text_document.uri) else {
            return Ok(None);
        };
        let (worker, generation) = self.worker_and_generation(&path);
        let links = worker.worker.document_links(generation, path).await;
        let uris = self.virtual_uris();
        Ok(Some(
            links
                .into_iter()
                .filter_map(|link| to_lsp_document_link(link, &uris))
                .collect(),
        ))
    }

    async fn goto_type_definition(
        &self,
        params: GotoDefinitionParams,
    ) -> Result<Option<GotoDefinitionResponse>> {
        let Some(path) =
            self.document_path(&params.text_document_position_params.text_document.uri)
        else {
            return Ok(None);
        };
        let position = from_lsp_position(params.text_document_position_params.position);
        let (worker, generation) = self.worker_and_generation(&path);
        let answer = worker
            .worker
            .type_definition(generation, path, position)
            .await;
        let uris = self.virtual_uris();
        Ok(answer.and_then(|location| {
            to_lsp_location(location, &uris).map(GotoDefinitionResponse::Scalar)
        }))
    }

    async fn code_lens(&self, params: CodeLensParams) -> Result<Option<Vec<LspCodeLens>>> {
        let Some(path) = self.document_path(&params.text_document.uri) else {
            return Ok(None);
        };
        let (worker, generation) = self.worker_and_generation(&path);
        let lenses = worker.worker.code_lenses(generation, path.clone()).await;
        let file = path.to_string_lossy().into_owned();
        Ok(Some(
            lenses
                .into_iter()
                .map(|lens| {
                    let (title, command) = match lens.kind {
                        analysis::LensKind::Test => ("Run test", "typednative.runTest"),
                        analysis::LensKind::Main => ("Run", "typednative.runMain"),
                    };
                    LspCodeLens {
                        range: to_lsp_range(lens.range),
                        command: Some(Command {
                            title: format!("$(play) {title}"),
                            command: command.to_string(),
                            arguments: Some(vec![
                                serde_json::Value::String(file.clone()),
                                serde_json::Value::String(lens.function),
                            ]),
                        }),
                        data: None,
                    }
                })
                .collect(),
        ))
    }

    async fn folding_range(&self, params: FoldingRangeParams) -> Result<Option<Vec<FoldingRange>>> {
        let Some(path) = self.document_path(&params.text_document.uri) else {
            return Ok(None);
        };
        let (worker, generation) = self.worker_and_generation(&path);
        let ranges = worker.worker.folding_ranges(generation, path).await;
        Ok(Some(
            ranges
                .into_iter()
                .map(|range| FoldingRange {
                    start_line: range.start_line,
                    start_character: None,
                    end_line: range.end_line,
                    end_character: None,
                    kind: Some(match range.kind {
                        analysis::FoldKind::Region => FoldingRangeKind::Region,
                        analysis::FoldKind::Comment => FoldingRangeKind::Comment,
                        analysis::FoldKind::Imports => FoldingRangeKind::Imports,
                    }),
                    collapsed_text: None,
                })
                .collect(),
        ))
    }

    async fn references(&self, params: ReferenceParams) -> Result<Option<Vec<LspLocation>>> {
        let Some(path) = self.document_path(&params.text_document_position.text_document.uri)
        else {
            return Ok(None);
        };
        let position = from_lsp_position(params.text_document_position.position);
        let (worker, generation) = self.worker_and_generation(&path);
        let locations = worker
            .worker
            .references(
                generation,
                path,
                position,
                params.context.include_declaration,
            )
            .await;
        let uris = self.virtual_uris();
        Ok(Some(
            locations
                .into_iter()
                .filter_map(|location| to_lsp_location(location, &uris))
                .collect(),
        ))
    }

    async fn document_highlight(
        &self,
        params: DocumentHighlightParams,
    ) -> Result<Option<Vec<LspDocumentHighlight>>> {
        let Some(path) =
            self.document_path(&params.text_document_position_params.text_document.uri)
        else {
            return Ok(None);
        };
        let position = from_lsp_position(params.text_document_position_params.position);
        let (worker, generation) = self.worker_and_generation(&path);
        let highlights = worker
            .worker
            .document_highlights(generation, path, position)
            .await;
        Ok(Some(highlights.into_iter().map(to_lsp_highlight).collect()))
    }

    async fn prepare_call_hierarchy(
        &self,
        params: CallHierarchyPrepareParams,
    ) -> Result<Option<Vec<CallHierarchyItem>>> {
        let Some(path) =
            self.document_path(&params.text_document_position_params.text_document.uri)
        else {
            return Ok(None);
        };
        let position = from_lsp_position(params.text_document_position_params.position);
        let project = self.project_for(&path);
        let (worker, generation) = self.worker_and_generation(&path);
        let items = worker
            .worker
            .prepare_call_hierarchy(generation, path, position)
            .await;
        let uris = self.virtual_uris();
        Ok(Some(
            items
                .into_iter()
                .filter_map(|item| to_lsp_call_item(item, &uris, &project, generation))
                .collect(),
        ))
    }

    async fn incoming_calls(
        &self,
        params: CallHierarchyIncomingCallsParams,
    ) -> Result<Option<Vec<CallHierarchyIncomingCall>>> {
        let Some((worker, data)) = self.hierarchy_worker(params.item.data) else {
            return Ok(Some(Vec::new()));
        };
        let calls = worker
            .worker
            .incoming_calls(data.generation, data.definition)
            .await;
        let uris = self.virtual_uris();
        Ok(Some(
            calls
                .into_iter()
                .filter_map(|call| {
                    to_lsp_incoming_call(call, &uris, &data.project, data.generation)
                })
                .collect(),
        ))
    }

    async fn outgoing_calls(
        &self,
        params: CallHierarchyOutgoingCallsParams,
    ) -> Result<Option<Vec<CallHierarchyOutgoingCall>>> {
        let Some((worker, data)) = self.hierarchy_worker(params.item.data) else {
            return Ok(Some(Vec::new()));
        };
        let calls = worker
            .worker
            .outgoing_calls(data.generation, data.definition)
            .await;
        let uris = self.virtual_uris();
        Ok(Some(
            calls
                .into_iter()
                .filter_map(|call| {
                    to_lsp_outgoing_call(call, &uris, &data.project, data.generation)
                })
                .collect(),
        ))
    }

    async fn signature_help(
        &self,
        params: SignatureHelpParams,
    ) -> Result<Option<LspSignatureHelp>> {
        let Some(path) =
            self.document_path(&params.text_document_position_params.text_document.uri)
        else {
            return Ok(None);
        };
        let position = from_lsp_position(params.text_document_position_params.position);
        let (worker, generation) = self.worker_and_generation(&path);
        let answer = worker
            .worker
            .signature_help(generation, path, position)
            .await;
        Ok(answer.map(to_lsp_signature_help))
    }

    async fn formatting(
        &self,
        params: DocumentFormattingParams,
    ) -> Result<Option<Vec<LspTextEdit>>> {
        let Some(path) = self.document_path(&params.text_document.uri) else {
            return Ok(None);
        };
        let options = format_options(&params.options);
        let (worker, generation) = self.worker_and_generation(&path);
        let edits = worker
            .worker
            .formatting(generation, path, None, options)
            .await;
        Ok(Some(edits.into_iter().map(to_lsp_text_edit).collect()))
    }

    async fn range_formatting(
        &self,
        params: DocumentRangeFormattingParams,
    ) -> Result<Option<Vec<LspTextEdit>>> {
        let Some(path) = self.document_path(&params.text_document.uri) else {
            return Ok(None);
        };
        let range = from_lsp_range(params.range);
        let options = format_options(&params.options);
        let (worker, generation) = self.worker_and_generation(&path);
        let edits = worker
            .worker
            .formatting(generation, path, Some(range), options)
            .await;
        Ok(Some(edits.into_iter().map(to_lsp_text_edit).collect()))
    }

    async fn symbol(
        &self,
        params: WorkspaceSymbolParams,
    ) -> Result<Option<OneOf<Vec<SymbolInformation>, Vec<WorkspaceSymbol>>>> {
        let mut symbols = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (project, worker) in self.all_projects() {
            let generation = self.project_generation(&project);
            for symbol in worker
                .worker
                .workspace_symbols(generation, params.query.clone())
                .await
            {
                let key = (
                    symbol.location.path.clone(),
                    symbol.location.range.start.line,
                    symbol.location.range.start.character,
                    symbol.name.clone(),
                );
                if seen.insert(key) {
                    symbols.push(symbol);
                }
            }
        }
        let resolve_supported = self.state.lock().unwrap().symbol_resolve;
        let uris = self.virtual_uris();
        if resolve_supported {
            // LSP 3.17: send the URI only and let `workspaceSymbol/resolve`
            // fill the range (Phase 56 rev 61).
            Ok(Some(OneOf::Right(
                symbols
                    .into_iter()
                    .filter_map(|symbol| to_workspace_symbol(symbol, &uris))
                    .collect(),
            )))
        } else {
            Ok(Some(OneOf::Left(
                symbols
                    .into_iter()
                    .filter_map(|symbol| to_symbol_information(symbol, &uris))
                    .collect(),
            )))
        }
    }

    async fn symbol_resolve(&self, mut params: WorkspaceSymbol) -> Result<WorkspaceSymbol> {
        let Some(data) = params.data.as_ref().and_then(Value::as_object) else {
            return Ok(params);
        };
        let Some(uri) = data.get("uri").and_then(Value::as_str) else {
            return Ok(params);
        };
        let Ok(uri) = Url::from_str(uri) else {
            return Ok(params);
        };
        let Some(range) = data.get("range").cloned() else {
            return Ok(params);
        };
        let Ok(range) = serde_json::from_value::<tower_lsp_server::lsp_types::Range>(range) else {
            return Ok(params);
        };
        params.location = OneOf::Left(LspLocation { uri, range });
        Ok(params)
    }

    async fn document_symbol(
        &self,
        params: DocumentSymbolParams,
    ) -> Result<Option<DocumentSymbolResponse>> {
        let Some(path) = self.document_path(&params.text_document.uri) else {
            return Ok(None);
        };
        let (worker, generation) = self.worker_and_generation(&path);
        let symbols = worker.worker.document_symbols(generation, path).await;
        Ok(Some(DocumentSymbolResponse::Nested(
            symbols.into_iter().map(to_lsp_symbol).collect(),
        )))
    }

    async fn semantic_tokens_full(
        &self,
        params: SemanticTokensParams,
    ) -> Result<Option<SemanticTokensResult>> {
        let Some(path) = self.document_path(&params.text_document.uri) else {
            return Ok(None);
        };
        let uri = params.text_document.uri;
        let (worker, generation) = self.worker_and_generation(&path);
        let tokens = worker.worker.semantic_tokens(generation, path, None).await;
        let data = encode_semantic_tokens(tokens);
        let result_id = semantic_result_id(generation, &uri);
        self.state.lock().unwrap().semantic.insert(
            uri,
            SemanticCache {
                result_id: result_id.clone(),
                data: data.clone(),
            },
        );
        Ok(Some(SemanticTokensResult::Tokens(SemanticTokens {
            result_id: Some(result_id),
            data,
        })))
    }

    async fn semantic_tokens_full_delta(
        &self,
        params: SemanticTokensDeltaParams,
    ) -> Result<Option<SemanticTokensFullDeltaResult>> {
        let Some(path) = self.document_path(&params.text_document.uri) else {
            return Ok(None);
        };
        let uri = params.text_document.uri;
        let (worker, generation) = self.worker_and_generation(&path);
        let tokens = worker.worker.semantic_tokens(generation, path, None).await;
        let data = encode_semantic_tokens(tokens);
        let result_id = semantic_result_id(generation, &uri);
        let previous = self
            .state
            .lock()
            .unwrap()
            .semantic
            .insert(
                uri,
                SemanticCache {
                    result_id: result_id.clone(),
                    data: data.clone(),
                },
            )
            .filter(|previous| previous.result_id == params.previous_result_id);
        let Some(previous) = previous else {
            // The id is unknown (a restart, a different document or a stale
            // client): the protocol lets the server answer with full tokens.
            return Ok(Some(SemanticTokensFullDeltaResult::Tokens(
                SemanticTokens {
                    result_id: Some(result_id),
                    data,
                },
            )));
        };
        let edits = semantic_edits(&previous.data, &data);
        Ok(Some(SemanticTokensFullDeltaResult::TokensDelta(
            tower_lsp_server::lsp_types::SemanticTokensDelta {
                result_id: Some(result_id),
                edits,
            },
        )))
    }

    async fn semantic_tokens_range(
        &self,
        params: SemanticTokensRangeParams,
    ) -> Result<Option<SemanticTokensRangeResult>> {
        let Some(path) = self.document_path(&params.text_document.uri) else {
            return Ok(None);
        };
        let range = from_lsp_range(params.range);
        let (worker, generation) = self.worker_and_generation(&path);
        let tokens = worker
            .worker
            .semantic_tokens(generation, path, Some(range))
            .await;
        Ok(Some(SemanticTokensRangeResult::Tokens(SemanticTokens {
            result_id: None,
            data: encode_semantic_tokens(tokens),
        })))
    }

    async fn inlay_hint(&self, params: InlayHintParams) -> Result<Option<Vec<LspInlayHint>>> {
        let Some(path) = self.document_path(&params.text_document.uri) else {
            return Ok(None);
        };
        let range = from_lsp_range(params.range);
        let (worker, generation) = self.worker_and_generation(&path);
        let hints = worker.worker.inlay_hints(generation, path, range).await;
        Ok(Some(hints.into_iter().map(to_lsp_inlay_hint).collect()))
    }

    async fn completion(&self, params: CompletionParams) -> Result<Option<CompletionResponse>> {
        let Some(path) = self.document_path(&params.text_document_position.text_document.uri)
        else {
            return Ok(None);
        };
        let position = from_lsp_position(params.text_document_position.position);
        let (worker, generation) = self.worker_and_generation(&path);
        let candidates = worker.worker.completion(generation, path, position).await;
        Ok(Some(CompletionResponse::Array(
            candidates
                .into_iter()
                .enumerate()
                .map(|(index, candidate)| to_lsp_completion(candidate, index))
                .collect(),
        )))
    }

    async fn completion_resolve(&self, mut item: CompletionItem) -> Result<CompletionItem> {
        // Candidates are computed eagerly by the analysis worker (including
        // auto-import edits and documentation); resolve is the protocol's
        // second phase and is idempotent for them.
        if item.documentation.is_none() {
            if let Some(data) = item.data.take() {
                if let Some(text) = data.get("documentation").and_then(Value::as_str) {
                    item.documentation = Some(Documentation::String(text.to_string()));
                }
            }
        }
        Ok(item)
    }

    async fn rename(&self, params: RenameParams) -> Result<Option<WorkspaceEdit>> {
        let Some(path) = self.document_path(&params.text_document_position.text_document.uri)
        else {
            return Err(invalid_request("the document is not a file URI"));
        };
        let position = from_lsp_position(params.text_document_position.position);
        let (worker, generation) = self.worker_and_generation(&path);
        match worker
            .worker
            .rename(generation, path, position, params.new_name)
            .await
        {
            Ok(edits) => {
                let uris = self.virtual_uris();
                Ok(Some(workspace_edit(edits, &uris)))
            }
            Err(error) => Err(request_error(error)),
        }
    }

    async fn prepare_rename(
        &self,
        params: TextDocumentPositionParams,
    ) -> Result<Option<PrepareRenameResponse>> {
        let Some(path) = self.document_path(&params.text_document.uri) else {
            return Err(invalid_request("the document is not a file URI"));
        };
        let position = from_lsp_position(params.position);
        let (worker, generation) = self.worker_and_generation(&path);
        match worker
            .worker
            .prepare_rename(generation, path, position)
            .await
        {
            Ok(target) => Ok(Some(PrepareRenameResponse::RangeWithPlaceholder {
                range: to_lsp_range(target.range),
                placeholder: target.placeholder,
            })),
            Err(RenameError::NoDefinition) => Ok(None),
            Err(error) => Err(request_error(error)),
        }
    }

    async fn will_rename_files(&self, params: RenameFilesParams) -> Result<Option<WorkspaceEdit>> {
        let moves = {
            let mut state = self.state.lock().unwrap();
            let moves = validated_file_renames(&state, params);
            if !moves.paths.is_empty() {
                state.pending_file_renames = Some(PendingFileRenames {
                    paths: moves.paths.clone(),
                    inputs: state.current_inputs.clone(),
                });
            }
            moves
        };
        let renames = moves.paths;
        if renames.is_empty() {
            return Ok(None);
        }
        // Imports in a different project may also name a moved dependency.
        let mut files: BTreeMap<PathBuf, Vec<TextEdit>> = BTreeMap::new();
        for (project, worker) in self.all_projects() {
            let generation = self.project_generation(&project);
            let edits = worker
                .worker
                .will_rename_files(generation, renames.clone())
                .await;
            if self.project_generation(&project) != generation {
                continue;
            }
            for (path, edits) in edits {
                files.entry(path).or_default().extend(edits);
            }
        }
        let edits: RenameEdits = files
            .into_iter()
            .map(|(path, mut edits)| {
                edits.sort_by_key(|edit| (edit.range.start, edit.range.end));
                edits.dedup();
                (path, edits)
            })
            .collect();
        if edits.is_empty() {
            Ok(None)
        } else {
            let uris = self.virtual_uris();
            Ok(Some(workspace_edit(edits, &uris)))
        }
    }

    async fn did_rename_files(&self, params: RenameFilesParams) {
        let moves = validated_file_renames(&self.state.lock().unwrap(), params);
        let mut renames = moves.paths;
        if renames.is_empty() {
            return;
        }
        let (cleared, updates, removed) = {
            let mut state = self.state.lock().unwrap();
            let old_projects: Vec<_> = state.current_inputs.keys().cloned().collect();
            let preserved_inputs = state
                .pending_file_renames
                .take()
                .filter(|pending| pending.paths == renames)
                .map(|pending| pending.inputs)
                .unwrap_or_default();
            let cleared: Vec<_> = state
                .files
                .keys()
                .filter(|path| remapped_path(path, &renames) != **path)
                .filter_map(|path| {
                    path_uri(state.documents.map(), path)
                        .map(|uri| (remapped_path(path, &renames), uri.as_str().to_string()))
                })
                .collect();
            let buffers: Vec<_> = state
                .overlays
                .values()
                .flat_map(|overlay| overlay.iter())
                .map(|(path, text)| (path.to_path_buf(), text.to_owned()))
                .collect();
            let inputs = std::mem::take(&mut state.current_inputs);
            let old_roots = state.roots.clone();
            state.roots = state
                .roots
                .iter()
                .map(|root| remapped_path(root, &renames))
                .collect();
            // URI identity, roots and catalogue locators move together. A root URI
            // starts a new snapshot counter namespace; analysis identities never reset.
            let mut remote = HashMap::new();
            for root in state
                .remote
                .values()
                .chain(state.retired_remote_roots.values())
            {
                let uri = remapped_uri(&root.uri, &moves.uris);
                if uri == root.uri && !state.remote.contains_key(&root.path) {
                    continue;
                }
                let mut relocated = crate::remote::RemoteRoot::new(uri, &virtual_document_base())
                    .expect("validated remote relocation");
                relocated.generation = if relocated.uri == root.uri {
                    root.generation
                } else {
                    None
                };
                remote.entry(relocated.path.clone()).or_insert(relocated);
            }
            state.remote = remote;
            let active_remote_uris: HashSet<_> =
                state.remote.values().map(|root| root.uri.clone()).collect();
            state.retired_remote_roots.retain(|uri, _| {
                remapped_uri(uri, &moves.uris) == *uri && !active_remote_uris.contains(uri)
            });
            let remote_paths: Vec<_> = state.remote.keys().cloned().collect();
            state.roots.extend(remote_paths);
            // VS Code may open destination models before didRenameFiles. Reanchor
            // those early standalone locators to the now-registered snapshot owner.
            let reanchored: Vec<_> = state
                .documents
                .by_path
                .iter()
                .filter_map(|(path, uri)| {
                    let uri = remapped_uri(uri, &moves.uris);
                    let target = state
                        .remote
                        .values()
                        .filter_map(|root| root.source_path(&uri))
                        .max_by_key(|path| path.components().count())?;
                    (remapped_path(path, &renames) != target).then(|| (path.clone(), target))
                })
                .collect();
            renames.extend(reanchored);
            let old_documents = std::mem::take(&mut state.documents);
            for (path, uri) in old_documents.by_path {
                state.documents.register(
                    remapped_uri(&uri, &moves.uris),
                    remapped_path(&path, &renames),
                );
            }
            let baselines = std::mem::take(&mut state.remote_sources);
            for (owner, baseline) in &baselines {
                for (path, text) in baseline.iter() {
                    if folder_for_roots(&old_roots, path).as_ref() != Some(owner) {
                        continue;
                    }
                    let path = remapped_path(path, &renames);
                    if let Some(owner) = folder_for_roots(&state.roots, &path) {
                        state
                            .remote_sources
                            .entry(owner)
                            .or_default()
                            .set(path, text);
                    }
                }
                for path in baseline.directories() {
                    if folder_for_roots(&old_roots, &normalize_path(path)).as_ref() != Some(owner) {
                        continue;
                    }
                    let path = remapped_path(&normalize_path(path), &renames);
                    if let Some(owner) = folder_for_roots(&state.roots, &path) {
                        state
                            .remote_sources
                            .entry(owner)
                            .or_default()
                            .add_directory(path);
                    }
                }
            }
            let orphan_paths = std::mem::take(&mut state.orphaned_inputs);
            state.orphaned_inputs = orphan_paths
                .into_iter()
                .map(|path| remapped_path(&path, &renames))
                .filter(|path| folder_for_roots(&state.roots, path).is_none())
                .collect();
            let orphan_trees = std::mem::take(&mut state.orphan_provider_trees);
            state.orphan_provider_trees = orphan_trees
                .into_iter()
                .map(|(path, tree)| (remapped_path(&path, &renames), tree))
                .filter(|(path, _)| state.orphaned_inputs.contains(path))
                .collect();
            state.roots.sort();
            state.roots.dedup();
            state.active_root = state
                .active_root
                .as_ref()
                .map(|root| remapped_path(root, &renames));
            state.folder_inputs = std::mem::take(&mut state.folder_inputs)
                .into_iter()
                .filter_map(|(root, input)| {
                    let root = remapped_path(&root, &renames);
                    let input = remapped_path(&input, &renames);
                    let input = if input.starts_with(&root) {
                        Some(input)
                    } else if state.remote.contains_key(&root) {
                        None
                    } else {
                        project_input(&root)
                    };
                    input.map(|input| (root, input))
                })
                .collect();
            state.open_files = state
                .open_files
                .iter()
                .map(|path| remapped_path(path, &renames))
                .collect();
            state.open_buffers = std::mem::take(&mut state.open_buffers)
                .into_iter()
                .map(|(path, text)| (remapped_path(&path, &renames), text))
                .collect();
            state.overlays.clear();
            for (path, text) in buffers {
                let path = remapped_path(&path, &renames);
                let project = project_for_path(&state, &path);
                project_overlay(&mut state, &project).set(path, text);
            }
            state.current_inputs = state.folder_inputs.clone();
            for (_, input) in inputs {
                let input = remapped_path(&input, &renames);
                let project = project_for_path(&state, &input);
                state.current_inputs.insert(project, input);
            }
            for (project, input) in preserved_inputs {
                let restore_open_default = !state.current_inputs.contains_key(&project)
                    && state.open_files.contains(&input)
                    && project_for_path(&state, &input) == project;
                if restore_open_default
                    || renames.iter().any(|(old, new)| {
                        input.starts_with(old)
                            || (!project.is_empty()
                                && (old.starts_with(&project)
                                    || new.starts_with(&project)
                                    || project.starts_with(old)))
                    })
                {
                    let input = remapped_path(&input, &renames);
                    let owner = project_for_path(&state, &input);
                    state.current_inputs.insert(owner, input);
                }
            }
            state.input = state.current_inputs.get(&ProjectId::new()).cloned();
            let removed: Vec<_> = old_projects
                .into_iter()
                .filter(|project| !state.current_inputs.contains_key(project))
                .collect();
            for project in &removed {
                state.generations.remove(project);
            }
            state.project_sources.clear();
            state.files_by_project.clear();
            state.files.clear();
            state.published_by_project.clear();
            state.diagnostic_generations.clear();
            state.semantic.clear();
            state.scan_generation += 1;
            let inputs: Vec<_> = state
                .current_inputs
                .iter()
                .map(|(project, input)| (project.clone(), input.clone()))
                .collect();
            let updates: Vec<_> = inputs
                .into_iter()
                .map(|(project, input)| {
                    let generation = bump_generation(&mut state, &project);
                    let overlay = analysis_overlay(&state, &project);
                    let virtual_input = state.documents.contains_path(&input);
                    (project, input, generation, overlay, virtual_input)
                })
                .collect();
            (cleared, updates, removed)
        };
        for project in removed {
            self.remove_project(&project);
        }
        let mut clears: HashMap<ProjectId, Vec<String>> = HashMap::new();
        for (path, uri) in cleared {
            clears.entry(self.project_for(&path)).or_default().push(uri);
        }
        for (project, uris) in clears {
            self.project_worker(&project).worker.clear_diagnostics(uris);
        }
        for (project, input, generation, overlay, _virtual_input) in updates {
            let worker = self.project_worker(&project);
            worker.latest.store(generation, Ordering::Relaxed);
            self.configure_input(&worker.worker, &project, input);
            worker.worker.update(generation, overlay);
        }
        queue_diagnostic_refresh(&self.client, &self.state, None);
    }

    async fn code_action(&self, params: CodeActionParams) -> Result<Option<CodeActionResponse>> {
        let Some(path) = self.document_path(&params.text_document.uri) else {
            return Ok(None);
        };
        let range = from_lsp_range(params.range);
        let (worker, generation) = self.worker_and_generation(&path);
        let candidates = worker
            .worker
            .code_actions(generation, path.clone(), range)
            .await;
        let defer = self.state.lock().unwrap().code_action_resolve;
        let uris = self.virtual_uris();
        let actions = candidates
            .into_iter()
            .filter_map(|candidate| to_lsp_code_action(candidate, defer, &uris))
            .filter(|action| {
                params.context.only.as_ref().is_none_or(|only| {
                    let kind = action.kind.as_ref().unwrap().as_str();
                    only.iter().any(|k| {
                        k.as_str().is_empty()
                            || kind == k.as_str()
                            || kind
                                .strip_prefix(k.as_str())
                                .is_some_and(|tail| tail.starts_with('.'))
                    })
                })
            })
            .map(CodeActionOrCommand::CodeAction)
            .collect();
        Ok(Some(actions))
    }

    async fn code_action_resolve(&self, params: CodeAction) -> Result<CodeAction> {
        if params.edit.is_some() {
            return Ok(params);
        }
        let data = params
            .data
            .as_ref()
            .ok_or_else(|| Error::invalid_params("the code action carries no data"))?;
        let data: CodeActionData = serde_json::from_value(data.clone())
            .map_err(|_| Error::invalid_params("the code action data is malformed"))?;
        Ok(CodeAction {
            title: params.title,
            kind: params.kind,
            diagnostics: params.diagnostics,
            edit: Some(data.edit),
            command: params.command,
            is_preferred: Some(data.preferred),
            disabled: params.disabled,
            data: params.data,
        })
    }

    async fn execute_command(&self, params: ExecuteCommandParams) -> Result<Option<Value>> {
        match params.command.as_str() {
            "typednative.reanalyze" => {
                self.schedule(Change::Refresh);
                Ok(Some(Value::Null))
            }
            other => Err(Error::invalid_params(format!(
                "unknown TypedNative command `{other}`"
            ))),
        }
    }
}

fn to_lsp_code_action(
    candidate: CodeActionCandidate,
    defer: bool,
    untitled: &HashMap<PathBuf, Url>,
) -> Option<CodeAction> {
    let mut changes = HashMap::new();
    for (path, edits) in candidate.files {
        let uri = path_uri(untitled, &path)?;
        changes.insert(uri, edits.into_iter().map(to_lsp_text_edit).collect());
    }
    let edit = WorkspaceEdit {
        changes: Some(changes),
        ..Default::default()
    };
    let data = defer
        .then(|| {
            serde_json::to_value(CodeActionData {
                edit: edit.clone(),
                preferred: candidate.preferred,
            })
            .ok()
        })
        .flatten();
    Some(CodeAction {
        title: candidate.title,
        kind: Some(if candidate.diagnostic.is_some() {
            CodeActionKind::QUICKFIX
        } else {
            CodeActionKind::REFACTOR_REWRITE
        }),
        diagnostics: candidate
            .diagnostic
            .map(|d| vec![to_lsp_diagnostic(d, untitled)]),
        edit: (!defer).then_some(edit),
        command: None,
        is_preferred: Some(candidate.preferred),
        disabled: None,
        data,
    })
}

/// The payload preserved between `textDocument/codeAction` and
/// `codeAction/resolve` for a deferred quick fix (Phase 56 rev 41). The edit is
/// the whole `WorkspaceEdit`, so a fix that touches another file keeps its map
/// (rev 47).
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct CodeActionData {
    edit: WorkspaceEdit,
    preferred: bool,
}

fn format_options(
    options: &tower_lsp_server::lsp_types::FormattingOptions,
) -> analysis::FormatOptions {
    analysis::FormatOptions {
        tab_size: options.tab_size.max(1),
        insert_spaces: options.insert_spaces,
        trim_trailing_whitespace: options.trim_trailing_whitespace.unwrap_or(true),
        insert_final_newline: options.insert_final_newline.unwrap_or(true),
        trim_final_newlines: options.trim_final_newlines.unwrap_or(false),
    }
}

fn to_lsp_text_edit(edit: TextEdit) -> LspTextEdit {
    LspTextEdit {
        range: to_lsp_range(edit.range),
        new_text: edit.new_text,
    }
}

async fn event_pump(
    client: Client,
    state: Arc<Mutex<State>>,
    project: ProjectId,
    mut events: UnboundedReceiver<WorkerEvent>,
    origin: u64,
) {
    while let Some(event) = events.recv().await {
        match event {
            WorkerEvent::ClearDiagnostics { uris } => {
                queue_diagnostic_refresh(&client, &state, None);
                for uri in uris {
                    if let Ok(uri) = Url::from_str(&uri) {
                        client.publish_diagnostics(uri, Vec::new(), None).await;
                    }
                }
            }
            WorkerEvent::Stage { generation, stage } => {
                if stage == AnalysisStage::FrontEnd {
                    client
                        .send_notification::<SourceInvalidated>(
                            serde_json::json!({"origin":origin,"generation":generation}),
                        )
                        .await;
                }
                progress_stage(&client, &state, &project, generation, stage).await
            }
            WorkerEvent::Sources { generation, hashes } => {
                let mut state = state.lock().unwrap();
                if state.generations.get(&project).copied() == Some(generation) {
                    state
                        .project_sources
                        .insert(project.clone(), hashes.into_iter().collect());
                }
            }
            WorkerEvent::AnalysisCancelled { generation } => {
                progress_end_with(
                    &client,
                    &state,
                    &project,
                    generation,
                    Some("analysis cancelled"),
                )
                .await
            }
            WorkerEvent::Diagnostics {
                generation,
                files,
                final_stage,
            } => {
                publish(&client, &state, &project, generation, files).await;
                schedule_diagnostic_refresh(&client, &state, &project, generation);
                if final_stage {
                    progress_end(&client, &state, &project, generation).await;
                }
            }
            WorkerEvent::Message { error, message } => {
                let kind = if error {
                    MessageType::ERROR
                } else {
                    MessageType::INFO
                };
                client.show_message(kind, message).await;
            }
        }
    }
    client
        .send_notification::<SourceInvalidated>(
            serde_json::json!({"origin":origin,"generation":null}),
        )
        .await;
}

/// One asynchronous refresh per connection, with only the latest publication
/// queued while the client handles it. Never hold up the diagnostic event pump.
fn schedule_diagnostic_refresh(
    client: &Client,
    state: &Arc<Mutex<State>>,
    project: &ProjectId,
    generation: u64,
) {
    queue_diagnostic_refresh(client, state, Some((project.clone(), generation)));
}

fn queue_diagnostic_refresh(
    client: &Client,
    state: &Arc<Mutex<State>>,
    publication: Option<(ProjectId, u64)>,
) {
    {
        let mut state = state.lock().unwrap();
        if !state.initialized
            || !state.diagnostic_refresh_supported
            || publication.as_ref().is_some_and(|(project, generation)| {
                state.generations.get(project) != Some(generation)
            })
        {
            return;
        }
        state.diagnostic_refresh_serial += 1;
        state.diagnostic_refresh_lifecycle_dirty |= publication.is_none();
        state.diagnostic_refresh_publication = publication;
        if state.diagnostic_refresh_pending {
            return;
        }
        state.diagnostic_refresh_pending = true;
    }
    let client = client.clone();
    let state = state.clone();
    tokio::spawn(async move {
        loop {
            tokio::task::yield_now().await;
            let serial = {
                let mut state = state.lock().unwrap();
                let current = state.diagnostic_refresh_lifecycle_dirty
                    || state.diagnostic_refresh_publication.as_ref().is_none_or(
                        |(project, generation)| state.generations.get(project) == Some(generation),
                    );
                if !state.initialized || !state.diagnostic_refresh_supported || !current {
                    state.diagnostic_refresh_pending = false;
                    return;
                }
                state.diagnostic_refresh_serial
            };
            let _ = client.send_request::<tower_lsp_server::lsp_types::request::WorkspaceDiagnosticRefresh>(()).await;
            let mut state = state.lock().unwrap();
            if state.diagnostic_refresh_serial == serial {
                state.diagnostic_refresh_pending = false;
                state.diagnostic_refresh_lifecycle_dirty = false;
                return;
            }
        }
    });
}

/// The single work-done-progress token the server creates (Phase 56 rev 44).
fn analysis_progress_token() -> ProgressToken {
    ProgressToken::String("typednative/analysis".to_string())
}

/// Reports the start of an analysis stage. The front end begins the progress;
/// the semantic stage reports on the same token. A stale generation is ignored.
async fn progress_stage(
    client: &Client,
    state: &Arc<Mutex<State>>,
    project: &ProjectId,
    generation: u64,
    stage: AnalysisStage,
) {
    let message = match stage {
        AnalysisStage::FrontEnd => "front end",
        AnalysisStage::Semantic => "semantic analysis",
    };
    let value = {
        let mut state = state.lock().unwrap();
        if !state.progress_created || state.generations.get(project).copied() != Some(generation) {
            return;
        }
        if state.progress_generation.as_ref() == Some(&(project.clone(), generation)) {
            WorkDoneProgress::Report(WorkDoneProgressReport {
                cancellable: Some(true),
                message: Some(message.to_string()),
                percentage: None,
            })
        } else {
            // Another folder may own the single token, but only while its
            // generation is still current; a stale owner must not block every
            // later analysis (Phase 56 rev 54).
            if let Some((owner, owner_generation)) = &state.progress_generation {
                if state.generations.get(owner).copied() == Some(*owner_generation) {
                    return;
                }
            }
            state.progress_generation = Some((project.clone(), generation));
            WorkDoneProgress::Begin(WorkDoneProgressBegin {
                title: "TypedNative: analyzing".to_string(),
                cancellable: Some(true),
                message: Some(message.to_string()),
                percentage: None,
            })
        }
    };
    client
        .send_notification::<tower_lsp_server::lsp_types::notification::Progress>(ProgressParams {
            token: analysis_progress_token(),
            value: ProgressParamsValue::WorkDone(value),
        })
        .await;
}

/// Ends the progress token owned by `project`/`generation`; a newer analysis
/// keeps its own token state and is not ended by a stale final diagnostic.
async fn progress_end(
    client: &Client,
    state: &Arc<Mutex<State>>,
    project: &ProjectId,
    generation: u64,
) {
    progress_end_with(client, state, project, generation, None).await;
}

/// Ends the progress token with an optional message (a cancelled generation
/// keeps the previous diagnostics and says so, Phase 56 rev 52).
async fn progress_end_with(
    client: &Client,
    state: &Arc<Mutex<State>>,
    project: &ProjectId,
    generation: u64,
    message: Option<&str>,
) {
    let owned = {
        let mut state = state.lock().unwrap();
        if state.progress_generation.as_ref() != Some(&(project.clone(), generation)) {
            false
        } else {
            state.progress_generation = None;
            true
        }
    };
    if owned {
        client
            .send_notification::<tower_lsp_server::lsp_types::notification::Progress>(
                ProgressParams {
                    token: analysis_progress_token(),
                    value: ProgressParamsValue::WorkDone(WorkDoneProgress::End(
                        WorkDoneProgressEnd {
                            message: message.map(str::to_string),
                        },
                    )),
                },
            )
            .await;
    }
}

async fn publish(
    client: &Client,
    state: &Arc<Mutex<State>>,
    project: &ProjectId,
    generation: u64,
    files: BTreeMap<PathBuf, Vec<Diagnostic>>,
) {
    let (cleared, uris) = {
        let mut state = state.lock().unwrap();
        if state.generations.get(project).copied() != Some(generation) {
            return;
        }
        // Only this project's files are replaced; the other folders keep
        // their diagnostics (Phase 56 rev 54).
        state
            .files_by_project
            .insert(project.clone(), files.clone());
        let current: HashSet<PathBuf> = files.keys().cloned().collect();
        let published = state
            .published_by_project
            .entry(project.clone())
            .or_default();
        let cleared: Vec<PathBuf> = published.difference(&current).cloned().collect();
        *published = current;
        merge_project_files(&mut state);
        state.diagnostic_generation += 1;
        let generation = state.diagnostic_generation;
        state
            .diagnostic_generations
            .insert(project.clone(), generation);
        (cleared, state.documents.clone_map())
    };
    for path in cleared {
        if !is_current(state, project, generation) {
            return;
        }
        if let Some(uri) = path_uri(&uris, &path) {
            client.publish_diagnostics(uri, Vec::new(), None).await;
        }
    }
    for (path, diagnostics) in files {
        if !is_current(state, project, generation) {
            return;
        }
        if let Some(uri) = path_uri(&uris, &path) {
            client
                .publish_diagnostics(uri, to_lsp_diagnostics(diagnostics, &uris), None)
                .await;
        }
    }
}

/// Rebuilds the merged diagnostics from the per-project maps.
fn merge_project_files(state: &mut State) {
    let mut merged: BTreeMap<PathBuf, Vec<Diagnostic>> = BTreeMap::new();
    for files in state.files_by_project.values() {
        for (path, diagnostics) in files {
            let entry = merged.entry(path.clone()).or_default();
            for diagnostic in diagnostics {
                if !entry.contains(diagnostic) {
                    entry.push(diagnostic.clone());
                }
            }
        }
    }
    state.files = merged;
}

/// Merges every project's unsaved buffers for the workspace scan.
fn merged_overlay(overlays: &HashMap<ProjectId, Overlay>) -> Overlay {
    let mut merged = Overlay::new();
    for overlay in overlays.values() {
        merged.merge(overlay);
    }
    merged
}

fn is_current(state: &Arc<Mutex<State>>, project: &ProjectId, generation: u64) -> bool {
    state.lock().unwrap().generations.get(project).copied() == Some(generation)
}

#[allow(deprecated)]
fn choose_project(params: &InitializeParams) -> (Option<PathBuf>, Option<PathBuf>) {
    let root_uri = params.root_uri.clone().or_else(|| {
        params
            .workspace_folders
            .as_ref()
            .and_then(|folders| folders.first().map(|folder| folder.uri.clone()))
    });
    let root = root_uri
        .and_then(|uri| uri.to_file_path().map(|path| path.into_owned()))
        .map(|path| normalize_path(&path));
    let option_input = match params.initialization_options.as_ref() {
        Some(Value::String(text)) => Some(PathBuf::from(text)),
        Some(Value::Object(map)) => map.get("input").and_then(Value::as_str).map(PathBuf::from),
        _ => None,
    };
    if let Some(input) = option_input {
        let input = if input.is_relative() {
            root.as_ref().map(|root| root.join(&input)).unwrap_or(input)
        } else {
            input
        };
        return (root, Some(normalize_path(&input)));
    }
    let Some(root) = root else {
        return (None, None);
    };
    let input = project_input(&root);
    (Some(root), input)
}

/// The workspace folders the client registered, in order; the single root is a
/// one-folder workspace (rev 23).
#[allow(deprecated)]
fn workspace_roots(params: &InitializeParams) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = params
        .workspace_folders
        .as_ref()
        .map(|folders| {
            folders
                .iter()
                .filter_map(|folder| folder.uri.to_file_path().map(|path| path.into_owned()))
                .map(|path| normalize_path(&path))
                .collect()
        })
        .unwrap_or_default();
    if roots.is_empty() {
        if let Some(uri) = &params.root_uri {
            if let Some(path) = uri.to_file_path() {
                roots.push(normalize_path(&path));
            }
        }
    }
    roots
}

#[allow(deprecated)] // rootUri is still accepted for clients without workspaceFolders.
fn remote_workspace_roots(params: &InitializeParams) -> Vec<crate::remote::RemoteRoot> {
    params
        .workspace_folders
        .as_ref()
        .into_iter()
        .flatten()
        .map(|folder| folder.uri.clone())
        .chain(params.root_uri.clone())
        .filter_map(|uri| crate::remote::RemoteRoot::new(uri, &virtual_document_base()))
        .collect()
}

/// The project input of a folder: the standard entry points, else the single
/// `.tn` file at its root or under `src`.
fn project_input(root: &Path) -> Option<PathBuf> {
    if root.is_file() && is_tn(root) {
        return Some(normalize_path(root));
    }
    for candidate in ["src/main.tn", "src/lib.tn", "main.tn", "lib.tn"] {
        let path = root.join(candidate);
        if path.is_file() {
            return Some(normalize_path(&path));
        }
    }
    let mut found = Vec::new();
    for directory in [root.to_path_buf(), root.join("src")] {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() && is_tn(&path) {
                found.push(path);
            }
        }
    }
    if found.len() == 1 {
        Some(normalize_path(&found[0]))
    } else {
        None
    }
}

/// The registered folder that contains `path` (the longest prefix).
fn folder_for_roots(roots: &[PathBuf], path: &Path) -> Option<PathBuf> {
    roots
        .iter()
        .filter(|root| path.starts_with(root))
        .max_by_key(|root| root.components().count())
        .cloned()
}

fn folder_for(state: &State, path: &Path) -> Option<PathBuf> {
    folder_for_roots(&state.roots, path)
}

/// The project that owns `path`: the longest registered folder prefix, the
/// active folder for a dependency/standalone path outside every root (its
/// front end already loaded it), or the default project for an untitled
/// buffer.
fn project_for_path(state: &State, path: &Path) -> ProjectId {
    if let Some(project) = folder_for(state, path) {
        return project;
    }
    if state.orphaned_inputs.contains(path) {
        return path.to_path_buf();
    }
    if state.documents.contains_path(path) {
        return ProjectId::new();
    }
    folder_for(state, path).unwrap_or_else(|| state.active_root.clone().unwrap_or_default())
}

/// Bumps one project's generation and returns it.
fn bump_generation(state: &mut State, project: &ProjectId) -> u64 {
    state.next_generation += 1;
    state
        .generations
        .insert(project.clone(), state.next_generation);
    state.next_generation
}

fn project_overlay<'a>(state: &'a mut State, project: &ProjectId) -> &'a mut Overlay {
    state.overlays.entry(project.clone()).or_default()
}

/// Local overlays represent unsaved text, not a cache of clean didOpen text.
/// Virtual inputs have no disk baseline and must never consult the host here.
fn set_buffer_text(state: &mut State, project: &ProjectId, path: &Path, text: String) {
    if !state.documents.contains_path(path)
        && std::fs::read_to_string(path).ok().as_deref() == Some(text.as_str())
    {
        project_overlay(state, project).remove(path);
    } else {
        project_overlay(state, project).set(path, text);
    }
}

fn provider_tree<'a>(state: &'a State, project: &Path) -> Option<&'a Path> {
    state
        .remote
        .get(project)
        .map(|root| root.provider_tree.as_path())
        .or_else(|| {
            state
                .orphan_provider_trees
                .get(project)
                .map(PathBuf::as_path)
        })
}

fn analysis_overlay(state: &State, project: &ProjectId) -> Overlay {
    let Some(tree) = provider_tree(state, project) else {
        return state.overlays.get(project).cloned().unwrap_or_default();
    };
    let mut overlay = Overlay::default();
    // Open text wins, but only explicitly related provider projects can contribute.
    for (owner, live) in &state.overlays {
        if provider_tree(state, owner) == Some(tree) {
            overlay.merge(live);
        }
    }
    if state.orphaned_inputs.contains(project) {
        return overlay;
    }
    for root in state
        .remote
        .values()
        .filter(|root| root.provider_tree == tree)
    {
        if let Some(baseline) = state.remote_sources.get(&root.path) {
            // A child owns its whole catalogue, including absent/deleted entries.
            for (path, text) in baseline.iter() {
                if folder_for_roots(&state.roots, path).as_ref() == Some(&root.path)
                    && !overlay.contains(path)
                {
                    overlay.set(path, text);
                }
            }
            for path in baseline.directories() {
                if folder_for_roots(&state.roots, &normalize_path(path)).as_ref()
                    == Some(&root.path)
                {
                    overlay.add_directory(path);
                }
            }
        }
    }
    overlay
}

/// Makes `path` the input of its project's worker, when it is a TypedNative
/// buffer and is not already the current input. The action is sent after the
/// state lock is released.
fn focus_input(
    state: &mut State,
    project: &ProjectId,
    path: &Path,
) -> Option<(ProjectId, PathBuf, bool)> {
    if !is_tn(path) || state.current_inputs.get(project) == Some(&path.to_path_buf()) {
        return None;
    }
    state
        .current_inputs
        .insert(project.clone(), path.to_path_buf());
    state.project_sources.remove(project);
    if project.is_empty() {
        state.input = Some(path.to_path_buf());
    }
    Some((
        project.clone(),
        path.to_path_buf(),
        state.documents.contains_path(path),
    ))
}

fn rename_file_filters() -> Vec<FileOperationFilter> {
    [
        ("**/*.tn", FileOperationPatternKind::File),
        ("**", FileOperationPatternKind::Folder),
    ]
    .into_iter()
    .map(|(glob, kind)| FileOperationFilter {
        scheme: None,
        pattern: FileOperationPattern {
            glob: glob.to_string(),
            matches: Some(kind),
            options: None,
        },
    })
    .collect()
}

struct PendingFileRenames {
    paths: Vec<(PathBuf, PathBuf)>,
    inputs: HashMap<ProjectId, PathBuf>,
}

#[derive(Default)]
struct FileRenames {
    paths: Vec<(PathBuf, PathBuf)>,
    uris: Vec<(Url, Url)>,
}

fn validated_file_renames(state: &State, params: RenameFilesParams) -> FileRenames {
    let mut moves = FileRenames::default();
    for file in params.files {
        let (Ok(old), Ok(new)) = (Url::from_str(&file.old_uri), Url::from_str(&file.new_uri))
        else {
            continue;
        };
        let pair = if let (Some(old), Some(new)) = (file_uri_path(&old), file_uri_path(&new)) {
            Some((old, new))
        } else {
            let source = state
                .remote
                .values()
                .chain(state.retired_remote_roots.values())
                .filter(|root| {
                    root.directory_path(&old).is_some()
                        && (state.remote.contains_key(&root.path)
                            || state
                                .open_files
                                .iter()
                                .any(|path| path.starts_with(&root.path)))
                })
                .max_by_key(|root| root.path.components().count());
            let Some(source) = source else { continue };
            let (Some(old_locator), Some(new_locator)) = (
                crate::remote::RemoteRoot::new(old.clone(), &virtual_document_base()),
                crate::remote::RemoteRoot::new(new.clone(), &virtual_document_base()),
            ) else {
                continue;
            };
            if source.provider_tree != new_locator.provider_tree {
                continue;
            }
            let destination_registered = state
                .remote
                .values()
                .any(|root| root.directory_path(&new).is_some());
            if !destination_registered && source.uri != old {
                continue;
            }
            Some((old_locator.path, new_locator.path))
        };
        if let Some((old_path, new_path)) = pair {
            if old_path == new_path
                || [&old_path, &new_path].iter().any(|path| {
                    path.components()
                        .any(|component| component.as_os_str() == ".tn-generated")
                })
            {
                continue;
            }
            moves.paths.push((old_path, new_path));
            moves.uris.push((old, new));
        }
    }
    moves
}

fn remapped_uri(uri: &Url, renames: &[(Url, Url)]) -> Url {
    renames
        .iter()
        .filter_map(|(old, new)| {
            let old = old.as_str().trim_end_matches('/');
            let current = uri.as_str();
            let suffix = current.strip_prefix(old)?;
            (suffix.is_empty() || suffix.starts_with('/')).then(|| {
                (
                    old.len(),
                    format!("{}{suffix}", new.as_str().trim_end_matches('/')),
                )
            })
        })
        .max_by_key(|(length, _)| *length)
        .and_then(|(_, uri)| Url::from_str(&uri).ok())
        .unwrap_or_else(|| uri.clone())
}

fn remapped_path(path: &Path, renames: &[(PathBuf, PathBuf)]) -> PathBuf {
    renames
        .iter()
        .filter(|(old, _)| path.starts_with(old))
        .max_by_key(|(old, _)| old.components().count())
        .map(|(old, new)| {
            let suffix = path.strip_prefix(old).expect("matching path prefix");
            if suffix.as_os_str().is_empty() {
                new.clone()
            } else {
                new.join(suffix)
            }
        })
        .unwrap_or_else(|| path.to_path_buf())
}

fn is_tn(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension == "tn")
}

fn file_uri_path(uri: &Url) -> Option<PathBuf> {
    if !has_scheme(uri, "file") {
        return None;
    }
    uri.to_file_path().map(|path| normalize_path(&path))
}

/// A virtual path for a non-local document (`untitled:`, a remote/virtual FS).
/// It is absolute, never written, and has a `.tn` extension so the ordinary
/// source filters accept it; the URI hash keeps two documents with one display
/// name apart.
fn virtual_document_path(uri: &Url) -> PathBuf {
    let display = uri
        .path()
        .as_str()
        .rsplit('/')
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or("document");
    let display = display.strip_suffix(".tn").unwrap_or(display);
    let mut stem: String = display
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '_' {
                character
            } else {
                '_'
            }
        })
        .collect();
    if stem.is_empty() {
        stem.push_str("document");
    }
    if stem.as_bytes()[0].is_ascii_digit() {
        stem.insert(0, '_');
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    uri.as_str().hash(&mut hasher);
    virtual_document_base().join(format!("{stem}_{:016x}.tn", hasher.finish()))
}

fn virtual_document_base() -> PathBuf {
    std::env::temp_dir().join("typednative-virtual")
}

/// The URI a result about `path` carries: the non-local document's original
/// client URI, else the file URI of a real path. A path under the reserved
/// virtual base that is not in the map belongs to a document that closed while
/// the request was in flight, so it has no URI to show.
fn path_uri(virtual_uris: &HashMap<PathBuf, Url>, path: &Path) -> Option<Url> {
    let normalized = normalize_path(path);
    let path = normalized.as_path();
    if let Some(uri) = virtual_uris.get(path) {
        return Some(uri.clone());
    }
    if path.starts_with(normalize_path(&virtual_document_base())) {
        return None;
    }
    Url::from_file_path(uri_safe_path(path))
}

/// A path with the Windows verbatim prefix removed before it becomes a URI.
/// `normalize_path` canonicalizes to `\\?\C:\...`; `UriExt::from_file_path`
/// would percent-encode that prefix instead of producing `file:///C:/...`.
fn uri_safe_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    path.to_path_buf()
}

/// True when a watched-file event can change the analyzed compilation: a `.tn`
/// source, `package.tn.json` or `build.tn`. A generated source and a non-source
/// file do not (Phase 56 rev 40).
fn watched_file_matters(uri: &Url) -> bool {
    let Some(path) = uri.to_file_path() else {
        return false;
    };
    if path
        .components()
        .any(|part| part.as_os_str() == ".tn-generated")
    {
        return false;
    }
    if path.extension().and_then(|extension| extension.to_str()) == Some("tn") {
        return true;
    }
    matches!(
        path.file_name().and_then(|name| name.to_str()),
        Some("package.tn.json") | Some("build.tn")
    )
}

fn invalid_request(message: impl Into<String>) -> Error {
    Error {
        code: ErrorCode::InvalidRequest,
        message: message.into().into(),
        data: None,
    }
}

fn request_error(error: RenameError) -> Error {
    invalid_request(error.to_string())
}

fn from_lsp_position(position: tower_lsp_server::lsp_types::Position) -> Position {
    Position {
        line: position.line,
        character: position.character,
    }
}

fn from_lsp_range(range: tower_lsp_server::lsp_types::Range) -> Range {
    Range {
        start: from_lsp_position(range.start),
        end: from_lsp_position(range.end),
    }
}

fn to_lsp_position(position: Position) -> tower_lsp_server::lsp_types::Position {
    tower_lsp_server::lsp_types::Position::new(position.line, position.character)
}

fn to_lsp_range(range: Range) -> tower_lsp_server::lsp_types::Range {
    tower_lsp_server::lsp_types::Range::new(
        to_lsp_position(range.start),
        to_lsp_position(range.end),
    )
}

/// Applies the `textDocument/didChange` changes to a buffer in order. A change
/// without a range replaces the whole text; a ranged change edits the current
/// buffer, so a client's incremental sync is reproduced exactly.
fn apply_content_changes(text: &mut String, changes: &[(Option<Range>, String)]) {
    for (range, new_text) in changes {
        let Some(range) = range else {
            *text = new_text.clone();
            continue;
        };
        let lo = text_offset(text, range.start);
        let hi = text_offset(text, range.end);
        if lo <= hi && hi <= text.len() {
            text.replace_range(lo..hi, new_text);
        }
    }
}

/// The byte offset of a UTF-16 position in `text`, clamped to the line/file end.
fn text_offset(text: &str, position: Position) -> usize {
    let mut sources = analysis::SourceMap::new();
    let src = sources.add("<didChange>", text);
    crate::position::byte_of(sources.file(src), position) as usize
}

fn to_lsp_location(location: Location, untitled: &HashMap<PathBuf, Url>) -> Option<LspLocation> {
    let uri = match location.uri {
        Some(uri) => Url::from_str(&uri).ok()?,
        None => path_uri(untitled, &location.path)?,
    };
    Some(LspLocation::new(uri, to_lsp_range(location.range)))
}

fn to_lsp_type_hierarchy(
    item: ProtocolTypeHierarchyItem,
    untitled: &HashMap<PathBuf, Url>,
    project: &Path,
    generation: u64,
) -> Option<LspTypeHierarchyItem> {
    let uri = match item.location.uri {
        Some(uri) => Url::from_str(&uri).ok()?,
        None => path_uri(untitled, &item.location.path)?,
    };
    Some(LspTypeHierarchyItem {
        name: item.name,
        kind: lsp_symbol_kind(item.kind),
        tags: None,
        detail: item.detail,
        uri,
        range: to_lsp_range(item.location.range),
        selection_range: to_lsp_range(item.selection),
        data: Some(hierarchy_data(project, generation, item.data)),
    })
}

fn to_lsp_selection_range(range: ProtocolSelectionRange) -> LspSelectionRange {
    LspSelectionRange {
        range: to_lsp_range(range.range),
        parent: range
            .parent
            .map(|parent| Box::new(to_lsp_selection_range(*parent))),
    }
}

fn to_lsp_document_link(
    link: ProtocolDocumentLink,
    untitled: &HashMap<PathBuf, Url>,
) -> Option<LspDocumentLink> {
    let target = match link.target {
        Some(LinkTarget::File(path)) => Some(path_uri(untitled, &path)?),
        Some(LinkTarget::Virtual(uri)) => Some(Url::from_str(&uri).ok()?),
        None => None,
    };
    Some(LspDocumentLink {
        range: to_lsp_range(link.range),
        target,
        tooltip: link.tooltip,
        data: None,
    })
}

fn to_lsp_highlight(highlight: ProtocolHighlight) -> LspDocumentHighlight {
    LspDocumentHighlight {
        range: to_lsp_range(highlight.range),
        kind: Some(match highlight.kind {
            HighlightKind::Text => DocumentHighlightKind::TEXT,
            HighlightKind::Read => DocumentHighlightKind::READ,
            HighlightKind::Write => DocumentHighlightKind::WRITE,
        }),
    }
}

fn to_lsp_signature_help(help: ProtocolSignatureHelp) -> LspSignatureHelp {
    let active_parameter = help.active_parameter;
    let mut signatures = Vec::with_capacity(help.candidates.len());
    for candidate in help.candidates {
        let count = candidate.parameters.len();
        let signature_active = if count == 0 {
            None
        } else {
            active_parameter.map(|active| active.min(count as u32 - 1))
        };
        signatures.push(SignatureInformation {
            label: candidate.label,
            documentation: candidate.documentation.map(Documentation::String),
            parameters: Some(
                candidate
                    .parameters
                    .into_iter()
                    .map(|label| ParameterInformation {
                        label: ParameterLabel::Simple(label),
                        documentation: None,
                    })
                    .collect(),
            ),
            active_parameter: signature_active,
        });
    }
    LspSignatureHelp {
        signatures,
        active_signature: Some(help.active_signature),
        active_parameter,
    }
}

fn to_lsp_hover(hover: Hover) -> LspHover {
    LspHover {
        contents: HoverContents::Markup(MarkupContent {
            kind: MarkupKind::Markdown,
            value: hover.contents,
        }),
        range: hover.range.map(to_lsp_range),
    }
}

fn to_lsp_inlay_hint(hint: InlayHint) -> LspInlayHint {
    LspInlayHint {
        position: to_lsp_position(hint.position),
        label: InlayHintLabel::String(hint.label),
        kind: Some(match hint.kind {
            analysis::InlayKind::Type => InlayHintKind::TYPE,
            analysis::InlayKind::Parameter => InlayHintKind::PARAMETER,
        }),
        text_edits: None,
        tooltip: None,
        padding_left: None,
        padding_right: None,
        data: None,
    }
}

fn to_lsp_completion(candidate: CompletionCandidate, index: usize) -> CompletionItem {
    let label = candidate.label.clone();
    let insert = candidate
        .insert_text
        .clone()
        .unwrap_or_else(|| label.clone());
    CompletionItem {
        label: label.clone(),
        kind: Some(completion_kind(candidate.kind)),
        detail: candidate.detail,
        documentation: candidate.documentation.map(Documentation::String),
        sort_text: Some(format!("{index:04}")),
        filter_text: Some(label.clone()),
        text_edit: Some(CompletionTextEdit::Edit(LspTextEdit {
            range: to_lsp_range(candidate.range),
            new_text: insert,
        })),
        insert_text_format: (candidate.kind == analysis::CompletionKind::Snippet)
            .then_some(InsertTextFormat::SNIPPET),
        additional_text_edits: if candidate.additional_edits.is_empty() {
            None
        } else {
            Some(
                candidate
                    .additional_edits
                    .into_iter()
                    .map(to_lsp_text_edit)
                    .collect(),
            )
        },
        ..Default::default()
    }
}

fn completion_kind(kind: analysis::CompletionKind) -> CompletionItemKind {
    match kind {
        analysis::CompletionKind::Variable | analysis::CompletionKind::Parameter => {
            CompletionItemKind::VARIABLE
        }
        analysis::CompletionKind::Field => CompletionItemKind::FIELD,
        analysis::CompletionKind::Property => CompletionItemKind::PROPERTY,
        analysis::CompletionKind::EnumMember => CompletionItemKind::ENUM_MEMBER,
        analysis::CompletionKind::Attribute => CompletionItemKind::KEYWORD,
        analysis::CompletionKind::Function => CompletionItemKind::FUNCTION,
        analysis::CompletionKind::Method => CompletionItemKind::METHOD,
        analysis::CompletionKind::Struct | analysis::CompletionKind::Type => {
            CompletionItemKind::STRUCT
        }
        analysis::CompletionKind::Class => CompletionItemKind::CLASS,
        analysis::CompletionKind::Interface => CompletionItemKind::INTERFACE,
        analysis::CompletionKind::Enum => CompletionItemKind::ENUM,
        analysis::CompletionKind::Constant => CompletionItemKind::CONSTANT,
        analysis::CompletionKind::TypeAlias | analysis::CompletionKind::TypeParameter => {
            CompletionItemKind::TYPE_PARAMETER
        }
        analysis::CompletionKind::Module => CompletionItemKind::MODULE,
        analysis::CompletionKind::Keyword => CompletionItemKind::KEYWORD,
        analysis::CompletionKind::Snippet => CompletionItemKind::SNIPPET,
    }
}

#[allow(deprecated)]
fn to_lsp_symbol(symbol: DocumentSymbol) -> LspDocumentSymbol {
    LspDocumentSymbol {
        name: symbol.name,
        detail: symbol.detail,
        kind: lsp_symbol_kind(symbol.kind),
        tags: None,
        deprecated: None,
        range: to_lsp_range(symbol.range),
        selection_range: to_lsp_range(symbol.selection),
        children: if symbol.children.is_empty() {
            None
        } else {
            Some(symbol.children.into_iter().map(to_lsp_symbol).collect())
        },
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct HierarchyData {
    project: ProjectId,
    generation: u64,
    definition: String,
}

fn hierarchy_data(project: &Path, generation: u64, definition: String) -> Value {
    serde_json::json!({"project": project, "generation": generation, "definition": definition})
}

fn to_lsp_call_item(
    item: ProtocolCallHierarchyItem,
    untitled: &HashMap<PathBuf, Url>,
    project: &Path,
    generation: u64,
) -> Option<CallHierarchyItem> {
    let uri = match &item.uri {
        Some(uri) => Url::from_str(uri).ok()?,
        None => path_uri(untitled, &item.path)?,
    };
    Some(CallHierarchyItem {
        name: item.name,
        kind: lsp_symbol_kind(item.kind),
        tags: None,
        detail: item.detail,
        uri,
        range: to_lsp_range(item.range),
        selection_range: to_lsp_range(item.selection),
        data: Some(hierarchy_data(project, generation, item.data)),
    })
}

fn to_lsp_incoming_call(
    call: ProtocolIncomingCall,
    untitled: &HashMap<PathBuf, Url>,
    project: &Path,
    generation: u64,
) -> Option<CallHierarchyIncomingCall> {
    Some(CallHierarchyIncomingCall {
        from: to_lsp_call_item(call.from, untitled, project, generation)?,
        from_ranges: call.from_ranges.into_iter().map(to_lsp_range).collect(),
    })
}

fn to_lsp_outgoing_call(
    call: ProtocolOutgoingCall,
    untitled: &HashMap<PathBuf, Url>,
    project: &Path,
    generation: u64,
) -> Option<CallHierarchyOutgoingCall> {
    Some(CallHierarchyOutgoingCall {
        to: to_lsp_call_item(call.to, untitled, project, generation)?,
        from_ranges: call.from_ranges.into_iter().map(to_lsp_range).collect(),
    })
}

fn to_workspace_symbol(
    symbol: ProtocolWorkspaceSymbol,
    untitled: &HashMap<PathBuf, Url>,
) -> Option<WorkspaceSymbol> {
    let uri = path_uri(untitled, &symbol.location.path)?;
    let range = to_lsp_range(symbol.location.range);
    Some(WorkspaceSymbol {
        name: symbol.name,
        kind: lsp_symbol_kind(symbol.kind),
        tags: None,
        container_name: symbol.container,
        location: OneOf::Right(WorkspaceLocation { uri: uri.clone() }),
        data: Some(serde_json::json!({
            "uri": uri.to_string(),
            "range": range,
        })),
    })
}

#[allow(deprecated)]
fn to_symbol_information(
    symbol: ProtocolWorkspaceSymbol,
    untitled: &HashMap<PathBuf, Url>,
) -> Option<SymbolInformation> {
    let uri = path_uri(untitled, &symbol.location.path)?;
    Some(SymbolInformation {
        name: symbol.name,
        kind: lsp_symbol_kind(symbol.kind),
        tags: None,
        deprecated: None,
        location: LspLocation::new(uri, to_lsp_range(symbol.location.range)),
        container_name: symbol.container,
    })
}

fn lsp_symbol_kind(kind: analysis::SymbolKind) -> LspSymbolKind {
    match kind {
        analysis::SymbolKind::Struct => LspSymbolKind::STRUCT,
        analysis::SymbolKind::Class => LspSymbolKind::CLASS,
        analysis::SymbolKind::Interface => LspSymbolKind::INTERFACE,
        analysis::SymbolKind::Enum => LspSymbolKind::ENUM,
        analysis::SymbolKind::EnumMember => LspSymbolKind::ENUM_MEMBER,
        analysis::SymbolKind::Function => LspSymbolKind::FUNCTION,
        analysis::SymbolKind::Method => LspSymbolKind::METHOD,
        analysis::SymbolKind::Field => LspSymbolKind::FIELD,
        analysis::SymbolKind::Constant => LspSymbolKind::CONSTANT,
        analysis::SymbolKind::Variable => LspSymbolKind::VARIABLE,
        analysis::SymbolKind::TypeAlias | analysis::SymbolKind::Distinct => {
            LspSymbolKind::TYPE_PARAMETER
        }
        analysis::SymbolKind::Extension => LspSymbolKind::NAMESPACE,
        analysis::SymbolKind::Implements => LspSymbolKind::INTERFACE,
        analysis::SymbolKind::Overload => LspSymbolKind::FUNCTION,
    }
}

/// The legend order; `SemanticKind` is declared in the same order, so its
/// discriminant is the legend index.
const SEMANTIC_TOKEN_TYPES: [&str; 19] = [
    "namespace",
    "type",
    "class",
    "enum",
    "interface",
    "struct",
    "typeParameter",
    "parameter",
    "variable",
    "property",
    "function",
    "method",
    "enumMember",
    "keyword",
    "comment",
    "string",
    "number",
    "operator",
    "decorator",
];

/// Applies the client's analysis settings on top of `options`. The settings may
/// sit directly in the object or in its `analysis` member; a missing or
/// wrongly-typed value keeps the current one.
fn apply_analysis_settings(options: &mut AnalysisOptions, settings: &Value) {
    let section = settings.get("analysis").unwrap_or(settings);
    let boolean = |name: &str| section.get(name).and_then(Value::as_bool);
    if let Some(value) = boolean("partialMoves") {
        options.partial_moves = value;
    }
    if let Some(value) = boolean("noGc") {
        options.no_gc = value;
    }
    if let Some(value) = boolean("strictMemory") {
        options.strict_memory = value;
    }
    if let Some(value) = boolean("denyUnknownAttrs") {
        options.deny_unknown_attrs = value;
    }
    if let Some(value) = boolean("denyTrusted") {
        options.deny_trusted = value;
    }
    if section.get("trustedBudget").is_some_and(Value::is_null) {
        options.trusted_budget = None;
    } else if let Some(value) = section.get("trustedBudget").and_then(Value::as_u64) {
        options.trusted_budget = u32::try_from(value).ok();
    }
    if let Some(value) = section.get("targetTriple").and_then(Value::as_str) {
        options.target_triple = (!value.is_empty()).then(|| value.to_string());
    }
    if let Some(value) = section.get("targetCpu").and_then(Value::as_str) {
        options.target_cpu = (!value.is_empty()).then(|| value.to_string());
    }
    if let Some(values) = section.get("targetFeatures").and_then(Value::as_array) {
        options.target_features = values
            .iter()
            .filter_map(Value::as_str)
            .map(|feature| {
                let (name, enabled) = match feature.strip_prefix('-') {
                    Some(name) => (name, false),
                    None => (feature.strip_prefix('+').unwrap_or(feature), true),
                };
                (name.to_string(), enabled)
            })
            .collect();
    }
}

fn semantic_legend() -> SemanticTokensLegend {
    SemanticTokensLegend {
        token_types: SEMANTIC_TOKEN_TYPES
            .iter()
            .map(|name| SemanticTokenType::new(name))
            .collect(),
        token_modifiers: analysis::SemanticModifier::NAMES
            .iter()
            .map(|name| SemanticTokenModifier::new(name))
            .collect(),
    }
}

/// The result id of a full-token answer. The generation changes on every edit,
/// so an id names one token set; the path keeps two documents apart.
fn has_scheme(uri: &Url, scheme: &str) -> bool {
    uri.scheme().map(|value| value.as_str()) == Some(scheme)
}

/// A client document with no local path (`untitled:` or a remote/virtual FS).
fn is_virtual_uri(uri: &Url) -> bool {
    if is_readonly_uri(uri) {
        return false;
    }
    matches!(uri.scheme().map(|scheme| scheme.as_str()), Some(scheme) if scheme != "file")
}

fn semantic_result_id(generation: u64, uri: &Url) -> String {
    format!("{generation}:{}", uri.as_str())
}

/// The delta between two encoded token lists: the common prefix and suffix are
/// kept and one edit replaces what lies between. An equal list needs no edit.
fn semantic_edits(
    previous: &[tower_lsp_server::lsp_types::SemanticToken],
    current: &[tower_lsp_server::lsp_types::SemanticToken],
) -> Vec<SemanticTokensEdit> {
    let prefix = previous
        .iter()
        .zip(current)
        .take_while(|(old, new)| old == new)
        .count();
    let mut suffix = 0;
    while suffix < previous.len().saturating_sub(prefix)
        && suffix < current.len().saturating_sub(prefix)
        && previous[previous.len() - 1 - suffix] == current[current.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let data = current[prefix..current.len() - suffix].to_vec();
    if data.is_empty() && previous.len() == current.len() {
        return Vec::new();
    }
    vec![SemanticTokensEdit {
        start: (prefix * 5) as u32,
        delete_count: (previous.len().saturating_sub(prefix + suffix) * 5) as u32,
        data: (!data.is_empty()).then_some(data),
    }]
}

fn semantic_index(kind: analysis::SemanticKind) -> u32 {
    kind as u32
}

fn encode_semantic_tokens(
    tokens: Vec<SemanticToken>,
) -> Vec<tower_lsp_server::lsp_types::SemanticToken> {
    let mut data = Vec::with_capacity(tokens.len());
    let mut previous_line = 0u32;
    let mut previous_start = 0u32;
    for token in tokens {
        let line = token.range.start.line;
        let start = token.range.start.character;
        let length = token.range.end.character.saturating_sub(start);
        if length == 0 || line < previous_line || (line == previous_line && start < previous_start)
        {
            continue;
        }
        let delta_line = line - previous_line;
        let delta_start = if delta_line == 0 {
            start - previous_start
        } else {
            start
        };
        data.push(tower_lsp_server::lsp_types::SemanticToken {
            delta_line,
            delta_start,
            length,
            token_type: semantic_index(token.kind),
            token_modifiers_bitset: token.modifiers,
        });
        previous_line = line;
        previous_start = start;
    }
    data
}

fn to_lsp_diagnostics(
    diagnostics: Vec<Diagnostic>,
    untitled: &HashMap<PathBuf, Url>,
) -> Vec<LspDiagnostic> {
    diagnostics
        .into_iter()
        .map(|diagnostic| to_lsp_diagnostic(diagnostic, untitled))
        .collect()
}

fn to_lsp_diagnostic(diagnostic: Diagnostic, untitled: &HashMap<PathBuf, Url>) -> LspDiagnostic {
    LspDiagnostic {
        range: to_lsp_range(diagnostic.range),
        severity: Some(match diagnostic.severity {
            Severity::Error => DiagnosticSeverity::ERROR,
            Severity::Warning => DiagnosticSeverity::WARNING,
            Severity::Information => DiagnosticSeverity::INFORMATION,
            Severity::Hint => DiagnosticSeverity::HINT,
        }),
        code: Some(NumberOrString::String(diagnostic.code)),
        code_description: diagnostic
            .code_description
            .and_then(|href| Url::from_str(&href).ok())
            .map(|href| CodeDescription { href }),
        source: Some(diagnostic.source),
        message: diagnostic.message,
        related_information: if diagnostic.related.is_empty() {
            None
        } else {
            Some(
                diagnostic
                    .related
                    .into_iter()
                    .filter_map(|related| {
                        to_lsp_location(related.location, untitled).map(|location| {
                            tower_lsp_server::lsp_types::DiagnosticRelatedInformation {
                                location,
                                message: related.message,
                            }
                        })
                    })
                    .collect(),
            )
        },
        tags: {
            let mut tags = Vec::new();
            if diagnostic.unnecessary {
                tags.push(DiagnosticTag::UNNECESSARY);
            }
            if diagnostic.deprecated {
                tags.push(DiagnosticTag::DEPRECATED);
            }
            (!tags.is_empty()).then_some(tags)
        },
        data: None,
    }
}

/// Half-open UTF-16 range intersection. A cursor (empty query range) matches a
/// diagnostic whose range contains it; a cursor diagnostic matches a query that
/// contains it, and two cursors match only at the same position.
fn range_intersects(diagnostic: Range, query: Range) -> bool {
    let start = |position: Position| (position.line, position.character);
    let diagnostic_start = start(diagnostic.start);
    let diagnostic_end = start(diagnostic.end);
    let query_start = start(query.start);
    let query_end = start(query.end);
    if diagnostic_start == diagnostic_end && query_start == query_end {
        return diagnostic_start == query_start;
    }
    if query_start == query_end {
        return diagnostic_start <= query_start && query_start < diagnostic_end;
    }
    if diagnostic_start == diagnostic_end {
        return query_start <= diagnostic_start && diagnostic_start < query_end;
    }
    diagnostic_start < query_end && query_start < diagnostic_end
}

fn workspace_edit(edits: RenameEdits, untitled: &HashMap<PathBuf, Url>) -> WorkspaceEdit {
    let mut changes = HashMap::new();
    for (path, edits) in edits {
        let Some(uri) = path_uri(untitled, &path) else {
            continue;
        };
        let edits = edits
            .into_iter()
            .map(|edit| tower_lsp_server::lsp_types::TextEdit {
                range: to_lsp_range(edit.range),
                new_text: edit.new_text,
            })
            .collect();
        changes.insert(uri, edits);
    }
    WorkspaceEdit {
        changes: Some(changes),
        ..Default::default()
    }
}

fn is_readonly_uri(uri: &Url) -> bool {
    has_scheme(uri, "typednative-generated") || has_scheme(uri, "typednative-stdlib")
}

enum SourceInvalidated {}
impl tower_lsp_server::lsp_types::notification::Notification for SourceInvalidated {
    type Params = Value;
    const METHOD: &'static str = "typednative/sourceInvalidated";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semantic_deltas_reconstruct_the_serialized_token_array() {
        use tower_lsp_server::lsp_types::SemanticToken;
        let token = |start, length| SemanticToken {
            delta_line: 0,
            delta_start: start,
            length,
            token_type: 8,
            token_modifiers_bitset: 0,
        };
        let previous = vec![token(0, 3), token(4, 5), token(6, 1)];
        for current in [
            previous.clone(),
            vec![token(0, 3), token(4, 9), token(10, 1)],
            vec![token(0, 3)],
            vec![token(0, 3), token(4, 5), token(6, 1), token(2, 4)],
            Vec::new(),
        ] {
            let wire = |data: Vec<SemanticToken>| {
                serde_json::to_value(SemanticTokens {
                    result_id: None,
                    data,
                })
                .unwrap()["data"]
                    .as_array()
                    .unwrap()
                    .clone()
            };
            let mut reconstructed = wire(previous.clone());
            let edits = serde_json::to_value(semantic_edits(&previous, &current)).unwrap();
            for edit in edits.as_array().unwrap().iter().rev() {
                let start = edit["start"].as_u64().unwrap() as usize;
                let deleted = edit["deleteCount"].as_u64().unwrap() as usize;
                let inserted = edit["data"].as_array().cloned().unwrap_or_default();
                reconstructed.splice(start..start + deleted, inserted);
            }
            assert_eq!(reconstructed, wire(current));
        }
    }

    #[test]
    fn clearing_optional_analysis_settings_restores_defaults() {
        let mut options = AnalysisOptions::default();
        apply_analysis_settings(
            &mut options,
            &serde_json::json!({"analysis": {
                "targetTriple": "aarch64-unknown-linux-gnu", "targetCpu": "cortex-a76", "trustedBudget": 3
            }}),
        );
        assert_eq!(options.trusted_budget, Some(3));
        apply_analysis_settings(
            &mut options,
            &serde_json::json!({"analysis": {
                "targetTriple": "", "targetCpu": "", "trustedBudget": null
            }}),
        );
        assert!(options.target_triple.is_none());
        assert!(options.target_cpu.is_none());
        assert!(options.trusted_budget.is_none());
        apply_analysis_settings(&mut options, &serde_json::json!({"targetCpu":"native"}));
        apply_analysis_settings(&mut options, &serde_json::json!({"unrelated":true}));
        assert_eq!(options.target_cpu.as_deref(), Some("native"));
    }

    fn point(line: u32, character: u32) -> Position {
        Position { line, character }
    }

    fn span(start: (u32, u32), end: (u32, u32)) -> Range {
        Range {
            start: point(start.0, start.1),
            end: point(end.0, end.1),
        }
    }

    #[test]
    fn ranges_intersect_by_utf16_half_open_bounds() {
        let diagnostic = span((1, 0), (1, 10));
        assert!(range_intersects(diagnostic, span((1, 0), (1, 5))));
        assert!(range_intersects(diagnostic, span((1, 5), (1, 10))));
        assert!(range_intersects(diagnostic, span((0, 0), (2, 0))));
        assert!(!range_intersects(diagnostic, span((1, 10), (1, 20))));
        assert!(!range_intersects(diagnostic, span((0, 0), (1, 0))));
        assert!(!range_intersects(diagnostic, span((2, 0), (2, 5))));
        // A cursor query matches the diagnostic containing it, but not its
        // exclusive end.
        assert!(range_intersects(diagnostic, span((1, 5), (1, 5))));
        assert!(range_intersects(diagnostic, span((1, 0), (1, 0))));
        assert!(!range_intersects(diagnostic, span((1, 10), (1, 10))));
        // A cursor diagnostic matches a containing query.
        let cursor = span((1, 5), (1, 5));
        assert!(range_intersects(cursor, span((1, 0), (1, 10))));
        assert!(!range_intersects(cursor, span((1, 6), (1, 10))));
    }

    #[test]
    fn only_sources_and_manifests_invalidate_the_analysis() {
        let uri = |name: &str| Url::from_str(&format!("file:///tmp/{name}")).unwrap();
        assert!(watched_file_matters(&uri("a/main.tn")));
        assert!(watched_file_matters(&uri("a/package.tn.json")));
        assert!(watched_file_matters(&uri("a/build.tn")));
        assert!(!watched_file_matters(&uri("a/notes.txt")));
        assert!(!watched_file_matters(&uri("a/main.tn.bak")));
        assert!(!watched_file_matters(&uri("a/.tn-generated/hash/mathx.tn")));
        assert!(watched_file_matters(&uri("a/.tn-generated-notes/main.tn")));
    }

    #[test]
    fn remote_overlay_merges_one_provider_tree_with_open_text_precedence() {
        let scratch = test_support::scratch::Scratch::new("lsp-remote-tree-overlay");
        let mut state = State::default();
        let root = crate::remote::RemoteRoot::new(
            Url::from_str("memfs://host/project").unwrap(),
            scratch.path(),
        )
        .unwrap();
        let child = crate::remote::RemoteRoot::new(
            Url::from_str("memfs://host/project/child").unwrap(),
            scratch.path(),
        )
        .unwrap();
        let foreign = crate::remote::RemoteRoot::new(
            Url::from_str("memfs://other/secret").unwrap(),
            scratch.path(),
        )
        .unwrap();
        let source = child.path.join("module.tn");
        let secret = foreign.path.join("module.tn");
        let mut parent_snapshot = Overlay::default();
        parent_snapshot.set(&source, "parent snapshot");
        let mut child_snapshot = Overlay::default();
        child_snapshot.set(&source, "child snapshot");
        let mut foreign_snapshot = Overlay::default();
        foreign_snapshot.set(&secret, "secret");
        state
            .remote_sources
            .insert(root.path.clone(), parent_snapshot);
        state
            .remote_sources
            .insert(child.path.clone(), child_snapshot);
        state
            .remote_sources
            .insert(foreign.path.clone(), foreign_snapshot);
        state.roots = vec![root.path.clone(), child.path.clone(), foreign.path.clone()];
        state.remote.insert(root.path.clone(), root.clone());
        state.remote.insert(child.path.clone(), child.clone());
        state.remote.insert(foreign.path.clone(), foreign);
        assert_eq!(
            analysis_overlay(&state, &root.path).get(&source),
            Some("child snapshot")
        );
        let mut live = Overlay::default();
        live.set(&source, "unsaved");
        state.overlays.insert(child.path.clone(), live);
        let merged = analysis_overlay(&state, &root.path);
        assert_eq!(merged.get(&source), Some("unsaved"));
        assert!(merged.get(&secret).is_none());
    }

    #[test]
    #[allow(deprecated)]
    fn choose_project_prefers_the_standard_entry_points() {
        let scratch = test_support::scratch::Scratch::new("lsp-choose-project");
        let root = scratch.path().join("package");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/main.tn"), "function main(): void { }\n").unwrap();
        let uri = Url::from_file_path(&root).unwrap();
        let params = InitializeParams {
            root_uri: Some(uri),
            ..Default::default()
        };
        let (_, input) = choose_project(&params);
        assert_eq!(input, Some(normalize_path(&root.join("src/main.tn"))));
    }
}
