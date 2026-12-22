//! Front-end analysis: package resolution, parsing, module discovery,
//! resolution and the type check (LSP F0b).
//!
//! This is the compiler-side sequence `tn check` runs before HIR. It never
//! executes a build action, emits code or links. `import c` and generated
//! namespace roots are the next F0b slice; an ordinary module/package import is
//! resolved here.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ast::Crate;
use build::target_facts::TargetFacts;
use build::{actions, buildgraph, buildtn, cbuild, roots};
use diag::{Diagnostic, Handler, Level};
use parser::ParseFeatures;
use resolve::loader::{Discovery, FsModuleLoader, LoadedSource, ModuleLoader, ParseCache};
use resolve::{DefTable, Resolution};
use span::{SourceId, SourceMap};
use ty::tables::CheckResult;
use ty::uses::UseIndex;

use crate::options::AnalysisOptions;
use crate::overlay::Overlay;
use crate::type_cache::{shared_type_cache, type_key, CachedType, SharedTypeCache};

/// A parse cache shared by the analyses of one editor session (Phase 56
/// rev 60). Clones of a [`Project`] share it.
pub type SharedParseCache = Arc<Mutex<ParseCache>>;

/// A fresh, empty parse cache.
pub fn shared_parse_cache() -> SharedParseCache {
    Arc::new(Mutex::new(ParseCache::new()))
}

/// The declaration fingerprint of every discovered module, sorted by source
/// name (Phase 56 rev 70). `None` when the AST list and module graph do not
/// line up, which disables per-module reuse for this analysis.
fn module_declaration_hashes(discovery: &Discovery, sm: &SourceMap) -> Option<Vec<(String, u64)>> {
    if discovery.asts.len() != discovery.graph.modules.len() {
        return None;
    }
    let mut hashes = Vec::with_capacity(discovery.asts.len());
    for (module, ast) in discovery.graph.modules.iter().zip(&discovery.asts) {
        let file = sm.file(module.source);
        hashes.push((
            file.name().to_string(),
            crate::declaration::declaration_hash(ast, module.source, file.text()),
        ));
    }
    hashes.sort_by(|left, right| left.0.cmp(&right.0));
    Some(hashes)
}

/// The `SourceId`s whose text differs from the retained compilation.
fn changed_sources(
    cached: &CachedType,
    current: &[(SourceId, String, u64)],
) -> Option<HashSet<SourceId>> {
    let mut changed = HashSet::new();
    for (name, cached_hash) in &cached.key.sources {
        let (source, _, hash) = current
            .iter()
            .find(|(_, current_name, _)| current_name == name)?;
        if hash != cached_hash {
            changed.insert(*source);
        }
    }
    Some(changed)
}

#[derive(Default)]
struct Edit {
    body_only: bool,
    replay: Option<HashSet<SourceId>>,
}
/// One compilation lineage. Re-run discovery before looking up a semantic
/// result so changed imports and package configuration are always observed.
pub struct BuildCache {
    parsed: SharedParseCache,
    checked: SharedTypeCache,
    last: Option<(crate::type_cache::TypeKey, Arc<crate::Semantic>)>,
    pub semantic_hits: u64,
    pub body_hits: u64,
    pub replayed: HashSet<String>,
    snapshot: crate::semantic::Snapshot,
}

impl Default for BuildCache {
    fn default() -> Self {
        Self {
            parsed: shared_parse_cache(),
            checked: crate::type_cache::TypeCache::daemon(),
            last: None,
            semantic_hits: 0,
            body_hits: 0,
            replayed: Default::default(),
            snapshot: Default::default(),
        }
    }
}

impl BuildCache {
    /// Reused loan signatures (both phases), scope proofs and effect summaries.
    pub fn phase_hits(&self) -> (usize, usize, usize) {
        self.snapshot.phase_hits
    }

    pub fn analysis_hits(&self) -> usize {
        self.snapshot.hits
    }
    pub fn stats(&self) -> (crate::ParseCacheStats, crate::TypeCacheStats) {
        (
            self.parsed
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .stats(),
            self.checked
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .stats(),
        )
    }

    pub fn analyze(
        &mut self,
        input: &Path,
        options: AnalysisOptions,
        overlay: &Overlay,
    ) -> Result<Arc<crate::Semantic>, crate::AnalysisPanic> {
        let project =
            Project::with_caches(input, options, self.parsed.clone(), self.checked.clone());
        crate::run_catching(|| {
            let mut key = None;
            self.replayed.clear();
            self.snapshot.hits = 0;
            self.snapshot.phase_hits = (0, 0, 0);
            let previous = self.last.as_ref();
            let mut dirty = Edit::default();
            let Some(frontend) = project.analyze_with_key(overlay, &mut key, previous, &mut dirty)
            else {
                self.semantic_hits += 1;
                return self
                    .last
                    .as_ref()
                    .expect("matching semantic entry")
                    .1
                    .clone();
            };

            let old = self.last.take();
            if !dirty.body_only {
                self.snapshot = Default::default();
            }
            let raw = self.snapshot.raw.take();
            let cached = dirty.replay.and_then(|dirty| {
                let mut old = Arc::try_unwrap(old?.1).ok()?;
                let replay = crate::invalidation::replayable(&old, &frontend, &dirty);
                let hir = old.hir.take()?;
                let mut prior = raw?;

                let owners: HashSet<_> = hir.closures.iter().map(|c| c.owner).collect();
                let valid = |id| !owners.contains(&id) && replay.contains(&id);
                let functions = hir
                    .functions
                    .into_iter()
                    .filter(|f| valid(f.def))
                    .map(|f| (f.def, f))
                    .collect();
                prior.bodies.retain(|b| valid(b.owner));
                self.replayed
                    .extend(prior.bodies.iter().map(|b| b.name.clone()));
                self.body_hits += prior.bodies.len() as u64;
                Some((functions, prior))
            });
            // A cancelled or shared generation cannot supply replay proofs.
            if cached.is_none() {
                self.snapshot = Default::default();
            }
            let result = Arc::new(crate::semantic::analyze_cached(
                frontend,
                cached,
                Some(&mut self.snapshot),
            ));
            if result.mir.is_some() && !result.has_errors() && !diag::cancel::is_cancelled() {
                self.last = key.map(|k| (k, result.clone()));
            } else {
                self.snapshot = Default::default();
            }
            result
        })
    }
}

/// A compiler project: the root input and its options.
#[derive(Clone, Debug)]
pub struct Project {
    input: PathBuf,
    options: AnalysisOptions,
    /// A virtual input (an untitled editor buffer) gets a synthetic package
    /// rooted at its directory and never inherits a manifest found above it.
    virtual_input: bool,
    /// Complete source/metadata snapshot; never fall back to host files.
    snapshot_input: bool,
    /// The persistent parse cache shared by the session's analyses.
    cache: SharedParseCache,
    /// The persistent type-result cache (Phase 56 rev 63).
    type_cache: SharedTypeCache,
    /// The names of the trusted declarations, recorded when `stop_after_resolution` ended the
    /// analysis early.
    resolved_trusted: std::sync::Arc<std::sync::Mutex<Option<Vec<String>>>>,
}

impl Project {
    pub fn new(input: impl Into<PathBuf>, options: AnalysisOptions) -> Project {
        Project::with_caches(
            input,
            options,
            crate::shared_parse_cache(),
            shared_type_cache(),
        )
    }

    /// A project with explicit parse and type caches, shared across
    /// generations.
    pub fn with_caches(
        input: impl Into<PathBuf>,
        options: AnalysisOptions,
        cache: SharedParseCache,
        type_cache: SharedTypeCache,
    ) -> Project {
        Project {
            input: input.into(),
            options,
            virtual_input: false,
            snapshot_input: false,
            cache,
            type_cache,
            resolved_trusted: std::sync::Arc::new(std::sync::Mutex::new(None)),
        }
    }

    /// A remote project whose complete sources and metadata come from Overlay.
    /// Untitled buffers must continue to use `new_virtual`.
    pub fn new_snapshot(input: impl Into<PathBuf>, options: AnalysisOptions) -> Project {
        Self::with_snapshot_caches(
            input,
            options,
            crate::shared_parse_cache(),
            shared_type_cache(),
        )
    }

    /// Snapshot analysis with session caches. Merge all relevant remote package
    /// baselines and open buffers before passing the Overlay to analysis.
    pub fn with_snapshot_caches(
        input: impl Into<PathBuf>,
        options: AnalysisOptions,
        cache: SharedParseCache,
        type_cache: SharedTypeCache,
    ) -> Project {
        let mut project = Self::with_caches(input, options, cache, type_cache);
        project.input = pkg::fs::lexical_path(&project.input);
        project.snapshot_input = true;
        project
    }

    /// The names of the trusted declarations of the last analysis that stopped after resolution
    /// (`AnalysisOptions::stop_after_resolution`), in declaration order.
    pub fn resolved_trusted(&self) -> Option<Vec<String>> {
        self.resolved_trusted
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    /// A project with an explicit parse cache and a fresh type cache.
    pub fn with_cache(
        input: impl Into<PathBuf>,
        options: AnalysisOptions,
        cache: SharedParseCache,
    ) -> Project {
        Project::with_caches(input, options, cache, shared_type_cache())
    }

    /// A project whose input has no file of its own (an `untitled:` editor
    /// buffer): the overlay supplies the text and the package is synthetic.
    pub fn new_virtual(input: impl Into<PathBuf>, options: AnalysisOptions) -> Project {
        Project::with_virtual_caches(
            input,
            options,
            crate::shared_parse_cache(),
            shared_type_cache(),
        )
    }

    /// A virtual project with explicit parse and type caches.
    pub fn with_virtual_caches(
        input: impl Into<PathBuf>,
        options: AnalysisOptions,
        cache: SharedParseCache,
        type_cache: SharedTypeCache,
    ) -> Project {
        Project {
            input: input.into(),
            options,
            virtual_input: true,
            snapshot_input: false,
            cache,
            type_cache,
            resolved_trusted: std::sync::Arc::new(std::sync::Mutex::new(None)),
        }
    }

    /// A virtual project with an explicit parse cache and a fresh type cache.
    pub fn with_virtual_cache(
        input: impl Into<PathBuf>,
        options: AnalysisOptions,
        cache: SharedParseCache,
    ) -> Project {
        Project::with_virtual_caches(input, options, cache, shared_type_cache())
    }

    /// The parse-cache counters, for tests and the session's diagnostics.
    pub fn parse_cache_stats(&self) -> resolve::loader::ParseCacheStats {
        self.cache
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .stats()
    }

    /// The type-cache counters (Phase 56 rev 63).
    pub fn type_cache_stats(&self) -> crate::TypeCacheStats {
        self.type_cache
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .stats()
    }

    pub fn input(&self) -> &Path {
        &self.input
    }

    pub fn options(&self) -> &AnalysisOptions {
        &self.options
    }

    /// Runs the front end. It always returns the diagnostics it produced; the
    /// query data is present only when parsing, discovery, resolution and the
    /// type check reached a coherent state.
    pub fn analyze_frontend(&self, overlay: &Overlay) -> Frontend {
        self.analyze_with_key(overlay, &mut None, None, &mut Edit::default())
            .expect("no previous build supplied")
    }

    fn analyze_with_key(
        &self,
        overlay: &Overlay,
        key: &mut Option<crate::type_cache::TypeKey>,
        previous: Option<&(crate::type_cache::TypeKey, Arc<crate::Semantic>)>,
        dirty: &mut Edit,
    ) -> Option<Frontend> {
        let prior = previous;
        let previous = prior.map(|p| &p.0);
        let root_name = self.input.to_string_lossy().into_owned();
        let snapshot = self.snapshot_input.then(|| {
            pkg::fs::Snapshot::with_directories(
                overlay
                    .iter()
                    .map(|(path, text)| (path.to_path_buf(), text.as_bytes().to_vec())),
                overlay.directories().map(Path::to_path_buf),
            )
        });
        let snapshot_fs = snapshot.as_ref().map(|fs| fs as &dyn pkg::fs::FileSystem);
        // Phase 56 rev 60: the source table comes from the persistent parse
        // cache, so an unchanged file keeps its SourceId and a cached AST's
        // spans stay valid. A changed file keeps its id and is reparsed.
        let mut sm = self
            .cache
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .source_map();
        let root_text = match snapshot_fs {
            Some(fs) => fs.read_to_string(&self.input),
            None => match overlay.get(&self.input) {
                Some(text) => Ok(text.to_string()),
                None => std::fs::read_to_string(&self.input),
            },
        };
        let text = match root_text {
            Ok(text) => text,
            Err(error) => {
                let handler = Handler::new();
                handler.emit(
                    Diagnostic::error(
                        "E4401",
                        format!("cannot read `{}`: {error}", self.input.display()),
                    )
                    .unlocated(),
                );
                return Some(Frontend {
                    sources: sm,
                    diagnostics: handler.diagnostics(),
                    options: self.options.clone(),
                    data: None,
                    actions: None,
                });
            }
        };
        let text = match self.options.text_filter {
            Some(filter) => filter(&text),
            None => text,
        };
        let (src, _) = sm.intern(&root_name, text);
        self.cache
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .set_source_map(sm.clone());
        let handler = Handler::new();
        if diag::cancel::is_cancelled() {
            return Some(Frontend {
                sources: sm,
                diagnostics: Vec::new(),
                options: self.options.clone(),
                data: None,
                actions: None,
            });
        }

        let mut package_resolution = if let Some(fs) = snapshot_fs {
            pkg::resolve_with_fs(&mut sm, &root_name, self.options.locked, fs)
        } else if self.virtual_input {
            pkg::resolve_synthetic(&root_name)
        } else {
            pkg::resolve(&mut sm, &root_name, self.options.locked)
        };
        for diagnostic in std::mem::take(&mut package_resolution.diagnostics) {
            handler.emit(diagnostic);
        }
        if handler.error_count() > 0 {
            return Some(self.frontend_without_data(sm, handler));
        }
        let root_semantics = package_resolution
            .graph
            .get(package_resolution.graph.root())
            .metadata
            .semantics;
        let no_gc_mode = self.options.no_gc || root_semantics.no_gc;
        let features = ParseFeatures {
            partial_moves: self.options.partial_moves || root_semantics.partial_moves,
        };
        let (parsed_ast, parse_errors) = {
            let mut cache = self.cache.lock().unwrap_or_else(|error| error.into_inner());
            let parsed = cache.parse(&mut sm, src, features);
            cache.set_source_map(sm.clone());
            parsed
        };
        for diagnostic in parse_errors {
            handler.emit(diagnostic);
        }
        if handler.error_count() > 0 {
            return Some(self.frontend_without_data(sm, handler));
        }
        let parse_high_water = self
            .cache
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .next_node();
        if diag::cancel::is_cancelled() {
            return Some(self.frontend_without_data(sm, handler));
        }

        let package_graph = &package_resolution.graph;
        let per_file = |path: &Path| -> Option<ParseFeatures> {
            if package_graph.is_synthetic() {
                return None;
            }
            let id = package_graph.package_for_path(path)?;
            let semantics = package_graph.get(id).metadata.semantics;
            Some(ParseFeatures {
                partial_moves: semantics.partial_moves,
            })
        };
        let mut local_generations;
        let mut shared_generations = self
            .options
            .generations
            .as_ref()
            .map(|state| state.lock().unwrap_or_else(|error| error.into_inner()));
        let generations: &mut build::GenerationState = match shared_generations.as_mut() {
            Some(guard) => guard,
            None => {
                local_generations = build::GenerationState::new();
                &mut local_generations
            }
        };
        let mut build_header_notes: Vec<String> = Vec::new();
        let (pre_discovery, inner) = {
            let mut cache = self.cache.lock().unwrap_or_else(|error| error.into_inner());
            prepare_discovery(
                package_graph,
                &mut sm,
                src,
                &root_name,
                features,
                &per_file,
                overlay,
                &self.options,
                &handler,
                &mut cache,
                generations,
                &mut build_header_notes,
                snapshot_fs,
            )
        };
        if handler.error_count() > 0 {
            return Some(self.frontend_without_data(sm, handler));
        }
        let mut loader = OverlayLoader {
            inner,
            overlay,
            text_filter: self.options.text_filter,
            snapshot_fs,
        };
        let mut discovery = match pre_discovery {
            Some(discovery) => discovery,
            None => {
                let mut cache = self.cache.lock().unwrap_or_else(|error| error.into_inner());
                resolve::loader::discover_with_semantics_and_cache(
                    &mut loader,
                    &mut sm,
                    src,
                    features,
                    &per_file,
                    Some(&mut cache),
                )
            }
        };
        self.cache
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .set_source_map(sm.clone());
        emit_discovery_diagnostics(&handler, std::mem::take(&mut discovery.diagnostics));
        if handler.error_count() > 0 {
            return Some(self.frontend_without_data(sm, handler));
        }

        // Phase 50 I1: package-aware layers and capability/target closure over
        // the discovered graph, before resolution.
        let layer_assignment = {
            let packages = package_layer_table(&sm, &discovery.graph, package_graph);
            resolve::layers::module_layers(&discovery.graph, &packages)
        };
        check_layer_graph(Some(&discovery.graph), Some(&layer_assignment), &handler);
        if handler.error_count() > 0 {
            return Some(self.frontend_without_data(sm, handler));
        }
        resolve::stdlib::check_capability_closure(
            &discovery.graph,
            &discovery.asts,
            &layer_assignment,
            &handler,
        );
        resolve::stdlib::check_target_availability(
            &discovery.graph,
            &layer_assignment,
            self.options.target_triple.as_deref(),
            &handler,
        );
        if handler.error_count() > 0 {
            return Some(self.frontend_without_data(sm, handler));
        }

        let multi_module = discovery.needs_modules || discovery.graph.len() > 1;
        let reachable_sources = {
            let graph = &discovery.graph;
            let mut sources: Vec<SourceId> =
                graph.modules.iter().map(|module| module.source).collect();
            if !sources.contains(&src) {
                sources.push(src);
            }
            sources
        };
        let source_identity: Vec<(SourceId, String, u64)> = reachable_sources
            .iter()
            .map(|source| {
                let file = sm.file(*source);
                (
                    *source,
                    file.name().to_string(),
                    crate::content_hash(file.text().as_bytes()),
                )
            })
            .collect();
        let parse_id = self
            .cache
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .id();
        let mut type_key = {
            let mut sources: Vec<(String, u64)> = source_identity
                .iter()
                .map(|(_, name, hash)| (name.clone(), *hash))
                .collect();
            sources.sort_by(|left, right| left.0.cmp(&right.0));
            type_key(
                &self.input,
                sources,
                &self.options,
                no_gc_mode,
                features.partial_moves,
                &package_resolution.graph,
            )
        };
        type_key.bindings = discovery
            .graph
            .by_path
            .iter()
            .map(|(path, id)| (path.to_string(), id.0, discovery.graph.get(*id).source.0))
            .collect();
        type_key.bindings.sort_unstable();
        // Discovery and capability checks run for every request. An exact
        // dependency match can reuse MIR before cloning the checked AST.
        if previous.is_some_and(|prev| prev.same_dependencies(&type_key))
            && !diag::cancel::is_cancelled()
        {
            return None;
        }
        *key = Some(type_key.clone());
        if let Some(cached) = self
            .type_cache
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .get(&type_key)
        {
            self.cache
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .set_source_map(sm.clone());
            return Some(Frontend {
                sources: sm,
                diagnostics: cached.diagnostics,
                options: self.options.clone(),
                data: cached.data,
                actions: None,
            });
        }
        let declaration_hashes = module_declaration_hashes(&discovery, &sm);
        let candidate = declaration_hashes.as_ref().and_then(|hashes| {
            self.type_cache
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .incremental_candidate(&type_key, hashes, parse_id)
        });
        let mut next_node = discovery.next_node;
        let (ast, flat_ast, resolved, module_graph) = if multi_module {
            let mut asts = std::mem::take(&mut discovery.asts);
            let main = discovery.graph.main().0 as usize;
            if let Some(root) = asts.get_mut(main) {
                next_node = resolve::inject_prelude_extension(root, &mut sm, next_node);
            }
            let mut expansion_errors = Vec::new();
            for krate in asts.iter_mut() {
                expansion_errors.extend(ty::expand_item_for_types(krate, &mut next_node));
            }
            for diagnostic in expansion_errors {
                handler.emit(diagnostic);
            }
            if handler.error_count() > 0 {
                return Some(self.frontend_without_data(sm, handler));
            }

            let mut graph = discovery.graph;
            let packages = pkg::graph::PackageIndex::from_graph(package_graph);
            let packages = resolve::modules::module_packages(&sm, &graph, &packages);
            if asts
                .iter()
                .any(|krate| has_item_blocks(krate) || has_derived_item_for_type(krate))
            {
                let mut probe_asts = asts.clone();
                let probe = resolve::resolve_modules_in_configured(
                    &graph,
                    &mut probe_asts,
                    &packages,
                    self.options.target_triple.as_deref(),
                );
                let mut diagnostics = Vec::new();
                for krate in asts.iter_mut() {
                    diagnostics.extend(ty::expand_item_blocks(
                        krate,
                        &probe.defs,
                        &probe.res,
                        self.options.deny_unknown_attrs,
                        self.options.native_simd_lanes,
                        self.options.target_triple.as_deref(),
                    ));
                }
                for krate in asts.iter_mut() {
                    diagnostics.extend(ty::expand_item_type_domains(
                        krate,
                        &probe.defs,
                        &probe.res,
                        self.options.deny_unknown_attrs,
                        self.options.native_simd_lanes,
                        self.options.target_triple.as_deref(),
                        &mut next_node,
                    ));
                }
                for diagnostic in diagnostics {
                    handler.emit(diagnostic);
                }
                if handler.error_count() > 0 {
                    return Some(self.frontend_without_data(sm, handler));
                }
            }
            let mut result = resolve::resolve_modules_in_configured(
                &graph,
                &mut asts,
                &packages,
                self.options.target_triple.as_deref(),
            );
            for diagnostic in std::mem::take(&mut result.errors) {
                handler.emit(diagnostic);
            }
            let exports: Vec<(resolve::modules::ModuleId, resolve::modules::ExportMap)> = graph
                .modules
                .iter()
                .map(|module| {
                    let map = result
                        .module_exports
                        .get(module.id.0 as usize)
                        .cloned()
                        .unwrap_or_else(|| {
                            resolve::modules::ExportMap::from_exported(
                                &result.defs,
                                &result.res,
                                module.source,
                            )
                        });
                    (module.id, map)
                })
                .collect();
            for (id, map) in exports {
                graph.set_exports(id, map);
            }
            let mut merged = ast::Crate { items: Vec::new() };
            for mut krate in asts {
                merged.items.append(&mut krate.items);
            }
            let mut flat = merged.clone();
            flat.flatten_exports();
            if handler.error_count() > 0 {
                // A resolve error (an unresolved name, E0201) stops before the
                // type check, but the editor's import/qualify fixes still need
                // the module graph, the imports and the parsed items.
                return Some(self.frontend_with_actions(
                    sm,
                    handler,
                    ActionContext {
                        module_graph: Some(graph),
                        flat_ast: flat,
                        resolution: result.res,
                        package_graph: package_resolution.graph.clone(),
                    },
                ));
            }
            (merged, flat, result, Some(graph))
        } else {
            let mut ast = parsed_ast;
            next_node = resolve::inject_prelude_extension(&mut ast, &mut sm, parse_high_water);
            let for_type_errors = ty::expand_item_for_types(&mut ast, &mut next_node);
            for diagnostic in for_type_errors {
                handler.emit(diagnostic);
            }
            if handler.error_count() > 0 {
                return Some(self.frontend_without_data(sm, handler));
            }
            let mut result =
                resolve::resolve_configured(&ast, src, self.options.target_triple.as_deref());
            if has_item_blocks(&ast) || has_derived_item_for_type(&ast) {
                let diagnostics = ty::expand_item_blocks(
                    &mut ast,
                    &result.defs,
                    &result.res,
                    self.options.deny_unknown_attrs,
                    self.options.native_simd_lanes,
                    self.options.target_triple.as_deref(),
                );
                if !diagnostics.is_empty() {
                    for diagnostic in diagnostics {
                        handler.emit(diagnostic);
                    }
                    return Some(self.frontend_without_data(sm, handler));
                }
                let diagnostics = ty::expand_item_type_domains(
                    &mut ast,
                    &result.defs,
                    &result.res,
                    self.options.deny_unknown_attrs,
                    self.options.native_simd_lanes,
                    self.options.target_triple.as_deref(),
                    &mut next_node,
                );
                if !diagnostics.is_empty() {
                    for diagnostic in diagnostics {
                        handler.emit(diagnostic);
                    }
                    return Some(self.frontend_without_data(sm, handler));
                }
                result =
                    resolve::resolve_configured(&ast, src, self.options.target_triple.as_deref());
            }
            for diagnostic in std::mem::take(&mut result.errors) {
                handler.emit(diagnostic);
            }
            let mut flat = ast.clone();
            flat.flatten_exports();
            if handler.error_count() > 0 {
                return Some(self.frontend_with_actions(
                    sm,
                    handler,
                    ActionContext {
                        module_graph: None,
                        flat_ast: flat,
                        resolution: result.res,
                        package_graph: package_resolution.graph.clone(),
                    },
                ));
            }
            (ast, flat, result, None)
        };

        resolve::prelude::check_seeded_prelude(resolve::PRELUDE_TYPES, &handler);
        resolve::prelude::check_seeded_builtin_values(resolve::PRELUDE_BUILTIN_VALUES, &handler);
        resolve::prelude::check_prelude_extensions(&resolved.defs, &resolved.res, &handler);
        resolve::prelude::check_library_prelude(&resolved.defs, &resolved.res, &handler);
        if handler.error_count() > 0 {
            return Some(self.frontend_without_data(sm, handler));
        }
        if self.options.stop_after_resolution {
            let names = resolved
                .res
                .trusted
                .iter()
                .map(|def| resolved.defs.get(*def).name.to_string())
                .collect();
            *self
                .resolved_trusted
                .lock()
                .unwrap_or_else(|error| error.into_inner()) = Some(names);
            return Some(self.frontend_without_data(sm, handler));
        }
        if diag::cancel::is_cancelled() {
            return Some(self.frontend_without_data(sm, handler));
        }

        let definition_sequence = crate::declaration::definition_sequence(&resolved.defs);
        let reuse = candidate.and_then(|cached| {
            // Keep the immutable candidate shared. Only MIR replay needs a
            // private checker with the lowering-specific type suffix.
            let mut replay_check = None;
            dirty.body_only = prior.is_some_and(|(key, _)| key == &cached.key);
            let base = match cached.data.as_ref() {
                Some(data) => data,
                None => prior.filter(|_| dirty.body_only)?.1.data()?,
            };
            let mut changed = changed_sources(&cached, &source_identity)?;
            let locals_changed = definition_sequence != cached.definition_sequence;
            if locals_changed {
                let (_, old) = prior.filter(|_| dirty.body_only)?;
                let old_sources = old
                    .data()?
                    .reachable_sources
                    .iter()
                    .copied()
                    .filter(|&src| {
                        changed
                            .iter()
                            .any(|id| sm.file(*id).name() == old.frontend.sources.file(src).name())
                    })
                    .collect();
                if !compatible_ids(old, &changed, &resolved.defs)
                    || !local_tail_edit(&base.defs, &resolved.defs, &changed, &old_sources)
                {
                    return None;
                }
            }
            // The synthetic prelude extension is parsed afresh at a new node-id
            // start on every analysis. Its body must be checked again so the
            // merged maps cover the new node ids.
            if let Some(prelude) = sm
                .files()
                .find(|file| file.name() == "<prelude>")
                .map(|file| file.id())
            {
                changed.insert(prelude);
            }

            if let Some((key, old)) = prior {
                if key == &cached.key && compatible_ids(old, &changed, &resolved.defs) {
                    // MIR lowering interns additional concrete types. Seed the
                    // checker with that exact suffix so a replayed TyId still
                    // refers to the same type. The checker independently
                    // verifies its declaration prefix before accepting it.
                    let mut check = old.data()?.check.clone();
                    // A new binding can occupy the ordinal of a removed one.
                    for def in base.defs.iter().filter(|d| {
                        d.kind == resolve::DefKind::Local
                            && changed.iter().any(|src| {
                                sm.file(*src).name() == old.frontend.sources.file(d.span.src).name()
                            })
                    }) {
                        check.tables.binding_access.remove(&def.id);
                        check.local_align.remove(&def.id);
                    }
                    replay_check = Some(check);
                    dirty.replay = Some(changed.clone());
                }
            }
            if replay_check.is_none() && cached.data.is_none() {
                return None;
            }
            Some((cached, replay_check, changed))
        });
        let incremental =
            reuse
                .as_ref()
                .map(|(cached, replay_check, changed)| ty::IncrementalCheck {
                    cached: replay_check
                        .as_ref()
                        .or_else(|| cached.data.as_ref().map(|d| &d.check))
                        .expect("validated checker source"),
                    reused_diagnostics: &cached.reused_diagnostics,
                    declaration_type_count: cached.declaration_type_count,
                    changed_sources: changed,
                });
        let ty::CheckOutcome {
            mut checked,
            reused_diagnostics,
            declaration_type_count: checked_declaration_type_count,
            reused,
        } = ty::check_configured_incremental(
            &flat_ast,
            &resolved.defs,
            &resolved.res,
            self.options.deny_unknown_attrs,
            self.options.native_simd_lanes,
            self.options.target_triple.as_deref(),
            incremental.as_ref(),
        );
        if !reused {
            dirty.replay = None;
        }
        if reused {
            self.type_cache
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .record_incremental();
        }
        for diagnostic in std::mem::take(&mut checked.errors) {
            handler.emit(diagnostic);
        }
        if diag::cancel::is_cancelled() {
            return Some(self.frontend_without_data(sm, handler));
        }
        if handler.error_count() == 0 {
            let root_package_name = package_resolution
                .graph
                .get(package_resolution.graph.root())
                .metadata
                .name
                .to_string();
            let global_allocator = crate::global_allocator::validate(
                crate::global_allocator::Inputs {
                    items: &flat_ast.items,
                    defs: &resolved.defs,
                    res: &resolved.res,
                    tables: &checked.tables,
                    cx: &checked.cx,
                    instances: &checked.struct_instances,
                    sm: &sm,
                    root_package: &root_package_name,
                    no_gc: no_gc_mode,
                },
                &handler,
            );
            if handler.error_count() == 0 {
                checked.tables.global_allocator = global_allocator;
            }
            if let Some(scopes) = &self.options.scope_names {
                crate::scope_names::validate(
                    &flat_ast.items,
                    &resolved.defs,
                    &checked,
                    &sm,
                    scopes,
                    &handler,
                );
            }
        }

        if let Some(decl) = flat_ast.items.iter().find_map(|item| match item {
            ast::Item::Fn(decl) if decl.name.as_ref() == "main" => Some(decl),
            _ => None,
        }) {
            if let Some(param) = decl.generics.first() {
                handler.emit(
                    Diagnostic::error(
                        "E2206",
                        format!(
                            "the entry point `main` must not be generic: it declares `{}`",
                            param.name
                        ),
                    )
                    .with_primary(decl.span, "generic entry point"),
                );
            }
        }

        if multi_module {
            if let Some(graph) = module_graph.as_ref() {
                let uses = checked
                    .method_calls
                    .iter()
                    .filter(|(node, _)| !checked.qualified_extension_calls.contains(node))
                    .map(|(node, mdef)| (*node, *mdef))
                    .chain(
                        checked
                            .for_protocols
                            .iter()
                            .map(|(node, proto)| (*node, proto.next)),
                    )
                    .chain(
                        checked
                            .for_mut_protocols
                            .iter()
                            .map(|(node, proto)| (*node, proto.next)),
                    )
                    .chain(
                        checked
                            .for_index_protocols
                            .iter()
                            .map(|(node, (mdef, _))| (*node, *mdef)),
                    )
                    .collect::<Vec<_>>();
                resolve::modules::check_extension_visibility(
                    graph,
                    &resolved.defs,
                    &resolved.res,
                    &uses,
                    &checked.method_use_spans,
                    &handler,
                );
            }
        }

        resolve::check_trusted(
            self.options.deny_trusted,
            self.options.trusted_budget,
            &resolved.defs,
            &resolved.res.trusted,
            &handler,
        );

        let uses = UseIndex::build(&resolved.res, &checked);
        let expr_spans = crate::ast_walk::expression_spans(&flat_ast.items);
        let data = FrontendData {
            ast,
            flat_ast,
            defs: resolved.defs,
            resolution: resolved.res,
            check: checked,
            uses,
            expr_spans,
            package_graph: package_resolution.graph,
            module_graph,
            multi_module,
            no_gc_mode,
            reachable_sources,
            header_notes: build_header_notes,
        };
        let diagnostics = handler.diagnostics();
        self.cache
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .set_source_map(sm.clone());
        let metadata_only = self
            .type_cache
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .metadata_only;
        self.type_cache
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .insert(
                type_key.clone(),
                CachedType {
                    data: (!metadata_only).then(|| data.clone()),
                    diagnostics: if metadata_only {
                        Vec::new()
                    } else {
                        diagnostics.clone()
                    },
                    key: type_key,
                    parse_id,
                    declarations: declaration_hashes.unwrap_or_default(),
                    definition_sequence,
                    declaration_type_count: checked_declaration_type_count,
                    reused_diagnostics,
                },
            );
        Some(Frontend {
            sources: sm,
            diagnostics,
            options: self.options.clone(),
            data: Some(data),
            actions: None,
        })
    }

    fn frontend_without_data(&self, sources: SourceMap, handler: Handler) -> Frontend {
        Frontend {
            sources,
            diagnostics: handler.diagnostics(),
            options: self.options.clone(),
            data: None,
            actions: None,
        }
    }

    fn frontend_with_actions(
        &self,
        sources: SourceMap,
        handler: Handler,
        actions: ActionContext,
    ) -> Frontend {
        Frontend {
            sources,
            diagnostics: handler.diagnostics(),
            options: self.options.clone(),
            data: None,
            actions: Some(actions),
        }
    }
}

/// The part of a failed front end the quick fixes read: the parsed items, the
/// imports and their targets, the discovered modules and their exports, and the
/// package graph. Present only when resolution ran (an unresolved name still
/// has an import/qualify fix).
pub struct ActionContext {
    pub module_graph: Option<resolve::modules::ModuleGraph>,
    pub flat_ast: Crate,
    pub resolution: Resolution,
    pub package_graph: pkg::graph::PackageGraph,
}

/// Front-end output. The diagnostics are complete even when `data` is absent;
/// `data` exists only when the front end reached a coherent checked state.
pub struct Frontend {
    pub sources: SourceMap,
    pub diagnostics: Vec<Diagnostic>,
    pub options: AnalysisOptions,
    pub data: Option<FrontendData>,
    /// Action-only state after a resolve error (`data` stays absent, so the
    /// other queries keep answering empty).
    pub actions: Option<ActionContext>,
}

impl Frontend {
    pub fn has_errors(&self) -> bool {
        self.diagnostics
            .iter()
            .any(|diagnostic| diagnostic.level == Level::Error)
    }

    /// The semantic analysis, or an empty semantic result when the front end
    /// did not reach a coherent state (or reported an error).
    pub fn analyze_semantics(self) -> crate::semantic::Semantic {
        crate::semantic::analyze(self)
    }
}

/// The checked front-end state the query API and the semantic stage consume.
#[derive(Clone)]
pub struct FrontendData {
    pub ast: Crate,
    pub flat_ast: Crate,
    pub defs: DefTable,
    pub resolution: Resolution,
    pub check: CheckResult,
    pub uses: UseIndex,
    /// Every expression span with its node; `type_at` reads `check.types` for
    /// these entries so non-name expressions (literals, operators, indexes,
    /// swizzles, tuple elements, call results) have a type.
    pub expr_spans: Vec<(span::Span, ast::NodeId)>,
    pub package_graph: pkg::graph::PackageGraph,
    pub module_graph: Option<resolve::modules::ModuleGraph>,
    pub multi_module: bool,
    pub no_gc_mode: bool,
    /// The sources of this compilation (Phase 56 rev 60). The persistent parse
    /// cache keeps older sources in the map so cached AST ids stay valid, so a
    /// query that walks files must restrict itself to these ids.
    pub reachable_sources: Vec<SourceId>,
    /// F0b: notes for an unresolved C import whose header is exported by a
    /// declared but unlinked library; the driver's link failure reuses them.
    pub header_notes: Vec<String>,
}

/// A module loader that resolves overlay-only sources and replaces saved
/// sources with unsaved buffers using the compiler's namespace-root mapping.
struct OverlayLoader<'a> {
    inner: FsModuleLoader,
    overlay: &'a Overlay,
    snapshot_fs: Option<&'a dyn pkg::fs::FileSystem>,
    /// F0b: the driver's native-test stripping for an ordinary build. The
    /// editor and `tn check` leave this `None`.
    text_filter: Option<fn(&str) -> String>,
}

impl ModuleLoader for OverlayLoader<'_> {
    fn source_root(
        &self,
        path: Option<&resolve::modules::ModulePath>,
    ) -> Option<resolve::modules::ModuleSourceRoot> {
        self.inner.source_root(path)
    }

    fn is_generated(&self, path: Option<&resolve::modules::ModulePath>) -> bool {
        self.inner.is_generated(path)
    }

    fn source_identity(
        &self,
        path: Option<&resolve::modules::ModulePath>,
        name: &str,
    ) -> Option<resolve::loader::ModuleSourceIdentity> {
        self.inner.source_identity(path, name)
    }

    fn load(&mut self, path: &resolve::modules::ModulePath) -> Result<LoadedSource, String> {
        let (root, relative) = self.inner.source_location(path);
        if let Some(fs) = self.snapshot_fs {
            let candidate = pkg::fs::lexical_path(&root.join(&relative));
            if relative.as_os_str().is_empty() {
                return Err(candidate.display().to_string());
            }
            let text = fs
                .read_to_string(&candidate)
                .map_err(|_| candidate.display().to_string())?;
            return Ok(LoadedSource {
                name: candidate.to_string_lossy().into_owned(),
                text: self
                    .text_filter
                    .map_or_else(|| text.clone(), |filter| filter(&text)),
            });
        }
        if !relative.as_os_str().is_empty() {
            let candidate = crate::normalize_path(&root).join(relative);
            if let Some(text) = self.overlay.get_exact(&candidate) {
                let text = match self.text_filter {
                    Some(filter) => filter(text),
                    None => text.to_string(),
                };
                return Ok(LoadedSource {
                    name: candidate.to_string_lossy().into_owned(),
                    text,
                });
            }
        }
        let mut loaded = self.inner.load(path)?;
        if let Some(text) = self.overlay.get(Path::new(&loaded.name)) {
            loaded.text = text.to_string();
        }
        if let Some(filter) = self.text_filter {
            loaded.text = filter(&loaded.text);
        }
        Ok(loaded)
    }
}

/// Renders discovery diagnostics without repeating a **note** the root parse
/// already produced (discovery re-parses the root).
fn emit_discovery_diagnostics(handler: &Handler, diagnostics: Vec<Diagnostic>) {
    for diagnostic in diagnostics {
        let duplicate_note = diagnostic.level == Level::Note
            && handler.diagnostics().iter().any(|previous| {
                previous.level == Level::Note
                    && previous.code == diagnostic.code
                    && previous.message == diagnostic.message
                    && previous
                        .labels
                        .iter()
                        .map(|label| label.span)
                        .eq(diagnostic.labels.iter().map(|label| label.span))
            });
        if !duplicate_note {
            handler.emit(diagnostic);
        }
    }
}

fn has_item_blocks(krate: &Crate) -> bool {
    krate
        .items
        .iter()
        .any(|item| matches!(item, ast::Item::ItemWhen(_)))
}

fn has_derived_item_for_type(krate: &Crate) -> bool {
    krate.items.iter().any(|item| {
        matches!(
            item,
            ast::Item::ForType(decl) if decl.domain != ast::ForDomain::List
        )
    })
}

/// The Phase 44 build graph and the Phase 49C pre-discovery generation stage
/// (the part of `tn check` that makes `import c` and generated namespace roots
/// visible). Returns the pre-scan discovery when no generation changed the
/// graph, and the loader the final discovery uses.
#[allow(clippy::too_many_arguments)]
fn prepare_discovery(
    package_graph: &pkg::graph::PackageGraph,
    sm: &mut SourceMap,
    src: SourceId,
    root_name: &str,
    features: ParseFeatures,
    per_file: &dyn Fn(&Path) -> Option<ParseFeatures>,
    overlay: &Overlay,
    options: &AnalysisOptions,
    handler: &Handler,
    cache: &mut ParseCache,
    generations: &mut build::GenerationState,
    header_notes: &mut Vec<String>,
    snapshot_fs: Option<&dyn pkg::fs::FileSystem>,
) -> (Option<Discovery>, FsModuleLoader) {
    let fs = snapshot_fs.unwrap_or(&pkg::fs::Host);
    let facts = TargetFacts::of_triple(options.target_triple.as_deref());
    let mut build_analysis = buildtn::analyze_with_fs(package_graph, sm, &facts, fs);
    for diagnostic in std::mem::take(&mut build_analysis.diagnostics) {
        handler.emit(diagnostic);
    }
    if handler.error_count() > 0 {
        return (None, fallback_loader(root_name, package_graph, fs));
    }
    if snapshot_fs.is_some()
        && (build_analysis
            .c_libraries
            .values()
            .any(|plans| !plans.is_empty())
            || build_analysis
                .actions
                .values()
                .any(|actions| !actions.is_empty()))
    {
        handler.emit(Diagnostic::error("E4432",
            "remote snapshot analysis does not support C build inputs or build actions; supply generated-source integration separately")
            .with_primary(span::Span::new(src, span::BytePos(0), span::BytePos(0)), "this project requires unavailable remote build inputs"));
        return (None, fallback_loader(root_name, package_graph, fs));
    }
    let (c_libraries, c_diagnostics) =
        buildgraph::expand_c(package_graph, &build_analysis.c_libraries);
    for diagnostic in c_diagnostics {
        handler.emit(diagnostic);
    }
    if handler.error_count() > 0 {
        return (None, fallback_loader(root_name, package_graph, fs));
    }
    let triple = options.target_triple.as_deref().unwrap_or("");
    for declared in [
        cbuild::compile_actions(&c_libraries, triple),
        cbuild::archive_actions(&c_libraries, triple),
    ] {
        for (package, mut actions) in declared {
            build_analysis
                .actions
                .entry(package)
                .or_default()
                .append(&mut actions);
        }
    }
    if !options.shared {
        let hosts = match cbuild::typednative_hosts(&build_analysis.custom, &c_libraries, triple) {
            Ok(hosts) => hosts,
            Err(diagnostic) => {
                handler.emit(diagnostic);
                return (None, fallback_loader(root_name, package_graph, fs));
            }
        };
        for host in hosts {
            let package = host.library.package;
            let action = cbuild::host_link_action(&host, triple);
            build_analysis
                .actions
                .entry(package)
                .or_default()
                .push(action);
        }
    }
    let action_config = actions::ActionConfig {
        target_triple: options.target_triple.clone(),
        target_cpu: options.target_cpu.clone(),
        target_features: options.target_features.clone(),
    };
    let mut action_build = actions::build(
        package_graph,
        &build_analysis.actions,
        &action_config,
        options.require_hermetic,
    );
    for diagnostic in std::mem::take(&mut action_build.diagnostics) {
        handler.emit(diagnostic);
    }
    if handler.error_count() > 0 {
        return (None, fallback_loader(root_name, package_graph, fs));
    }
    let mut build_graph = buildgraph::lower_all_with_fs(
        package_graph,
        &build_analysis.custom,
        &action_build.graph,
        &c_libraries,
        fs,
    );
    for diagnostic in build_graph.diagnostics() {
        handler.emit(diagnostic.clone());
    }
    if handler.error_count() > 0 {
        return (None, fallback_loader(root_name, package_graph, fs));
    }

    let mut pre_discovery = None;
    if let Some(target) =
        roots::target_owning_root_file_with_fs(package_graph, &build_graph, root_name, fs)
    {
        let package = build_graph
            .target(target)
            .map(|target| target.package)
            .unwrap_or(package_graph.root());
        let pre_table = roots::build(
            package_graph,
            &build_graph,
            &action_build.graph,
            &*generations,
        );
        let mut pre_loader = OverlayLoader {
            inner: discovery_loader(
                root_name,
                &pre_table.table,
                package_graph,
                &build_graph,
                &action_build.graph,
                target,
            ),
            overlay,
            text_filter: options.text_filter,
            snapshot_fs,
        };
        let pre = resolve::loader::discover_with_semantics_and_cache(
            &mut pre_loader,
            sm,
            src,
            features,
            per_file,
            Some(cache),
        );
        let requests = collect_c_imports(&pre, package_graph, sm, package);
        for request in &requests {
            let exporters = build_graph.unlinked_header_exporters(target, &request.header);
            if !exporters.is_empty() {
                header_notes.push(format!(
                    "header `{}` is exported by the declared librar{} {}, which this target does not link",
                    request.header,
                    if exporters.len() == 1 { "y" } else { "ies" },
                    exporters
                        .iter()
                        .map(|name| format!("`{name}`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
        }
        if requests.is_empty() {
            pre_discovery = Some(pre);
        } else {
            if snapshot_fs.is_some() {
                handler.emit(Diagnostic::error("E4432",
                    "remote snapshot analysis requires supplied generated bindings for C imports; host generation is disabled")
                    .with_primary(requests[0].span, "C bindings are not supplied by this snapshot"));
                return (None, fallback_loader(root_name, package_graph, fs));
            }
            let mut c_options = match build::cimport::CImportOptions::for_target_triple(
                options.target_triple.as_deref(),
            ) {
                Ok(options) => options,
                Err(diagnostic) => {
                    handler.emit(diagnostic);
                    return (None, fallback_loader(root_name, package_graph, fs));
                }
            };
            c_options.include_paths = options.c_include_paths.iter().map(PathBuf::from).collect();
            c_options.defines = options.c_defines.clone();
            c_options.std = options.c_std.clone();
            c_options.lang = options.c_lang.clone();
            c_options.sysroot = options.c_sysroot.clone().map(PathBuf::from);
            // Phase 49 section 7.9: the C libraries the importing target links offer their
            // include directories and export headers first, as the driver's pipeline
            // does (`pipeline.rs`); the editor and `tn check` share this path.
            c_options.library_roots = build_graph.linked_header_roots(target, package_graph);
            c_options.prune = options.prune_generated;
            let generation = build::cimport::generate_with_cache(
                package_graph,
                &mut build_graph,
                &mut action_build.graph,
                generations,
                target,
                &requests,
                &c_options,
                options.cache_dir.as_deref(),
            );
            for diagnostic in generation.diagnostics {
                handler.emit(diagnostic);
            }
        }
    }
    if handler.error_count() > 0 {
        return (None, fallback_loader(root_name, package_graph, fs));
    }
    let root_build = roots::build(
        package_graph,
        &build_graph,
        &action_build.graph,
        &*generations,
    );
    for diagnostic in root_build.diagnostics {
        handler.emit(diagnostic);
    }
    let loader =
        match roots::target_owning_root_file_with_fs(package_graph, &build_graph, root_name, fs) {
            Some(target) => discovery_loader(
                root_name,
                &root_build.table,
                package_graph,
                &build_graph,
                &action_build.graph,
                target,
            ),
            None => fallback_loader(root_name, package_graph, fs),
        };
    (pre_discovery, loader)
}

/// The ordinary loader used when the build graph owns no target for the input.
fn fallback_loader(
    root_name: &str,
    package_graph: &pkg::graph::PackageGraph,
    fs: &dyn pkg::fs::FileSystem,
) -> FsModuleLoader {
    let mut loader = FsModuleLoader::from_root_file(root_name);
    if fs.is_snapshot() {
        return loader;
    }
    for package in package_graph.iter() {
        let source_root = package.root.join("src");
        let directory = if fs.is_dir(&source_root) {
            source_root
        } else {
            package.root.clone()
        };
        loader = loader.with_root(package.metadata.name.to_string(), directory);
    }
    loader
}

/// Collects the `import c` requests of every discovered module (Phase 49C).
fn collect_c_imports(
    discovery: &Discovery,
    packages: &pkg::graph::PackageGraph,
    sm: &SourceMap,
    fallback: pkg::graph::PackageId,
) -> Vec<build::cimport::CImportRequest> {
    let mut requests = Vec::new();
    let mut seen: std::collections::HashSet<(u32, String, String)> =
        std::collections::HashSet::new();
    for (module, krate) in discovery.graph.modules.iter().zip(&discovery.asts) {
        let package = packages
            .package_for_path(Path::new(sm.file(module.source).name()))
            .unwrap_or(fallback);
        for item in &krate.items {
            let ast::Item::CImport(decl) = item else {
                continue;
            };
            let key = (
                package.0,
                decl.header.clone(),
                decl.alias.as_ref().to_string(),
            );
            if !seen.insert(key) {
                continue;
            }
            requests.push(build::cimport::CImportRequest {
                header: decl.header.clone(),
                alias: decl.alias.clone(),
                span: decl.span,
                package,
            });
        }
    }
    requests
}

/// The Phase 43 loader built from the finalized namespace-root table.
fn discovery_loader(
    root_name: &str,
    table: &roots::NamespaceRootTable,
    packages: &pkg::graph::PackageGraph,
    build_graph: &buildgraph::BuildGraph,
    actions: &actions::ActionGraph,
    target: buildgraph::TargetId,
) -> FsModuleLoader {
    use resolve::loader::SourceOwner;
    let mut loader = FsModuleLoader::from_root_file(root_name);
    if let Some(package) = packages.package_for_path(Path::new(root_name)) {
        loader = loader.with_source_owner(SourceOwner::Package(packages.get(package).instance));
    }
    for (name, directory) in table.source_directories(packages, build_graph, actions, target) {
        if table.is_generated_root(target, &name) {
            loader = loader.with_generated_root(name.clone(), directory);
        } else {
            loader = loader.with_root(name.clone(), directory);
        }
        let entry = table.entries().iter().find(|entry| {
            entry.target == target && entry.name.as_ref() == name && entry.is_visible()
        });
        let owner = entry.and_then(|entry| match &entry.provider {
            buildgraph::NamespaceRootProvider::LocalSourceTree { package, .. }
            | buildgraph::NamespaceRootProvider::LocalSubtree { package, .. } => {
                Some(SourceOwner::Package(packages.get(*package).instance))
            }
            buildgraph::NamespaceRootProvider::PackageProduct(product)
            | buildgraph::NamespaceRootProvider::GeneratedSource(product) => {
                let product_data = build_graph.product(*product)?;
                let target_data = build_graph.target(product_data.target)?;
                Some(SourceOwner::Product {
                    package: packages.get(target_data.package).instance,
                    product: product.0,
                })
            }
            buildgraph::NamespaceRootProvider::StandardLibrary => None,
        });
        if let Some(owner) = owner {
            loader = loader.with_root_owner(name, owner);
        }
    }
    loader
}

fn check_layer_graph(
    module_graph: Option<&resolve::modules::ModuleGraph>,
    layers: Option<&[Option<resolve::layers::Layer>]>,
    handler: &Handler,
) {
    if let Some(graph) = module_graph {
        match layers {
            Some(layers) => resolve::layers::check_layer_edges_assigned(graph, layers, handler),
            None => resolve::layers::check_layer_edges(graph, handler),
        }
    }
}

fn package_layer_table(
    sm: &SourceMap,
    graph: &resolve::modules::ModuleGraph,
    packages: &pkg::graph::PackageGraph,
) -> Vec<Option<resolve::layers::Layer>> {
    graph
        .modules
        .iter()
        .map(|module| {
            let file = sm.file(module.source).name();
            packages.package_for_path(Path::new(file)).and_then(|id| {
                let metadata = &packages.get(id).metadata;
                metadata
                    .layer
                    .as_ref()
                    .and_then(|layer| resolve::layers::Layer::of_package(layer.as_ref()))
                    .or_else(|| resolve::layers::Layer::of_package(metadata.name.as_ref()))
            })
        })
        .collect()
}

// Only a suffix of private locals may change identity. A displaced
// parameter, static, method, or binding from another module forces a rebuild.
fn local_tail_edit(
    old: &DefTable,
    new: &DefTable,
    changed: &HashSet<SourceId>,
    old_sources: &HashSet<SourceId>,
) -> bool {
    let prefix = old
        .iter()
        .zip(new.iter())
        .take_while(|(a, b)| {
            a.kind == b.kind && a.name == b.name && a.parent == b.parent && a.index == b.index
        })
        .count();
    old.iter()
        .skip(prefix)
        .all(|d| d.kind == resolve::DefKind::Local && old_sources.contains(&d.span.src))
        && new
            .iter()
            .skip(prefix)
            .all(|d| d.kind == resolve::DefKind::Local && changed.contains(&d.span.src))
}
fn compatible_ids(old: &crate::Semantic, changed: &HashSet<SourceId>, defs: &DefTable) -> bool {
    let Some(data) = old.data() else { return false };
    if old
        .hir
        .as_ref()
        .is_none_or(|h| !h.fixed_address_moves.is_empty())
    {
        return false;
    }
    for d in defs.iter() {
        if !changed.contains(&d.span.src)
            && data
                .defs
                .try_get(d.id)
                .is_none_or(|prior| prior.span != d.span)
        {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::normalize;

    #[test]
    fn daemon_retains_only_one_type_generation_across_edits_and_reverts() {
        let mut cache = BuildCache::default();
        let mut overlay = Overlay::new();
        let input = Path::new("daemon_type_generation.tn");
        for n in [1, 2, 3, 4, 5, 1] {
            overlay.set(input, format!("function main(): void {{ print({n}); }}\n"));
            let output = cache
                .analyze(input, AnalysisOptions::default(), &overlay)
                .unwrap();
            assert!(!output.has_errors(), "{:?}", output.diagnostics);
            assert_eq!(cache.stats().1.entries, 1);
        }
        assert_eq!(cache.stats().1.incremental, 5);
    }

    #[test]
    fn a_project_input_is_normalized_for_the_overlay() {
        let project = Project::new("main.tn", AnalysisOptions::default());
        assert_eq!(project.input(), Path::new("main.tn"));
        assert_eq!(
            normalize(project.input()),
            normalize(Path::new("./main.tn"))
        );
    }
}
