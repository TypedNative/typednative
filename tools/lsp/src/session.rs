//! The editor session: project input, overlay analysis, diagnostics and the
//! v1 queries (Phase 56 sections 5.1, 5.3, 5.5-5.8).
//!
//! A session lives on the worker thread; it owns the `!Send` compiler state.

use std::cell::{Cell, Ref, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use analysis::CodeActionCandidate as AnalysisAction;
use analysis::{
    normalize_path, AnalysisOptions, BytePos, Diagnostic as CompilerDiagnostic, Frontend, Level,
    Overlay, Project, SourceFile, SourceId, Span,
};

use crate::position::{byte_of, position_of, Position, Range};
use crate::protocol::{
    CallHierarchyItem, CodeActionCandidate, CompletionCandidate, Diagnostic, DocumentHighlight,
    DocumentLink, DocumentSymbol, HighlightKind, Hover, IncomingCall, InlayHint, LinkTarget,
    Location, OutgoingCall, PrepareRename, Related, RenameEdits, RenameError, SelectionRange,
    SemanticToken, Severity, SignatureCandidate, SignatureHelp, TextEdit, TypeHierarchyItem,
    WorkspaceSymbol,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum InputMode {
    Filesystem,
    Virtual,
    Snapshot,
}

/// The per-project editor state. `frontend` is the latest completed front end;
/// it is replaced by the semantic result's front end after the semantic stage.
pub struct Session {
    navigation_origin: u64,
    input: Option<PathBuf>,
    /// Package/source access policy; snapshot input never falls back to disk.
    input_mode: InputMode,
    options: AnalysisOptions,
    frontend: Option<Frontend>,
    overlay: Overlay,
    coherent: bool,
    generation: u64,
    /// Every compiler diagnostic of the last analysis, used by code actions
    /// (the client's context is ignored, Section 5.15.1).
    diagnostics: Vec<CompilerDiagnostic>,
    /// The newest front end when it is not coherent: quick fixes (an unresolved
    /// name) still need its parsed items and module graph, while the queries
    /// keep the last coherent front end.
    current: Option<Frontend>,
    /// Full semantic-token lists keyed by `(generation, path)`. A range request
    /// filters the cached full list, so a second request at one generation
    /// never re-lexes (Phase 56 rev 42).
    semantic_cache: HashMap<(u64, PathBuf), Vec<SemanticToken>>,
    /// Cache-hit counter, read by the unit test.
    semantic_cache_hits: u64,
    /// The full workspace scan for one generation (Phase 56 rev 50).
    workspace_scan: Option<(u64, BTreeMap<PathBuf, Vec<Diagnostic>>)>,
    /// The call-hierarchy graph for the current generation (Phase 56 rev 58).
    /// It is built once and reused by `prepare`, `incoming` and `outgoing`.
    call_hierarchy: RefCell<Option<(u64, analysis::CallHierarchyIndex)>>,
    /// The persistent type-result cache (Phase 56 rev 63), also shared across
    /// input, option and generation changes.
    type_cache: analysis::SharedTypeCache,
    /// The number of times the call-hierarchy index was built. Read by the
    /// debug seam and the tests; a repeated query at one generation must not
    /// change it.
    call_hierarchy_builds: Cell<u64>,
    /// The persistent parse cache shared by every analysis of this session
    /// (Phase 56 rev 60). It survives generation, input and option changes.
    parse_cache: analysis::SharedParseCache,
}

impl Session {
    pub fn new(options: AnalysisOptions) -> Session {
        Session {
            navigation_origin: crate::protocol::new_navigation_origin(),
            input: None,
            input_mode: InputMode::Filesystem,
            options,
            frontend: None,
            overlay: Overlay::default(),
            coherent: false,
            generation: 0,
            diagnostics: Vec::new(),
            current: None,
            semantic_cache: HashMap::new(),
            semantic_cache_hits: 0,
            workspace_scan: None,
            call_hierarchy: RefCell::new(None),
            call_hierarchy_builds: Cell::new(0),
            parse_cache: analysis::shared_parse_cache(),
            type_cache: analysis::shared_type_cache(),
        }
    }

    pub fn navigation_origin(&self) -> u64 {
        self.navigation_origin
    }

    pub(crate) fn set_navigation_origin(&mut self, origin: u64) {
        self.navigation_origin = origin;
    }

    fn scoped_uri(&self, uri: &str) -> String {
        format!(
            "{uri}?origin={}&generation={}",
            self.navigation_origin, self.generation
        )
    }

    fn unscoped_uri<'a>(&self, uri: &'a str) -> Option<&'a str> {
        let (origin, generation) = crate::protocol::navigation_origin(uri)?;
        (origin == self.navigation_origin && generation == self.generation && self.coherent)
            .then(|| uri.split_once('?').map(|(base, _)| base))?
    }

    fn read_only_input(&self, path: &Path) -> bool {
        if path.to_str().is_some_and(|path| {
            path.starts_with("typednative-generated:") || path.starts_with("typednative-stdlib:")
        }) {
            return true;
        }
        self.current
            .as_ref()
            .or(self.frontend.as_ref())
            .and_then(|frontend| {
                frontend
                    .source_id(path)
                    .map(|src| frontend.source_is_read_only(src))
            })
            .unwrap_or_else(|| is_readonly_path(path))
    }

    fn query_source(&self, frontend: &Frontend, path: &Path) -> Option<SourceId> {
        if path.to_str().is_some_and(|path| {
            path.starts_with("typednative-generated:") || path.starts_with("typednative-stdlib:")
        }) {
            return frontend.navigation_source_id(self.unscoped_uri(path.to_str()?)?);
        }
        frontend.source_id(path)
    }

    pub fn virtual_source(&self, uri: &str) -> Option<String> {
        let frontend = self.frontend.as_ref()?;
        let uri = self.unscoped_uri(uri)?;
        frontend.navigation_source_id(uri)?;
        frontend.virtual_source(uri)
    }

    fn hierarchy_key<'a>(&self, key: &'a str) -> Option<&'a str> {
        let mut parts = key.splitn(4, ':');
        if parts.next()? != "tn"
            || parts.next()?.parse::<u64>().ok()? != self.navigation_origin
            || parts.next()?.parse::<u64>().ok()? != self.generation
        {
            return None;
        }
        parts.next()
    }

    fn navigation_location(&self, frontend: &Frontend, span: Span) -> Option<Location> {
        frontend.navigation_span(span)?;
        let file = frontend.sources.try_file(span.src)?;
        let (path, uri) = match frontend.navigation_source(span.src)? {
            analysis::LinkTarget::File(path) => (normalize_path(&path), None),
            analysis::LinkTarget::Virtual(uri) => (PathBuf::new(), Some(self.scoped_uri(&uri))),
        };
        Some(Location {
            path,
            uri,
            range: range_of(file, span),
        })
    }

    /// Sets the compilation input (normalized to the compiler's path form).
    pub fn set_input(&mut self, input: impl AsRef<Path>) {
        self.input = Some(normalize_path(input.as_ref()));
        self.input_mode = InputMode::Filesystem;
        self.workspace_scan = None;
        self.call_hierarchy.borrow_mut().take();
    }

    /// Sets an untitled buffer as the compilation input. The same virtual path
    /// keys the overlay, but the analysis resolves a synthetic package and
    /// never reads a manifest above it.
    pub fn set_virtual_input(&mut self, input: impl AsRef<Path>) {
        self.input = Some(normalize_path(input.as_ref()));
        self.input_mode = InputMode::Virtual;
        self.workspace_scan = None;
        self.call_hierarchy.borrow_mut().take();
    }

    pub fn set_snapshot_input(&mut self, input: impl AsRef<Path>) {
        self.input = Some(normalize_path(input.as_ref()));
        self.input_mode = InputMode::Snapshot;
        self.workspace_scan = None;
        self.call_hierarchy.borrow_mut().take();
    }

    fn project(&self, input: &Path, mode: InputMode) -> Project {
        let options = self.options.clone();
        let parse = self.parse_cache.clone();
        let types = self.type_cache.clone();
        match mode {
            InputMode::Filesystem => Project::with_caches(input, options, parse, types),
            InputMode::Virtual => Project::with_virtual_caches(input, options, parse, types),
            InputMode::Snapshot => Project::with_snapshot_caches(input, options, parse, types),
        }
    }

    /// Applies the editor's analysis options (Phase 56 rev 37). The next
    /// analysis uses them; the current one is not retroactively rechecked.
    pub fn set_options(&mut self, options: AnalysisOptions) {
        self.semantic_cache.clear();
        self.workspace_scan = None;
        self.call_hierarchy.borrow_mut().take();
        self.options = options;
    }

    /// Applies the rename opt-ins (Phase 56 rev 18). The options are also
    /// propagated to the live front end so a rename answered before the next
    /// analysis already uses them (Phase 56 rev 62).
    pub fn configure_rename(
        &mut self,
        rename_outside_root_package: bool,
        rename_split_shared_implementers: bool,
    ) {
        self.options.rename_outside_root_package = rename_outside_root_package;
        self.options.rename_split_shared_implementers = rename_split_shared_implementers;
        for frontend in [self.frontend.as_mut(), self.current.as_mut()]
            .into_iter()
            .flatten()
        {
            frontend.options.rename_outside_root_package = rename_outside_root_package;
            frontend.options.rename_split_shared_implementers = rename_split_shared_implementers;
        }
    }

    pub fn input(&self) -> Option<&Path> {
        self.input.as_deref()
    }

    /// The analyzed real source files and their content hashes (Phase 56
    /// rev 57). The worker sends this to the server's persistent source cache.
    pub fn source_hashes(&self) -> Vec<(PathBuf, u64)> {
        let Some(frontend) = self.current.as_ref().or(self.frontend.as_ref()) else {
            return Vec::new();
        };
        let Some(data) = frontend.data.as_ref() else {
            return Vec::new();
        };
        frontend
            .sources
            .files()
            .filter(|file| data.reachable_sources.contains(&file.id()))
            .filter_map(|file| {
                real_path(file).map(|path| (path, analysis::content_hash(file.text().as_bytes())))
            })
            .collect()
    }

    /// The parse-cache counters of this session (Phase 56 rev 60). A repeated
    /// analysis of unchanged text must not increase `misses`.
    pub fn parse_cache_stats(&self) -> analysis::ParseCacheStats {
        self.parse_cache
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .stats()
    }

    /// The type-cache counters of this session (Phase 56 rev 63).
    pub fn type_cache_stats(&self) -> analysis::TypeCacheStats {
        self.type_cache
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .stats()
    }

    /// Runs the front end for `generation` and returns the diagnostics grouped
    /// by file. `None` when no input has been chosen yet.
    ///
    /// When the buffer does not reach a coherent state (for example while the
    /// user is typing `receiver.`), the previous coherent front end is kept for
    /// completion and the other queries answer empty; the semantic stage does
    /// not run on the stale state.
    pub fn analyze_frontend(
        &mut self,
        generation: u64,
        overlay: &Overlay,
    ) -> Option<BTreeMap<PathBuf, Vec<Diagnostic>>> {
        // A new front end invalidates every cached token list (Phase 56 rev 42).
        self.semantic_cache.clear();
        let input = self.input.as_ref()?.clone();
        let project = self.project(&input, self.input_mode);
        let frontend = project.analyze_frontend(overlay);
        let diagnostics = diagnostics_by_file(&frontend, &frontend.diagnostics, &input);
        let coherent = frontend.data.is_some();
        self.diagnostics = frontend.diagnostics.clone();
        if coherent || self.frontend.is_none() {
            self.frontend = Some(frontend);
            self.current = None;
        } else {
            self.current = Some(frontend);
        }
        self.overlay = overlay.clone();
        self.coherent = coherent;
        self.generation = generation;
        Some(diagnostics)
    }

    /// Marks `generation` as cancelled: the worker abandoned the analysis
    /// (Phase 56 rev 52). The active front end is dropped so a query does not
    /// answer from the previous generation; the next analysis starts fresh.
    pub fn cancel(&mut self, generation: u64) {
        self.generation = generation;
        self.coherent = false;
        self.frontend = None;
        self.current = None;
        self.diagnostics.clear();
        self.semantic_cache.clear();
        self.call_hierarchy.borrow_mut().take();
    }

    /// Runs the semantic analyses for `generation` and returns **all**
    /// diagnostics (front end + semantics) grouped by file, so the second
    /// publication replaces the first without losing front-end messages. A
    /// stale generation returns `None` and leaves the session untouched.
    pub fn analyze_semantics(
        &mut self,
        generation: u64,
    ) -> Option<BTreeMap<PathBuf, Vec<Diagnostic>>> {
        if self.generation != generation || !self.coherent {
            return None;
        }
        let input = self.input.clone()?;
        let frontend = self.frontend.take()?;
        let semantic = frontend.analyze_semantics();
        let all = semantic.all_diagnostics();
        let diagnostics = diagnostics_by_file(&semantic.frontend, &all, &input);
        self.diagnostics = all;
        self.frontend = Some(semantic.frontend);
        self.current = None;
        Some(diagnostics)
    }

    /// The full workspace scan (Phase 56 rev 50): every `.tn` file under the
    /// registered workspace `roots`, plus the files the analyses report.
    ///
    /// Each folder's project input is analyzed first (one whole package), then
    /// every source not covered by those analyses is analyzed as its own input.
    /// The active project and its diagnostics are not changed; the result is
    /// cached for `generation`.
    pub fn workspace_diagnostics(
        &mut self,
        generation: u64,
        roots: &[PathBuf],
        inputs: &[PathBuf],
    ) -> BTreeMap<PathBuf, Vec<Diagnostic>> {
        let mut inputs = inputs.to_vec();
        if let Some(input) = &self.input {
            inputs.push(input.clone());
        }
        let overlay = self.overlay.clone();
        self.workspace_diagnostics_with(generation, roots, &inputs, &overlay)
    }

    /// The full workspace scan with the caller's merged overlay and inputs
    /// (Phase 56 rev 54: one scan across every project).
    pub fn workspace_diagnostics_with(
        &mut self,
        generation: u64,
        roots: &[PathBuf],
        inputs: &[PathBuf],
        overlay: &Overlay,
    ) -> BTreeMap<PathBuf, Vec<Diagnostic>> {
        self.workspace_diagnostics_with_snapshots(generation, roots, inputs, overlay, &[])
    }

    pub fn workspace_diagnostics_with_snapshots(
        &mut self,
        generation: u64,
        roots: &[PathBuf],
        inputs: &[PathBuf],
        overlay: &Overlay,
        snapshot_roots: &[PathBuf],
    ) -> BTreeMap<PathBuf, Vec<Diagnostic>> {
        if let Some((cached, files)) = &self.workspace_scan {
            if *cached == generation {
                return files.clone();
            }
        }
        let normalized_roots: Vec<_> = roots.iter().map(|root| normalize_path(root)).collect();
        let roots = normalized_roots.as_slice();
        let normalized_snapshot_roots: Vec<_> = snapshot_roots
            .iter()
            .map(|root| normalize_path(root))
            .collect();
        let snapshot_roots = normalized_snapshot_roots.as_slice();
        let mut sources = workspace_sources(roots);
        sources.extend(
            overlay
                .iter()
                .map(|(path, _)| path.to_path_buf())
                .filter(|path| {
                    path_is_under(path, roots) && path.extension().is_some_and(|ext| ext == "tn")
                }),
        );
        sources.sort();
        sources.dedup();
        let mut reports: BTreeMap<PathBuf, Vec<Diagnostic>> = BTreeMap::new();
        let mut covered: HashSet<PathBuf> = HashSet::new();
        let mut analyses: Vec<PathBuf> = inputs.iter().map(|input| normalize_path(input)).collect();
        analyses.sort();
        analyses.dedup();
        for input in analyses {
            self.scan_input(
                &input,
                roots,
                &mut reports,
                &mut covered,
                overlay,
                snapshot_roots,
            );
        }
        for source in &sources {
            if covered.contains(source) {
                continue;
            }
            self.scan_input(
                source,
                roots,
                &mut reports,
                &mut covered,
                overlay,
                snapshot_roots,
            );
        }
        for source in sources {
            reports.entry(source).or_default();
        }
        self.workspace_scan = Some((generation, reports.clone()));
        reports
    }

    /// Analyzes one input for the workspace scan and merges its diagnostics.
    /// A panic becomes an `E9000` on that input, so one broken file cannot take
    /// the scan down (the same convention as the active analysis).
    fn scan_input(
        &self,
        input: &Path,
        roots: &[PathBuf],
        reports: &mut BTreeMap<PathBuf, Vec<Diagnostic>>,
        covered: &mut HashSet<PathBuf>,
        overlay: &Overlay,
        snapshot_roots: &[PathBuf],
    ) {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mode = if snapshot_roots.iter().any(|root| input.starts_with(root)) {
                InputMode::Snapshot
            } else if self.input.as_deref() == Some(input) && self.input_mode == InputMode::Virtual
            {
                InputMode::Virtual
            } else {
                InputMode::Filesystem
            };
            let project = self.project(input, mode);
            let frontend = project.analyze_frontend(overlay);
            let semantic = frontend.analyze_semantics();
            let all = semantic.all_diagnostics();
            let diagnostics = diagnostics_by_file(&semantic.frontend, &all, input);
            let sources: Vec<PathBuf> = semantic
                .frontend
                .data
                .as_ref()
                .map(|data| {
                    semantic
                        .frontend
                        .sources
                        .files()
                        .filter(|file| data.reachable_sources.contains(&file.id()))
                        .filter_map(real_path)
                        .collect()
                })
                .unwrap_or_default();
            (diagnostics, sources)
        }));
        match outcome {
            Ok((diagnostics, sources)) => {
                for (path, items) in diagnostics {
                    let entry = reports.entry(path).or_default();
                    for item in items {
                        if !entry.contains(&item) {
                            entry.push(item);
                        }
                    }
                }
                for source in sources {
                    if path_is_under(&source, roots) {
                        covered.insert(source);
                    }
                }
            }
            Err(payload) => {
                let path = normalize_path(input);
                reports.entry(path.clone()).or_default().push(Diagnostic {
                    range: Range::zero(),
                    severity: Severity::Error,
                    code: "E9000".to_string(),
                    code_description: Some("typednative-doc:/diagnostics/E9000".to_string()),
                    message: format!(
                        "internal compiler error during workspace analysis: {}",
                        panic_text(payload.as_ref())
                    ),
                    source: "typednative".to_string(),
                    related: Vec::new(),
                    unnecessary: false,
                    deprecated: false,
                });
                if path_is_under(&path, roots) {
                    covered.insert(path);
                }
            }
        }
        let input = normalize_path(input);
        if path_is_under(&input, roots) {
            covered.insert(input);
        }
    }

    /// Hover at a UTF-16 position (Section 5.6).
    pub fn hover(&self, path: &Path, position: Position) -> Option<Hover> {
        if !self.coherent {
            return None;
        }
        let frontend = self.frontend.as_ref()?;
        let src = self.query_source(frontend, path)?;
        let file = frontend.sources.try_file(src)?;
        let byte = byte_of(file, position);
        let hover = frontend.hover(src, byte)?;
        if hover.type_name.is_none() && hover.declaration.is_none() {
            return None;
        }
        let mut contents = String::new();
        if let Some(ref type_name) = hover.type_name {
            contents.push_str("```typednative\n");
            contents.push_str(type_name);
            contents.push_str("\n```");
        }
        if let Some(ref declaration) = hover.declaration {
            if !contents.is_empty() {
                contents.push_str("\n\n");
            }
            contents.push_str(declaration);
        }
        if let Some(ref documentation) = hover.documentation {
            if !contents.is_empty() {
                contents.push_str("\n\n");
            }
            contents.push_str(documentation);
        }
        let range = hover
            .declaration_span
            .filter(|span| span.src == src)
            .map(|span| range_of(file, span));
        Some(Hover { contents, range })
    }

    /// The declaration outline of `path` (Section 5.11). An unknown file or a
    /// front end that did not reach a coherent state yields an empty outline.
    pub fn document_symbols(&self, path: &Path) -> Vec<DocumentSymbol> {
        if !self.coherent {
            return Vec::new();
        }
        let Some(frontend) = self.frontend.as_ref() else {
            return Vec::new();
        };
        let Some(src) = self.query_source(frontend, path) else {
            return Vec::new();
        };
        let Some(file) = frontend.sources.try_file(src) else {
            return Vec::new();
        };
        convert_symbols(frontend.document_symbols(src), file)
    }

    /// The declarations of every real source file whose name contains `query`
    /// (Section 5.19). Fields and methods carry their parent's name as the
    /// container; synthetic and generated sources are not reported.
    pub fn workspace_symbols(&self, query: &str) -> Vec<WorkspaceSymbol> {
        if !self.coherent {
            return Vec::new();
        }
        let Some(frontend) = self.frontend.as_ref() else {
            return Vec::new();
        };
        let mut symbols = Vec::new();
        for symbol in frontend.workspace_symbols(query) {
            let Some(file) = frontend.sources.try_file(symbol.span.src) else {
                continue;
            };
            let Some(path) = real_path(file) else {
                continue;
            };
            symbols.push(WorkspaceSymbol {
                name: symbol.name,
                kind: symbol.kind,
                container: symbol.container,
                location: Location {
                    path,
                    uri: None,
                    range: range_of(file, symbol.span),
                },
            });
        }
        // The analysis answer is already ranked (Section 5.19); converting a
        // span to a protocol location must not reorder it.
        symbols
    }

    /// The call-hierarchy item at a UTF-16 position (Section 5.20). The index
    /// is built on the first query of a generation and reused (Phase 56
    /// rev 58).
    pub fn prepare_call_hierarchy(
        &self,
        path: &Path,
        position: Position,
    ) -> Vec<CallHierarchyItem> {
        if !self.coherent {
            return Vec::new();
        }
        let Some(frontend) = self.frontend.as_ref() else {
            return Vec::new();
        };
        let Some(src) = self.query_source(frontend, path) else {
            return Vec::new();
        };
        let Some(file) = frontend.sources.try_file(src) else {
            return Vec::new();
        };
        let byte = byte_of(file, position);
        let Some(index) = self.call_hierarchy_index() else {
            return Vec::new();
        };
        frontend
            .prepare_call_hierarchy_with(&index, src, byte)
            .into_iter()
            .filter_map(|entry| call_item(self, frontend, entry))
            .collect()
    }

    /// The callers of the definition named by `data`, with their call sites.
    pub fn incoming_calls(&self, data: &str) -> Vec<IncomingCall> {
        if !self.coherent {
            return Vec::new();
        }
        let Some(index) = self.call_hierarchy_index() else {
            return Vec::new();
        };
        let Some(frontend) = self.frontend.as_ref() else {
            return Vec::new();
        };
        let Some(data) = self.hierarchy_key(data) else {
            return Vec::new();
        };
        index
            .incoming(data)
            .into_iter()
            .filter_map(|connection| {
                let from = call_item(self, frontend, connection.entry.clone())?;
                let file = frontend.sources.try_file(connection.entry.selection.src)?;
                Some(IncomingCall {
                    from,
                    from_ranges: connection
                        .call_sites
                        .iter()
                        .map(|span| range_of(file, *span))
                        .collect(),
                })
            })
            .collect()
    }

    /// The callees of the definition named by `data`, with their call sites.
    pub fn outgoing_calls(&self, data: &str) -> Vec<OutgoingCall> {
        if !self.coherent {
            return Vec::new();
        }
        let Some(index) = self.call_hierarchy_index() else {
            return Vec::new();
        };
        let Some(frontend) = self.frontend.as_ref() else {
            return Vec::new();
        };
        let Some(data) = self.hierarchy_key(data) else {
            return Vec::new();
        };
        index
            .outgoing(data)
            .into_iter()
            .filter_map(|connection| {
                let to = call_item(self, frontend, connection.entry)?;
                let source = connection.call_sites.first().map(|span| span.src);
                let from_ranges = match source {
                    Some(src) => {
                        let file = frontend.sources.try_file(src)?;
                        connection
                            .call_sites
                            .iter()
                            .map(|span| range_of(file, *span))
                            .collect()
                    }
                    None => Vec::new(),
                };
                Some(OutgoingCall { to, from_ranges })
            })
            .collect()
    }

    /// The cached call-hierarchy index for the current generation, building it
    /// on first use (Phase 56 rev 58). `None` while the session has no
    /// coherent front end.
    fn call_hierarchy_index(&self) -> Option<Ref<'_, analysis::CallHierarchyIndex>> {
        if !self.coherent {
            return None;
        }
        let generation = self.generation;
        if !self
            .call_hierarchy
            .borrow()
            .as_ref()
            .is_some_and(|(cached, _)| *cached == generation)
        {
            let data = self.frontend.as_ref()?.data.as_ref()?;
            let index = analysis::CallHierarchyIndex::build(data);
            *self.call_hierarchy.borrow_mut() = Some((generation, index));
            self.call_hierarchy_builds
                .set(self.call_hierarchy_builds.get() + 1);
        }
        let slot = self.call_hierarchy.borrow();
        if !slot
            .as_ref()
            .is_some_and(|(cached, _)| *cached == generation)
        {
            return None;
        }
        Some(Ref::map(slot, |slot| {
            &slot.as_ref().expect("the generation was checked").1
        }))
    }

    /// The number of call-hierarchy indexes this session has built. The
    /// protocol test reads it through the server's test seam; a repeated query
    /// at one generation must not change it (Phase 56 rev 58).
    pub fn call_hierarchy_builds(&self) -> u64 {
        self.call_hierarchy_builds.get()
    }

    /// The import edits for a `workspace/willRenameFiles` operation (Phase 56
    /// rev 45). Every moved module contributes the imports whose module prefix
    /// names its old path; the result is grouped by file and sorted.
    pub fn module_move_edits(&self, renames: &[(PathBuf, PathBuf)]) -> RenameEdits {
        if !self.coherent {
            return Vec::new();
        }
        let Some(frontend) = self.frontend.as_ref() else {
            return Vec::new();
        };
        let mut files: BTreeMap<PathBuf, Vec<TextEdit>> = BTreeMap::new();
        for planned in frontend.module_moves_plan(renames).files {
            let Some(src) = frontend.source_id(&planned.path) else {
                continue;
            };
            let Some(source) = frontend.sources.try_file(src) else {
                continue;
            };
            let edits = files.entry(planned.path.clone()).or_default();
            for edit in planned.edits {
                let text_edit = TextEdit {
                    range: range_of(source, edit.span),
                    new_text: edit.text,
                };
                if !edits.contains(&text_edit) {
                    edits.push(text_edit);
                }
            }
        }
        let mut result: RenameEdits = files.into_iter().collect();
        for (_, edits) in &mut result {
            edits.sort_by_key(|edit| (edit.range.start, edit.range.end));
            edits.dedup();
        }
        result
    }

    /// The semantic tokens of `path`, split per line (Section 5.12).
    pub fn semantic_tokens(&mut self, path: &Path) -> Vec<SemanticToken> {
        self.semantic_tokens_in(path, None)
    }

    /// The semantic tokens of `path`, optionally only those intersecting
    /// `range` (Phase 56 rev 35, `textDocument/semanticTokens/range`). The
    /// full list is cached per `(generation, path)`; a range filters it and
    /// does not re-lex (Phase 56 rev 42).
    pub fn semantic_tokens_in(&mut self, path: &Path, range: Option<Range>) -> Vec<SemanticToken> {
        let key = (self.generation, path.to_path_buf());
        let tokens = if let Some(cached) = self.semantic_cache.get(&key) {
            self.semantic_cache_hits += 1;
            cached.clone()
        } else {
            let computed = self.compute_semantic_tokens(path);
            self.semantic_cache.insert(key, computed.clone());
            computed
        };
        match range {
            Some(range) => tokens
                .into_iter()
                .filter(|token| token.range.start < range.end && token.range.end > range.start)
                .collect(),
            None => tokens,
        }
    }

    fn compute_semantic_tokens(&self, path: &Path) -> Vec<SemanticToken> {
        if !self.coherent {
            return Vec::new();
        }
        let Some(frontend) = self.frontend.as_ref() else {
            return Vec::new();
        };
        let Some(src) = self.query_source(frontend, path) else {
            return Vec::new();
        };
        let Some(file) = frontend.sources.try_file(src) else {
            return Vec::new();
        };
        let mut tokens = Vec::new();
        for token in frontend.semantic_tokens_in(src, None) {
            split_semantic_token(file, token.span, token.kind, token.modifiers, &mut tokens);
        }
        tokens
    }

    /// The inlay hints of `path` inside `range` (Section 5.13).
    pub fn inlay_hints(&self, path: &Path, range: Range) -> Vec<InlayHint> {
        if !self.coherent {
            return Vec::new();
        }
        let Some(frontend) = self.frontend.as_ref() else {
            return Vec::new();
        };
        let Some(src) = self.query_source(frontend, path) else {
            return Vec::new();
        };
        let Some(file) = frontend.sources.try_file(src) else {
            return Vec::new();
        };
        let lo = byte_of(file, range.start);
        let hi = byte_of(file, range.end);
        frontend
            .inlay_hints(src, Some((lo, hi)))
            .into_iter()
            .map(|hint| InlayHint {
                position: position_of(file, hint.offset),
                label: hint.label,
                kind: hint.kind,
            })
            .collect()
    }

    /// Completion at a UTF-16 position (Section 5.14). When the current buffer
    /// does not parse, the last coherent front end answers and the cursor
    /// context is read from the unsaved buffer.
    pub fn completion(&self, path: &Path, position: Position) -> Vec<CompletionCandidate> {
        if self.read_only_input(path) {
            return Vec::new();
        }
        let Some(frontend) = self.frontend.as_ref() else {
            return Vec::new();
        };
        let Some(src) = self.query_source(frontend, path) else {
            return Vec::new();
        };
        if self.coherent {
            let Some(file) = frontend.sources.try_file(src) else {
                return Vec::new();
            };
            let byte = byte_of(file, position);
            return frontend
                .completion(src, byte)
                .into_iter()
                .map(|candidate| completion_candidate(file, candidate))
                .collect();
        }
        let Some(text) = self.current_text(path) else {
            return Vec::new();
        };
        let mut sources = analysis::SourceMap::new();
        let name = path.to_string_lossy().into_owned();
        let tmp = sources.add(&name, &text);
        let file = sources.file(tmp);
        let byte = byte_of(file, position);
        frontend
            .completion_with_text(src, byte, &text)
            .into_iter()
            .map(|candidate| completion_candidate(file, candidate))
            .collect()
    }

    fn current_text(&self, path: &Path) -> Option<String> {
        if let Some(text) = self.overlay.get(path) {
            return Some(text.to_string());
        }
        std::fs::read_to_string(path).ok()
    }

    /// Goto-definition at a UTF-16 position (Section 5.7).
    pub fn definition(&self, path: &Path, position: Position) -> Option<Location> {
        if !self.coherent {
            return None;
        }
        let frontend = self.frontend.as_ref()?;
        let src = self.query_source(frontend, path)?;
        let file = frontend.sources.try_file(src)?;
        let byte = byte_of(file, position);
        let definition = frontend.def_at(src, byte)?;
        let span = frontend.declaration_span(definition)?;
        self.navigation_location(frontend, span)
    }

    /// Go to the declaration of a definition (`textDocument/declaration`,
    /// Phase 56 rev 33). The language has one declaration site per definition,
    /// so this is the same answer as `definition`.
    pub fn declaration(&self, path: &Path, position: Position) -> Option<Location> {
        self.definition(path, position)
    }

    /// Go to the implementation of the interface, method or class at a UTF-16
    /// position (Phase 56 rev 33).
    pub fn implementations(&self, path: &Path, position: Position) -> Vec<Location> {
        if !self.coherent {
            return Vec::new();
        }
        let Some(frontend) = self.frontend.as_ref() else {
            return Vec::new();
        };
        let Some(src) = self.query_source(frontend, path) else {
            return Vec::new();
        };
        let Some(file) = frontend.sources.try_file(src) else {
            return Vec::new();
        };
        let byte = byte_of(file, position);
        let Some(definition) = frontend.def_at(src, byte) else {
            return Vec::new();
        };
        frontend
            .implementation_spans(definition)
            .into_iter()
            .filter_map(|span| self.navigation_location(frontend, span))
            .collect()
    }

    /// Go to the declaration of the type of the expression or binding at a
    /// UTF-16 position (Phase 56 rev 26, Section 5.23).
    pub fn type_definition(&self, path: &Path, position: Position) -> Option<Location> {
        if !self.coherent {
            return None;
        }
        let frontend = self.frontend.as_ref()?;
        let src = self.query_source(frontend, path)?;
        let file = frontend.sources.try_file(src)?;
        let byte = byte_of(file, position);
        let definition = frontend.type_definition(src, byte)?;
        let span = frontend.declaration_span(definition)?;
        self.navigation_location(frontend, span)
    }

    /// The type hierarchy item at a UTF-16 position (Phase 56 rev 33).
    pub fn prepare_type_hierarchy(
        &self,
        path: &Path,
        position: Position,
    ) -> Vec<TypeHierarchyItem> {
        if !self.coherent {
            return Vec::new();
        }
        let Some(frontend) = self.frontend.as_ref() else {
            return Vec::new();
        };
        let Some(src) = self.query_source(frontend, path) else {
            return Vec::new();
        };
        let Some(file) = frontend.sources.try_file(src) else {
            return Vec::new();
        };
        let byte = byte_of(file, position);
        frontend
            .prepare_type_hierarchy(src, byte)
            .and_then(|entry| type_hierarchy_item(self, frontend, entry))
            .into_iter()
            .collect()
    }

    /// The direct supertypes of the type named by a hierarchy item's `data`.
    pub fn type_hierarchy_supertypes(&self, data: &str) -> Vec<TypeHierarchyItem> {
        self.type_hierarchy_related(data, Frontend::type_hierarchy_supertypes)
    }

    /// The direct subtypes of the type named by a hierarchy item's `data`.
    pub fn type_hierarchy_subtypes(&self, data: &str) -> Vec<TypeHierarchyItem> {
        self.type_hierarchy_related(data, Frontend::type_hierarchy_subtypes)
    }

    fn type_hierarchy_related(
        &self,
        data: &str,
        query: fn(&Frontend, analysis::DefId) -> Vec<analysis::TypeHierarchyEntry>,
    ) -> Vec<TypeHierarchyItem> {
        if !self.coherent {
            return Vec::new();
        }
        let Some(frontend) = self.frontend.as_ref() else {
            return Vec::new();
        };
        let Some(definition) = self
            .hierarchy_key(data)
            .and_then(|key| key.parse::<u32>().ok())
            .map(analysis::DefId)
        else {
            return Vec::new();
        };
        query(frontend, definition)
            .into_iter()
            .filter_map(|entry| type_hierarchy_item(self, frontend, entry))
            .collect()
    }

    /// The nested selection ranges at each position (Phase 56 rev 33).
    /// The nested selection ranges at each position (Phase 56 rev 33). The
    /// lexical word and the file are answered even while the buffer does not
    /// parse and no coherent front end exists.
    pub fn selection_ranges(&self, path: &Path, positions: &[Position]) -> Vec<SelectionRange> {
        let frontend = self.current.as_ref().or(self.frontend.as_ref());
        if let Some(frontend) = frontend {
            if let Some(src) = self.query_source(frontend, path) {
                if let Some(file) = frontend.sources.try_file(src) {
                    return positions
                        .iter()
                        .map(|position| {
                            let byte = byte_of(file, *position);
                            selection_chain(frontend, src, byte)
                        })
                        .collect();
                }
            }
        }
        self.lexical_selection_ranges(path, positions)
    }

    fn lexical_selection_ranges(&self, path: &Path, positions: &[Position]) -> Vec<SelectionRange> {
        let Some(text) = self.current_text(path) else {
            return positions
                .iter()
                .map(|_| SelectionRange::default())
                .collect();
        };
        let name = path.to_string_lossy().into_owned();
        let mut sources = analysis::SourceMap::new();
        let src = sources.add(&name, &text);
        let file = sources.file(src);
        let whole = SelectionRange {
            range: Range {
                start: Position {
                    line: 0,
                    character: 0,
                },
                end: position_of(file, BytePos(text.len() as u32)),
            },
            parent: None,
        };
        positions
            .iter()
            .map(|position| {
                let byte = byte_of(file, *position);
                lexical_word_span(&text, byte)
                    .map(|(lo, hi)| SelectionRange {
                        range: Range {
                            start: position_of(file, BytePos(lo)),
                            end: position_of(file, BytePos(hi)),
                        },
                        parent: Some(Box::new(whole.clone())),
                    })
                    .unwrap_or_else(|| whole.clone())
            })
            .collect()
    }

    /// The document links of `path` (Phase 56 rev 33).
    pub fn document_links(&self, path: &Path) -> Vec<DocumentLink> {
        let Some(frontend) = self.frontend.as_ref() else {
            return Vec::new();
        };
        let Some(src) = self.query_source(frontend, path) else {
            return Vec::new();
        };
        let Some(file) = frontend.sources.try_file(src) else {
            return Vec::new();
        };
        frontend
            .document_links(src)
            .into_iter()
            .map(|link| DocumentLink {
                range: range_of(file, link.span),
                target: link.target.map(|target| match target {
                    analysis::LinkTarget::File(path) => LinkTarget::File(path),
                    analysis::LinkTarget::Virtual(uri) => {
                        LinkTarget::Virtual(self.scoped_uri(&uri))
                    }
                }),
                tooltip: link.tooltip,
            })
            .collect()
    }

    /// The text of a synthetic standard-library document (Phase 56 rev 33).
    pub fn stdlib_source(&self, uri: &str) -> Option<String> {
        self.frontend.as_ref()?.stdlib_source(uri)
    }

    /// The code lenses of the buffer (Phase 56 rev 27, Section 5.25): lexical,
    /// so they do not depend on a coherent front end.
    pub fn code_lenses(&self, path: &Path) -> Vec<crate::protocol::CodeLens> {
        let Some(text) = self.current_text(path) else {
            return Vec::new();
        };
        let name = path.to_string_lossy().into_owned();
        let mut sources = analysis::SourceMap::new();
        let src = sources.add(&name, &text);
        let file = sources.file(src);
        analysis::code_lenses(&name, &text)
            .into_iter()
            .map(|lens| crate::protocol::CodeLens {
                range: Range {
                    start: position_of(file, BytePos(lens.lo)),
                    end: position_of(file, BytePos(lens.hi)),
                },
                kind: lens.kind,
                function: lens.function,
            })
            .collect()
    }

    /// The folding ranges of the buffer (Phase 56 rev 26, Section 5.24). The
    /// answer is lexical, so it does not depend on a coherent front end.
    pub fn folding_ranges(&self, path: &Path) -> Vec<analysis::FoldingRange> {
        self.current_text(path)
            .map(|text| analysis::folding_ranges(&text))
            .unwrap_or_default()
    }

    /// Every recorded occurrence of the definition at a UTF-16 position
    /// (Section 5.16). The declaration is included when `include_declaration`
    /// is set; an exact use and a coarse use (at its enclosing span) in a real
    /// source file are both reported.
    pub fn references(
        &self,
        path: &Path,
        position: Position,
        include_declaration: bool,
    ) -> Vec<Location> {
        if !self.coherent {
            return Vec::new();
        }
        let Some(frontend) = self.frontend.as_ref() else {
            return Vec::new();
        };
        let Some(src) = self.query_source(frontend, path) else {
            return Vec::new();
        };
        let Some(file) = frontend.sources.try_file(src) else {
            return Vec::new();
        };
        let byte = byte_of(file, position);
        let Some(definition) = frontend.def_at(src, byte) else {
            return Vec::new();
        };
        let mut locations = Vec::new();
        let mut spans = frontend.reference_spans(definition, false);
        if include_declaration {
            spans.extend(frontend.declaration_span(definition));
        }
        for span in spans {
            if let Some(location) = self.navigation_location(frontend, span) {
                locations.push(location);
            }
        }
        locations.sort_by(|left, right| {
            (&left.path, &left.uri, left.range).cmp(&(&right.path, &right.uri, right.range))
        });
        locations.dedup();
        locations
    }

    /// The occurrences of the definition at `position` inside `path` alone
    /// (Section 5.16). The declaration and every use are reported; a value or
    /// field written by an assignment is `Write`, a read is `Read`, and a
    /// method/type/variant/const is `Text`.
    pub fn document_highlights(&self, path: &Path, position: Position) -> Vec<DocumentHighlight> {
        if !self.coherent {
            return Vec::new();
        }
        let Some(frontend) = self.frontend.as_ref() else {
            return Vec::new();
        };
        let Some(src) = self.query_source(frontend, path) else {
            return Vec::new();
        };
        let Some(file) = frontend.sources.try_file(src) else {
            return Vec::new();
        };
        let byte = byte_of(file, position);
        frontend
            .document_highlights(src, byte)
            .into_iter()
            .map(|highlight| DocumentHighlight {
                range: range_of(file, highlight.span),
                kind: match highlight.kind {
                    analysis::HighlightKind::Text => HighlightKind::Text,
                    analysis::HighlightKind::Read => HighlightKind::Read,
                    analysis::HighlightKind::Write => HighlightKind::Write,
                },
            })
            .collect()
    }

    /// The canonical text of the buffer as one whole-document edit
    /// (Section 5.18). A missing buffer or a file the parser rejects yields no
    /// edit.
    /// The whole-document format of `path` with the canonical options
    /// (Section 5.18). Kept for callers that do not carry editor options.
    pub fn formatting(&self, path: &Path) -> Vec<TextEdit> {
        self.formatting_with(path, None, analysis::FormatOptions::default())
    }

    /// Format the buffer, or only the requested range, with `options`
    /// (Section 5.18, rev 19). A whole-document request returns one edit; a
    /// range request returns only the line hunks that intersect it.
    pub fn formatting_with(
        &self,
        path: &Path,
        range: Option<Range>,
        options: analysis::FormatOptions,
    ) -> Vec<TextEdit> {
        if self.read_only_input(path) {
            return Vec::new();
        }
        let Some(text) = self.current_text(path) else {
            return Vec::new();
        };
        let name = path.to_string_lossy().into_owned();
        let Some(formatted) = analysis::format_source_with_options(&name, &text, &options) else {
            return Vec::new();
        };
        if formatted == text {
            return Vec::new();
        }
        let mut sources = analysis::SourceMap::new();
        let src = sources.add(&name, &text);
        let file = sources.file(src);
        let whole = || {
            let end = position_of(file, BytePos(text.len() as u32));
            TextEdit {
                range: Range {
                    start: Position {
                        line: 0,
                        character: 0,
                    },
                    end,
                },
                new_text: formatted.clone(),
            }
        };
        let Some(range) = range else {
            return vec![whole()];
        };
        let lo = byte_of(file, range.start) as usize;
        let hi = byte_of(file, range.end) as usize;
        if lo == 0 && hi >= text.len() {
            return vec![whole()];
        }
        let original_lines: Vec<&str> = text.split('\n').collect();
        let formatted_lines: Vec<&str> = formatted.split('\n').collect();
        // A full line diff is quadratic. A very large file keeps the whole
        // document correct by replacing the single changed middle slice
        // between the common prefix and suffix (Phase 56 rev 39).
        let hunks = if original_lines.len().saturating_mul(formatted_lines.len()) > 4_000_000 {
            coarse_line_hunks(&original_lines, &formatted_lines)
        } else {
            line_hunks(&original_lines, &formatted_lines)
        };
        let starts = line_starts(&original_lines);
        let formatted_starts = line_starts(&formatted_lines);
        let mut edits = Vec::new();
        for (original_start, original_end, formatted_start, formatted_end) in hunks {
            let start = starts[original_start];
            let end = starts.get(original_end).copied().unwrap_or(text.len());
            if start > hi || end < lo {
                continue;
            }
            let replace_start = formatted_starts[formatted_start];
            let replace_end = formatted_starts
                .get(formatted_end)
                .copied()
                .unwrap_or(formatted.len());
            edits.push(TextEdit {
                range: Range {
                    start: position_of(file, BytePos(start as u32)),
                    end: position_of(file, BytePos(end as u32)),
                },
                new_text: formatted[replace_start..replace_end].to_string(),
            });
        }
        edits
    }

    /// The signature of the call around a UTF-16 position (Section 5.17).
    pub fn signature_help(&self, path: &Path, position: Position) -> Option<SignatureHelp> {
        if !self.coherent {
            return None;
        }
        let frontend = self.frontend.as_ref()?;
        let src = self.query_source(frontend, path)?;
        let file = frontend.sources.try_file(src)?;
        let byte = byte_of(file, position);
        let answer = frontend.signature_help(src, byte)?;
        Some(SignatureHelp {
            candidates: answer
                .candidates
                .into_iter()
                .map(|candidate| SignatureCandidate {
                    label: candidate.label,
                    parameters: candidate.parameters,
                    documentation: candidate.documentation,
                })
                .collect(),
            active_signature: answer.active_signature,
            active_parameter: answer.active,
        })
    }

    /// Rename a declaration, field, variant, function or import alias (F3,
    /// Section 5.8). The plan comes from the resolved use index; the result is
    /// grouped by file and every edit is exact or the request is refused.
    pub fn rename(
        &self,
        path: &Path,
        position: Position,
        new_name: &str,
    ) -> Result<RenameEdits, RenameError> {
        if self.read_only_input(path) {
            return Err(RenameError::NoSource);
        }
        if !self.coherent {
            return Err(RenameError::NoDefinition);
        }
        let frontend = self.frontend.as_ref().ok_or(RenameError::NoDefinition)?;
        let src = self
            .query_source(frontend, path)
            .ok_or(RenameError::NoDefinition)?;
        let file = frontend
            .sources
            .try_file(src)
            .ok_or(RenameError::NoDefinition)?;
        let byte = byte_of(file, position);
        let plan = frontend
            .rename_plan(src, byte, new_name)
            .map_err(RenameError::from)?;
        let mut edits = Vec::with_capacity(plan.files.len());
        for planned in plan.files {
            let src = frontend
                .source_id(&planned.path)
                .ok_or(RenameError::NoSource)?;
            let source = frontend
                .sources
                .try_file(src)
                .ok_or(RenameError::NoSource)?;
            let file_edits = planned
                .edits
                .into_iter()
                .map(|edit| TextEdit {
                    range: range_of(source, edit.span),
                    new_text: edit.text,
                })
                .collect();
            edits.push((planned.path, file_edits));
        }
        Ok(edits)
    }

    /// The identifier a rename would edit at `position` (Section 5.8.7). The
    /// same resolution as `rename`; no new name is involved.
    pub fn prepare_rename(
        &self,
        path: &Path,
        position: Position,
    ) -> Result<PrepareRename, RenameError> {
        if self.read_only_input(path) {
            return Err(RenameError::NoSource);
        }
        if !self.coherent {
            return Err(RenameError::NoDefinition);
        }
        let frontend = self.frontend.as_ref().ok_or(RenameError::NoDefinition)?;
        let src = self
            .query_source(frontend, path)
            .ok_or(RenameError::NoDefinition)?;
        let file = frontend
            .sources
            .try_file(src)
            .ok_or(RenameError::NoDefinition)?;
        let byte = byte_of(file, position);
        let target = frontend
            .prepare_rename(src, byte)
            .map_err(RenameError::from)?;
        let source = frontend
            .sources
            .try_file(target.span.src)
            .ok_or(RenameError::NoSource)?;
        Ok(PrepareRename {
            range: range_of(source, target.span),
            placeholder: target.name,
        })
    }
}

impl Session {
    /// The quick fixes whose triggering diagnostic intersects `range`
    /// (Section 5.15). The server's own diagnostics decide; the client's
    /// `context.diagnostics` never reaches this query.
    pub fn code_actions(&self, path: &Path, range: Range) -> Vec<CodeActionCandidate> {
        if self.read_only_input(path) {
            return Vec::new();
        }
        let frontend = match (&self.current, &self.frontend) {
            (Some(current), _) => current,
            (None, Some(frontend)) => frontend,
            (None, None) => return Vec::new(),
        };
        let Some(src) = self.query_source(frontend, path) else {
            return Vec::new();
        };
        let Some(file) = frontend.sources.try_file(src) else {
            return Vec::new();
        };
        let lo = byte_of(file, range.start);
        let hi = byte_of(file, range.end);
        let (lo, hi) = if lo <= hi { (lo, hi) } else { (hi, lo) };
        let fallback = normalize_path(path);
        let mut actions = Vec::new();
        for diagnostic in &self.diagnostics {
            if !matches!(
                diagnostic.code.as_str(),
                "E0201" | "W1101" | "E4614" | "W0302" | "W3201" | "E4305"
            ) {
                continue;
            }
            let (_, published) = convert_diagnostic(frontend, diagnostic, &fallback);
            for label in &diagnostic.labels {
                if !label.primary || label.span.src != src || !intersects(label.span, lo, hi) {
                    continue;
                }
                for candidate in frontend.code_actions(src, label.span.lo.0, diagnostic, label.span)
                {
                    if let Some(action) = protocol_action(frontend, &published, candidate) {
                        actions.push(action);
                    }
                }
            }
        }
        let mut seen = std::collections::HashSet::new();
        if self.coherent {
            for (title, start, end, new_text) in frontend.rewrites(src, lo, hi) {
                actions.push(CodeActionCandidate {
                    title: title.into(),
                    preferred: false,
                    diagnostic: None,
                    files: vec![(
                        fallback.clone(),
                        vec![TextEdit {
                            range: byte_range(file, (start, end)),
                            new_text,
                        }],
                    )],
                });
            }
        }
        actions.retain(|action| {
            let mut key = action.title.clone();
            for (path, edits) in &action.files {
                key.push('\u{0}');
                key.push_str(&path.to_string_lossy());
                for edit in edits {
                    key.push('\u{0}');
                    key.push_str(&format!(
                        "{}:{}:{}:{}",
                        edit.range.start.line,
                        edit.range.start.character,
                        edit.range.end.line,
                        edit.range.end.character
                    ));
                    key.push_str(&edit.new_text);
                }
            }
            seen.insert(key)
        });
        actions
    }
}

impl From<analysis::RenameRefusal> for RenameError {
    fn from(refusal: analysis::RenameRefusal) -> RenameError {
        match refusal {
            analysis::RenameRefusal::NoDefinition => RenameError::NoDefinition,
            analysis::RenameRefusal::Unsupported(kind) => RenameError::Unsupported(kind),
            analysis::RenameRefusal::InvalidName(reason) => RenameError::InvalidName(reason),
            analysis::RenameRefusal::OutsideRootPackage => RenameError::OutsideRootPackage,
            analysis::RenameRefusal::NoSource => RenameError::NoSource,
            analysis::RenameRefusal::Inexact => RenameError::Inexact,
        }
    }
}

fn severity(level: Level) -> Severity {
    match level {
        Level::Error => Severity::Error,
        Level::Warning => Severity::Warning,
        Level::Note => Severity::Information,
        Level::PerfNote => Severity::Hint,
    }
}

fn diagnostics_by_file(
    frontend: &Frontend,
    diagnostics: &[CompilerDiagnostic],
    input: &Path,
) -> BTreeMap<PathBuf, Vec<Diagnostic>> {
    let mut files: BTreeMap<PathBuf, Vec<Diagnostic>> = BTreeMap::new();
    let fallback = normalize_path(input);
    for diagnostic in diagnostics {
        let (path, converted) = convert_diagnostic(frontend, diagnostic, &fallback);
        files.entry(path).or_default().push(converted);
    }
    files
}

fn convert_diagnostic(
    frontend: &Frontend,
    diagnostic: &CompilerDiagnostic,
    fallback: &std::path::Path,
) -> (std::path::PathBuf, Diagnostic) {
    let anchor = diagnostic
        .anchor()
        .and_then(|span| real_location(frontend, span));
    let (path, range) = anchor
        .map(|location| (location.path, location.range))
        .unwrap_or_else(|| (fallback.to_path_buf(), Range::zero()));
    let mut message = diagnostic.message.clone();
    let related = related_entries(frontend, diagnostic, &mut message);
    let code = diagnostic.code.clone();
    let code_description = diag::explain::explanation(&code)
        .map(|entry| format!("typednative-doc:/diagnostics/{}", entry.code));
    (
        path,
        Diagnostic {
            range,
            severity: severity(diagnostic.level),
            code,
            code_description,
            message,
            source: "typednative".to_string(),
            related,
            unnecessary: diagnostic.code == "W0302",
            deprecated: diagnostic.code == "W3202",
        },
    )
}

fn protocol_action(
    frontend: &Frontend,
    diagnostic: &Diagnostic,
    candidate: AnalysisAction,
) -> Option<CodeActionCandidate> {
    let mut files: BTreeMap<PathBuf, Vec<TextEdit>> = BTreeMap::new();
    for edit in candidate.edits {
        let file = frontend.sources.try_file(edit.span.src)?;
        let path = real_path(file)?;
        files.entry(path).or_default().push(TextEdit {
            range: range_of(file, edit.span),
            new_text: edit.new_text,
        });
    }
    if files.is_empty() {
        return None;
    }
    Some(CodeActionCandidate {
        title: candidate.title,
        files: files.into_iter().collect(),
        preferred: candidate.preferred,
        diagnostic: Some(diagnostic.clone()),
    })
}

/// Whether a diagnostic span intersects `[lo, hi]`; an empty query range is
/// the cursor position.
fn intersects(span: Span, lo: u32, hi: u32) -> bool {
    if lo == hi {
        span.lo.0 <= lo && lo < span.hi.0
    } else {
        span.lo.0 <= hi && lo < span.hi.0
    }
}

/// The related-information entries of `diagnostic` and the child notes without a
/// source span, which are appended to `message` (P56.5.5.2).
///
/// A secondary label carries its own label text. A child note carries its
/// compiler text (`note[N0000]: ...`, `performance note[P1900]: ...`) so an
/// editor shows the same explanation the command-line renderer does. A note
/// whose span names no real file (the synthetic standard library) has no place
/// in the client and is appended to the main message instead.
fn related_entries(
    frontend: &Frontend,
    diagnostic: &CompilerDiagnostic,
    message: &mut String,
) -> Vec<Related> {
    let mut related = Vec::new();
    push_secondary_labels(frontend, diagnostic, &mut related);
    for child in &diagnostic.children {
        push_child(frontend, child, &mut related, message);
    }
    related
}

fn push_secondary_labels(
    frontend: &Frontend,
    diagnostic: &CompilerDiagnostic,
    related: &mut Vec<Related>,
) {
    for label in &diagnostic.labels {
        if label.primary {
            continue;
        }
        if let Some(location) = real_location(frontend, label.span) {
            related.push(Related {
                location,
                message: label.text.clone().unwrap_or_default(),
            });
        }
    }
}

fn push_child(
    frontend: &Frontend,
    child: &CompilerDiagnostic,
    related: &mut Vec<Related>,
    message: &mut String,
) {
    let text = format!(
        "{}[{}]: {}",
        child.level.human_prefix(),
        child.code,
        child.message
    );
    if let Some(location) = child
        .anchor()
        .and_then(|span| real_location(frontend, span))
    {
        related.push(Related {
            location,
            message: text,
        });
    } else {
        if !message.is_empty() {
            message.push('\n');
        }
        message.push_str(&text);
    }
    push_secondary_labels(frontend, child, related);
    for grandchild in &child.children {
        push_child(frontend, grandchild, related, message);
    }
}

/// A diagnostic anchor in a real file. A synthetic source (<stdlib:...>) and a
/// generated source have no file path, so diagnostics keep the previous fallback
/// (`Range::zero` at the input) instead of inventing a virtual URI.
fn real_location(frontend: &Frontend, span: Span) -> Option<Location> {
    let file = frontend.sources.try_file(span.src)?;
    let path = real_path(file)?;
    Some(Location {
        path,
        uri: None,
        range: range_of(file, span),
    })
}

/// The identifier or number token containing `byte` in a buffer that has no
/// front end, used by the lexical selection-range fallback.
fn lexical_word_span(text: &str, byte: u32) -> Option<(u32, u32)> {
    let position = byte as usize;
    let bytes = text.as_bytes();
    if position >= bytes.len() {
        return None;
    }
    let is_word = |byte: u8| byte == b'_' || byte.is_ascii_alphanumeric();
    if !is_word(bytes[position]) {
        return None;
    }
    let mut lo = position;
    while lo > 0 && is_word(bytes[lo - 1]) {
        lo -= 1;
    }
    let mut hi = position + 1;
    while hi < bytes.len() && is_word(bytes[hi]) {
        hi += 1;
    }
    Some((lo as u32, hi as u32))
}

fn type_hierarchy_item(
    session: &Session,
    frontend: &Frontend,
    entry: analysis::TypeHierarchyEntry,
) -> Option<TypeHierarchyItem> {
    let location = session.navigation_location(frontend, entry.name_span)?;
    let file = frontend.sources.try_file(entry.name_span.src)?;
    Some(TypeHierarchyItem {
        name: entry.name,
        kind: entry.kind,
        detail: entry.detail,
        location: Location {
            path: location.path,
            uri: location.uri,
            range: range_of(file, entry.span),
        },
        selection: range_of(file, entry.name_span),
        data: format!(
            "tn:{}:{}:{}",
            session.navigation_origin, session.generation, entry.data
        ),
    })
}

fn selection_chain(frontend: &Frontend, src: SourceId, byte: u32) -> SelectionRange {
    let ranges = frontend.selection_ranges(src, byte);
    let Some(file) = frontend.sources.try_file(src) else {
        return SelectionRange::default();
    };
    let mut chain: Option<SelectionRange> = None;
    for span in ranges.into_iter().rev() {
        chain = Some(SelectionRange {
            range: range_of(file, span),
            parent: chain.map(Box::new),
        });
    }
    chain.unwrap_or_default()
}

/// Every `.tn` file under the workspace roots, normalized and sorted. A root
/// that is itself a file contributes that file (Phase 56 rev 50).
fn workspace_sources(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut sources = BTreeSet::new();
    let mut visited = HashSet::new();
    for root in roots {
        if root.is_file() {
            if is_tn_path(root) {
                sources.insert(normalize_path(root));
            }
            continue;
        }
        collect_tn_sources(root, &mut sources, &mut visited);
    }
    sources.into_iter().collect()
}

fn collect_tn_sources(dir: &Path, sources: &mut BTreeSet<PathBuf>, visited: &mut HashSet<PathBuf>) {
    let Ok(canonical) = std::fs::canonicalize(dir) else {
        return;
    };
    if !visited.insert(canonical) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        let path = entry.path();
        if file_type.is_dir() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if matches!(
                name.as_ref(),
                "node_modules" | "target" | ".git" | ".tn-generated" | ".vscode-test"
            ) {
                continue;
            }
            collect_tn_sources(&path, sources, visited);
        } else if file_type.is_file() && is_tn_path(&path) {
            sources.insert(normalize_path(&path));
        }
    }
}

fn is_tn_path(path: &Path) -> bool {
    path.extension().and_then(|extension| extension.to_str()) == Some("tn")
}

fn path_is_under(path: &Path, roots: &[PathBuf]) -> bool {
    roots.iter().any(|root| {
        if root.is_file() {
            path == root
        } else {
            path.starts_with(root)
        }
    })
}

fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        return (*message).to_string();
    }
    if let Some(message) = payload.downcast_ref::<String>() {
        return message.clone();
    }
    "analysis panicked".to_string()
}

fn real_path(file: &SourceFile) -> Option<PathBuf> {
    let name = file.name();
    if name.starts_with('<') {
        return None;
    }
    let path = Path::new(name);
    if path
        .components()
        .any(|component| component.as_os_str() == ".tn-generated")
    {
        return None;
    }
    path.is_absolute().then(|| normalize_path(path))
}

fn range_of(file: &SourceFile, span: Span) -> Range {
    Range {
        start: position_of(file, span.lo),
        end: position_of(file, span.hi),
    }
}

fn byte_range(file: &SourceFile, (lo, hi): (u32, u32)) -> Range {
    Range {
        start: position_of(file, BytePos(lo)),
        end: position_of(file, BytePos(hi)),
    }
}

fn completion_candidate(
    file: &SourceFile,
    candidate: analysis::CompletionCandidate,
) -> CompletionCandidate {
    CompletionCandidate {
        label: candidate.name,
        kind: candidate.kind,
        detail: candidate.detail,
        range: byte_range(file, candidate.range),
        insert_text: candidate.insert_text,
        additional_edits: candidate
            .additional_edits
            .into_iter()
            .map(|(lo, hi, new_text)| TextEdit {
                range: byte_range(file, (lo, hi)),
                new_text,
            })
            .collect(),
        documentation: candidate.documentation,
    }
}

fn call_item(
    session: &Session,
    frontend: &Frontend,
    entry: analysis::CallHierarchyEntry,
) -> Option<CallHierarchyItem> {
    let file = frontend.sources.try_file(entry.range.src)?;
    let location = session.navigation_location(frontend, entry.selection)?;
    frontend.navigation_span(entry.range)?;
    Some(CallHierarchyItem {
        name: entry.name,
        kind: entry.kind,
        detail: entry.detail,
        path: location.path,
        uri: location.uri,
        range: range_of(file, entry.range),
        selection: range_of(file, entry.selection),
        data: format!(
            "tn:{}:{}:{}",
            session.navigation_origin, session.generation, entry.data
        ),
    })
}

fn convert_symbols(
    symbols: Vec<analysis::DocumentSymbol>,
    file: &SourceFile,
) -> Vec<DocumentSymbol> {
    symbols
        .into_iter()
        .map(|symbol| DocumentSymbol {
            name: symbol.name,
            detail: symbol.detail,
            kind: symbol.kind,
            range: range_of(file, symbol.range),
            selection: range_of(file, symbol.selection),
            children: convert_symbols(symbol.children, file),
        })
        .collect()
}

fn split_semantic_token(
    file: &SourceFile,
    span: Span,
    kind: analysis::SemanticKind,
    modifiers: u32,
    out: &mut Vec<SemanticToken>,
) {
    if span.is_empty() {
        return;
    }
    let start_line = file.line_col(span.lo).line;
    let end_line = file.line_col(BytePos(span.hi.0.saturating_sub(1))).line;
    for line in start_line..=end_line {
        let line_start = file.line_start(line).0;
        let line_end = line_start + file.line_text(line).len() as u32;
        let lo = if line == start_line {
            span.lo.0
        } else {
            line_start
        };
        let hi = if line == end_line {
            span.hi.0
        } else {
            line_end
        };
        if hi > lo {
            out.push(SemanticToken {
                range: Range {
                    start: position_of(file, BytePos(lo)),
                    end: position_of(file, BytePos(hi)),
                },
                kind,
                modifiers,
            });
        }
    }
}

/// The byte start of each `\n`-split line.
fn line_starts(lines: &[&str]) -> Vec<usize> {
    let mut starts = Vec::with_capacity(lines.len());
    let mut offset = 0usize;
    for line in lines {
        starts.push(offset);
        offset += line.len() + 1;
    }
    starts
}

/// A line-level diff: each tuple is a changed block
/// `(original_start, original_end, formatted_start, formatted_end)`, with line
/// indices into the two `\n`-split arrays. Unchanged lines are kept in place.
/// One line hunk for a very large file: the common prefix and suffix are kept
/// and the middle is replaced whole (Phase 56 rev 39). The result is coarser
/// than [`line_hunks`] but correct and linear.
fn coarse_line_hunks(original: &[&str], formatted: &[&str]) -> Vec<(usize, usize, usize, usize)> {
    let prefix = original
        .iter()
        .zip(formatted)
        .take_while(|(left, right)| left == right)
        .count();
    let mut suffix = 0;
    while suffix < original.len().saturating_sub(prefix)
        && suffix < formatted.len().saturating_sub(prefix)
        && original[original.len() - 1 - suffix] == formatted[formatted.len() - 1 - suffix]
    {
        suffix += 1;
    }
    if prefix == original.len() && prefix == formatted.len() {
        return Vec::new();
    }
    vec![(
        prefix,
        original.len() - suffix,
        prefix,
        formatted.len() - suffix,
    )]
}

fn line_hunks(original: &[&str], formatted: &[&str]) -> Vec<(usize, usize, usize, usize)> {
    let n = original.len();
    let m = formatted.len();
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if original[i] == formatted[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let mut hunks = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < n || j < m {
        if i < n && j < m && original[i] == formatted[j] {
            i += 1;
            j += 1;
            continue;
        }
        let start_i = i;
        let start_j = j;
        while i < n || j < m {
            if i < n && j < m && original[i] == formatted[j] {
                break;
            }
            if j < m && (i == n || dp[i][j + 1] >= dp[i + 1][j]) {
                j += 1;
            } else {
                i += 1;
            }
        }
        hunks.push((start_i, i, start_j, j));
    }
    hunks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semantic_tokens_are_cached_per_generation() {
        let scratch = test_support::scratch::Scratch::new("lsp-token-cache");
        let path = scratch.path().join("main.tn");
        std::fs::write(&path, "struct Point { x: i32 }\n").unwrap();
        let mut session = Session::new(AnalysisOptions::default());
        session.set_input(&path);
        session
            .analyze_frontend(1, &Overlay::default())
            .expect("front end");
        let first = session.semantic_tokens_in(&path, None);
        let second = session.semantic_tokens_in(&path, None);
        assert_eq!(first, second);
        assert_eq!(session.semantic_cache_hits, 1);

        let mut overlay = Overlay::default();
        overlay.set(&path, "struct Point { x: i32, y: i32 }\n");
        session
            .analyze_frontend(2, &overlay)
            .expect("second front end");
        let third = session.semantic_tokens_in(&path, None);
        assert_ne!(first, third);
        assert_eq!(session.semantic_cache_hits, 1, "a new generation misses");

        let range = Range {
            start: Position {
                line: 0,
                character: 0,
            },
            end: Position {
                line: 0,
                character: 10,
            },
        };
        let ranged = session.semantic_tokens_in(&path, Some(range));
        assert!(!ranged.is_empty());
        assert!(ranged
            .iter()
            .all(|token| token.range.start < range.end && token.range.end > range.start));
        assert_eq!(
            session.semantic_cache_hits, 2,
            "the range reuses the full list"
        );
    }

    #[test]
    fn a_generated_file_is_not_a_user_source() {
        let mut sources = analysis::SourceMap::new();
        let scratch = test_support::scratch::Scratch::new("lsp-generated-path");
        let generated = scratch.path().join(".tn-generated/out.tn");
        let source = scratch.path().join("src/main.tn");
        let generated = sources.add(generated.to_string_lossy(), "");
        assert!(real_path(sources.file(generated)).is_none());
        let source = sources.add(source.to_string_lossy(), "");
        assert!(real_path(sources.file(source)).is_some());
    }
}

#[cfg(test)]
mod diff_tests {
    use super::coarse_line_hunks;

    #[test]
    fn a_large_file_gets_one_middle_hunk() {
        let original_owned: Vec<String> = (0..2500).map(|index| format!("line {index}")).collect();
        let original: Vec<&str> = original_owned.iter().map(String::as_str).collect();
        let mut formatted_owned = original_owned.clone();
        formatted_owned[1200] = "changed".to_string();
        let formatted: Vec<&str> = formatted_owned.iter().map(String::as_str).collect();
        assert_eq!(
            coarse_line_hunks(&original, &formatted),
            vec![(1200, 1201, 1200, 1201)]
        );
        assert!(coarse_line_hunks(&original, &original).is_empty());
    }
}

#[cfg(test)]
mod explain_tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn a_written_code_gets_a_virtual_document_link() {
        let frontend = Frontend {
            sources: analysis::SourceMap::new(),
            diagnostics: Vec::new(),
            options: AnalysisOptions::default(),
            data: None,
            actions: None,
        };
        let span = Span {
            src: SourceId(0),
            lo: BytePos(0),
            hi: BytePos(0),
        };
        let diagnostic = CompilerDiagnostic::error("E0301", "mismatch").with_primary(span, "here");
        let (_, converted) = convert_diagnostic(&frontend, &diagnostic, Path::new("main.tn"));
        assert_eq!(
            converted.code_description.as_deref(),
            Some("typednative-doc:/diagnostics/E0301")
        );

        let unknown = CompilerDiagnostic::error("E9999", "unknown").with_primary(span, "here");
        let (_, converted) = convert_diagnostic(&frontend, &unknown, Path::new("main.tn"));
        assert!(converted.code_description.is_none());
    }
}

fn is_readonly_path(path: &Path) -> bool {
    path.components()
        .any(|component| component.as_os_str() == ".tn-generated")
        || path.to_str().is_some_and(|path| {
            path.starts_with("typednative-generated:") || path.starts_with("typednative-stdlib:")
        })
}
