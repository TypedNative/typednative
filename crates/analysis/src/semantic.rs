//! Semantic analysis: HIR, MIR and the ownership/access/storage/drop analyses
//! (LSP F0b). It never emits code or links.

use std::collections::BTreeSet;

use diag::{Diagnostic, Handler};
use span::SourceId;

use crate::frontend::{Frontend, FrontendData};

/// Semantic output. `hir`/`mir` are present only when lowering completed.
pub struct Semantic {
    pub frontend: Frontend,
    /// Semantic-only diagnostics (front-end diagnostics stay in
    /// `frontend.diagnostics`).
    pub diagnostics: Vec<Diagnostic>,
    pub hir: Option<hir::Hir>,
    pub mir: Option<mir::Mir>,
    /// The alias effect summaries the access checks consumed (F0b: `--emit-alias` and
    /// `--explain-parallel` print or read them). `None` when the analysis did not get that far.
    pub effects: Option<analyses::alias::EffectMap>,
    /// The storage decisions (`--explain-memory`). `None` before the storage analysis ran.
    pub storage: Option<Vec<analyses::mir_storage::StorageEntry>>,
}

impl Semantic {
    pub fn has_errors(&self) -> bool {
        self.diagnostics
            .iter()
            .any(|diagnostic| diagnostic.level == diag::Level::Error)
    }

    /// The front-end and semantic diagnostics in publication order.
    pub fn all_diagnostics(&self) -> Vec<Diagnostic> {
        let mut all = self.frontend.diagnostics.clone();
        all.extend(self.diagnostics.iter().cloned());
        all
    }

    pub fn data(&self) -> Option<&FrontendData> {
        self.frontend.data.as_ref()
    }
}

pub(crate) fn analyze(frontend: Frontend) -> Semantic {
    analyze_cached(frontend, None, None)
}
#[derive(Default)]
pub(crate) struct Snapshot {
    pub raw: Option<mir::Mir>,
    graph: crate::invalidation::Graph,
    pub hits: usize,
    pub phase_hits: (usize, usize, usize),
    before: analyses::mir_access::LoanCache,
    after: analyses::mir_access::LoanCache,
    effects: analyses::mir_effects::EffectCache,
}
type CachedBodies = (
    std::collections::HashMap<resolve::DefId, hir::HirFn>,
    mir::Mir,
);
pub(crate) fn analyze_cached(
    frontend: Frontend,
    cached: Option<CachedBodies>,
    mut snapshot: Option<&mut Snapshot>,
) -> Semantic {
    let (functions, prior) = cached.map(|(f, m)| (f, Some(m))).unwrap_or_default();
    let mut candidates = Default::default();
    if frontend.data.is_none() || frontend.has_errors() {
        return Semantic {
            frontend,
            diagnostics: Vec::new(),
            hir: None,
            mir: None,
            effects: None,
            storage: None,
        };
    }
    if diag::cancel::is_cancelled() {
        return Semantic {
            frontend,
            diagnostics: Vec::new(),
            hir: None,
            mir: None,
            effects: None,
            storage: None,
        };
    }
    let mut frontend = frontend;
    let Some(mut data) = frontend.data.take() else {
        return Semantic {
            frontend,
            diagnostics: Vec::new(),
            hir: None,
            mir: None,
            effects: None,
            storage: None,
        };
    };
    let handler = Handler::new();

    let lowered = hir::lower_cached(
        &data.flat_ast,
        &data.check,
        &data.defs,
        &data.resolution,
        functions,
    );
    for diagnostic in &lowered.errors {
        handler.emit(diagnostic.clone());
    }
    if handler.error_count() > 0 {
        frontend.data = Some(data);
        return Semantic {
            frontend,
            diagnostics: handler.diagnostics(),
            hir: None,
            mir: None,
            effects: None,
            storage: None,
        };
    }
    if diag::cancel::is_cancelled() {
        frontend.data = Some(data);
        return Semantic {
            frontend,
            diagnostics: Vec::new(),
            hir: None,
            mir: None,
            effects: None,
            storage: None,
        };
    }
    let hir = lowered.hir;
    for diagnostic in hir::escape::check_regions(&hir, &data.check) {
        handler.emit(diagnostic);
    }
    for diagnostic in hir::thread_capture::check(&hir, &data.check) {
        handler.emit(diagnostic);
    }
    for diagnostic in hir::fixed_address::check(&hir) {
        handler.emit(diagnostic);
    }
    if handler.error_count() > 0 {
        frontend.data = Some(data);
        return Semantic {
            frontend,
            diagnostics: handler.diagnostics(),
            hir: Some(hir),
            mir: None,
            effects: None,
            storage: None,
        };
    }
    if diag::cancel::is_cancelled() {
        frontend.data = Some(data);
        return Semantic {
            frontend,
            diagnostics: Vec::new(),
            hir: Some(hir),
            mir: None,
            effects: None,
            storage: None,
        };
    }

    let instances = data
        .check
        .instances
        .iter()
        .map(|(definition, arguments)| (*definition, arguments.clone()))
        .collect::<Vec<_>>();
    let methods = data.check.tables.methods.clone();
    let partial_moves = frontend.options.partial_moves
        || data
            .package_graph
            .get(data.package_graph.root())
            .metadata
            .semantics
            .partial_moves;
    let mut mir = mir::lower::lower_replaying(
        &hir,
        &mut data.check.cx,
        &instances,
        &methods,
        &mut data.check.tables,
        &mut data.check.struct_instances,
        &data.defs,
        partial_moves,
        prior,
        &mut candidates,
    );
    for diagnostic in std::mem::take(&mut mir.errors) {
        handler.emit(diagnostic);
    }
    if handler.error_count() > 0 {
        frontend.data = Some(data);
        return Semantic {
            frontend,
            diagnostics: handler.diagnostics(),
            hir: Some(hir),
            mir: None,
            effects: None,
            storage: None,
        };
    }
    if diag::cancel::is_cancelled() {
        frontend.data = Some(data);
        return Semantic {
            frontend,
            diagnostics: Vec::new(),
            hir: Some(hir),
            mir: None,
            effects: None,
            storage: None,
        };
    }

    let clean = if let Some(out) = snapshot.as_deref_mut() {
        out.raw = Some(mir.mir.clone());
        let clean = out
            .graph
            .update(&mir.mir, &data, &frontend.sources, &mut candidates);
        out.hits = clean.len();
        clean
    } else {
        Default::default()
    };
    let mut db = analyses::db::Db::new();
    analyses::mir_drops::strip_moved_replacements(&mut mir.mir);
    analyses::lifecycle::strip_dead_global_replacements(
        &mut mir.mir,
        &data.check.tables,
        &data.defs,
    );
    for diagnostic in
        analyses::mir_ownership::check_ownership_except(&mir.mir, &data.check, &data.defs, &clean)
    {
        handler.emit(diagnostic);
    }
    let effects = {
        let escape = db.escape(&mir.mir);
        let extern_globals: BTreeSet<resolve::DefId> =
            data.check.tables.extern_globals.keys().copied().collect();
        analyses::alias::compute_effect_map(
            &mir.mir,
            escape,
            &extern_globals,
            &data.check.cx,
            &data.check.tables,
        )
    };

    let parallel_exempt: Vec<resolve::DefId> = data
        .resolution
        .parallel_record
        .into_iter()
        .chain(data.resolution.parallel_record_node)
        .chain(data.resolution.parallel_step)
        .collect();
    {
        let closure_borrows = analyses::queries::closure_borrows_env(&mir.mir);
        let liveness = db.liveness_all(&mir.mir);
        for body in &mir.mir.bodies {
            let Some(live) = liveness.functions.get(&body.key) else {
                continue;
            };
            for conflict in analyses::mir_parallel::iteration_conflicts(
                body,
                live,
                &effects,
                &data.defs,
                &parallel_exempt,
                &closure_borrows,
            ) {
                handler.emit(
                    Diagnostic::error(
                        "E4701",
                        format!(
                            "a `parallel for` iteration writes {} carried across iterations",
                            conflict.place
                        ),
                    )
                    .with_primary(conflict.span, "this write conflicts with another iteration")
                    .with_note(Diagnostic::note(
                        "use a reduction, `Atomic<T>`, `Shared<T>`, or a disjoint per-iteration place",
                    )),
                );
            }
        }
    }
    for (code, conflict) in analyses::mir_parallel::pooled_capture_conflicts_with_codes(
        &mir.mir,
        &data.check.cx,
        &data.defs,
        &parallel_exempt,
    ) {
        let message = if code == "E4701" {
            format!(
                "a `parallel for` iteration writes {} carried across iterations",
                conflict.place
            )
        } else {
            format!(
                "a `parallel for` body writes {}, which a captured view of it is live across",
                conflict.place
            )
        };
        handler.emit(
            Diagnostic::error(code, message)
                .with_primary(
                    conflict.span,
                    "this conflicts with another iteration or a live view",
                )
                .with_note(Diagnostic::note(
                    "use a reduction, `Atomic<T>`, `Shared<T>`, or a disjoint per-iteration place",
                )),
        );
    }

    {
        let liveness = db.liveness_all(&mir.mir);
        for diagnostic in analyses::mir_access::check_access_except_cached(
            &mir.mir,
            liveness,
            &effects,
            &data.check.cx,
            &data.check.tables.class_base,
            &data.check.tables,
            &data.check.struct_instances,
            &data.defs,
            &clean,
            snapshot.as_deref_mut().map(|c| {
                (
                    &mut c.before,
                    &candidates,
                    c.raw.as_ref().expect("raw MIR saved before rewrites"),
                )
            }),
        ) {
            handler.emit(diagnostic);
        }
    }
    for diagnostic in analyses::mir_init::check(
        &mir.mir,
        &data.check.tables,
        &data.defs,
        &data.check.cx,
        &data.check.struct_instances,
    ) {
        handler.emit(diagnostic);
    }
    let escape = db.escape(&mir.mir);
    let storage = analyses::mir_storage::analyze_with_sources(
        &mir.mir,
        escape,
        &data.check,
        &data.defs,
        &frontend.sources,
    );
    for diagnostic in analyses::mir_verify::verify_escaping_closure_captures(&mir.mir, escape) {
        handler.emit(diagnostic);
    }

    let strict_memory_for = |src: SourceId| -> bool {
        if frontend.options.strict_memory {
            return true;
        }
        let Some(file) = frontend.sources.try_file(src) else {
            return false;
        };
        let path = std::path::Path::new(file.name());
        data.package_graph
            .package_for_path(path)
            .map(|id| data.package_graph.get(id).metadata.semantics.strict_memory)
            .unwrap_or(false)
    };
    let no_gc_for = |src: SourceId| -> bool {
        let Some(file) = frontend.sources.try_file(src) else {
            return false;
        };
        if file.name().starts_with("<stdlib:") {
            return false;
        }
        if frontend.options.no_gc || data.no_gc_mode {
            return true;
        }
        let path = std::path::Path::new(file.name());
        data.package_graph
            .package_for_path(path)
            .map(|id| data.package_graph.get(id).metadata.semantics.no_gc)
            .unwrap_or(false)
    };
    analyses::report::emit_storage_policy(&storage, &strict_memory_for, &no_gc_for, &handler);
    for diagnostic in
        analyses::mir_storage_boundary::check_boundary(&mir.mir, &storage, &data.check)
    {
        handler.emit(diagnostic);
    }
    if handler.error_count() > 0 {
        frontend.data = Some(data);
        return Semantic {
            frontend,
            diagnostics: handler.diagnostics(),
            hir: Some(hir),
            mir: Some(mir.mir),
            effects: Some(effects),
            storage: Some(storage),
        };
    }
    if diag::cancel::is_cancelled() {
        frontend.data = Some(data);
        return Semantic {
            frontend,
            diagnostics: Vec::new(),
            hir: Some(hir),
            mir: None,
            effects: None,
            storage: None,
        };
    }

    {
        let liveness = db.liveness_all(&mir.mir);
        analyses::mir_drops::elaborate(&mut mir.mir, liveness, &data.check, &data.defs);
    }
    {
        let liveness = db.liveness_all(&mir.mir);
        let escapes = analyses::mir_access::check_scope_escapes_cached(
            &mir.mir,
            liveness,
            &data.check.cx,
            &data.check.tables,
            &data.check.struct_instances,
            snapshot.as_deref_mut().map(|c| {
                (
                    &mut c.after,
                    &candidates,
                    c.raw.as_ref().expect("raw MIR saved before rewrites"),
                )
            }),
        );
        if snapshot.is_some() && std::env::var_os("TN_VERIFY_SEMANTIC_CACHE").is_some() {
            let full = analyses::mir_access::check_scope_escapes(
                &mir.mir,
                liveness,
                &data.check.cx,
                &data.check.tables,
                &data.check.struct_instances,
            );
            assert_eq!(format!("{escapes:?}"), format!("{full:?}"));
        }
        for diagnostic in escapes {
            handler.emit(diagnostic);
        }
    }
    if resolve::stdlib::TargetEnv::of_triple(frontend.options.target_triple.as_deref())
        == resolve::stdlib::TargetEnv::Freestanding
    {
        let allocates = mir.mir.bodies.iter().any(|body| {
            body.blocks.iter().any(|block| {
                block
                    .stmts
                    .iter()
                    .any(|stmt| matches!(stmt, mir::Stmt::Assign(_, mir::Rvalue::StringClone(_))))
            })
        });
        if allocates {
            handler.emit(Diagnostic::error(
                "E5005",
                "`string.clone` allocates, and the selected freestanding target has no allocator (Phase 50 section 2.6)",
            ));
        }
    }
    // Drop elaboration already touched the MIR. The scope check above
    // populated liveness for that generation and verification only reads it.
    for diagnostic in analyses::mir_drops::verify(&mir.mir, &data.check, &data.defs) {
        handler.emit(diagnostic);
    }
    let suspension_effects = if let Some(c) = snapshot {
        let suspension_contracts = analyses::effect_contracts::build_cached(
            &mir.mir,
            &data.check,
            &c.after.valid,
            &c.effects,
        );
        let report = analyses::mir_effects::analyze_cached(
            &mir.mir,
            suspension_contracts,
            &c.after.valid,
            &mut c.effects,
        );
        if cfg!(test) || std::env::var_os("TN_VERIFY_SEMANTIC_CACHE").is_some() {
            let dense = analyses::effect_contracts::build(&mir.mir, &data.check);
            assert_eq!(report, analyses::mir_effects::analyze(&mir.mir, &dense));
        }
        c.phase_hits = (
            c.before.hits + c.after.hits,
            c.after.references,
            c.effects.hits,
        );
        if std::env::var_os("TN_INCR_LOG").is_some() {
            eprintln!(
                "semantic cache candidates={} valid={} loans={}/{} references={} effects={}",
                candidates.len(),
                c.after.valid.len(),
                c.before.hits,
                c.after.hits,
                c.after.references,
                c.effects.hits
            );
        }
        report
    } else {
        let suspension_contracts = analyses::effect_contracts::build(&mir.mir, &data.check);
        analyses::mir_effects::analyze(&mir.mir, &suspension_contracts)
    };
    for diagnostic in analyses::report::effect_diagnostics(&suspension_effects) {
        handler.emit(diagnostic);
    }
    // Phase 47 rev 68 (H4): the node lifecycle of every `parallel` region (E4716).
    for diagnostic in analyses::mir_parallel::verify_regions(&mir.mir, &parallel_exempt) {
        handler.emit(diagnostic);
    }
    // Phase 47 rev 71: every use of a value another node defined is ordered after it (E4716).
    {
        let liveness = db.liveness_all(&mir.mir);
        for diagnostic in analyses::mir_parallel::verify_edge_completeness(
            &mir.mir,
            liveness,
            &effects,
            &data.check,
        ) {
            handler.emit(diagnostic);
        }
    }
    for body in &mir.mir.bodies {
        for diagnostic in mir::verify_with_context(body, &data.check.cx, &data.check.tables) {
            handler.emit(diagnostic);
        }
    }
    if handler.error_count() > 0 {
        frontend.data = Some(data);
        return Semantic {
            frontend,
            diagnostics: handler.diagnostics(),
            hir: Some(hir),
            mir: Some(mir.mir),
            effects: Some(effects),
            storage: Some(storage),
        };
    }

    analyses::mir_storage::apply(&mut mir.mir, &storage);
    db.advance();
    for diagnostic in analyses::mir_no_gc::check(
        &mut mir.mir,
        &data.defs,
        &data.check.cx,
        &data.check.tables,
        &frontend.sources,
        &no_gc_for,
    ) {
        handler.emit(diagnostic);
    }

    frontend.data = Some(data);
    Semantic {
        frontend,
        diagnostics: handler.diagnostics(),
        hir: Some(hir),
        mir: Some(mir.mir),
        effects: Some(effects),
        storage: Some(storage),
    }
}
