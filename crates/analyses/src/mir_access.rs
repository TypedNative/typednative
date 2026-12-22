//! Access analysis over MIR (Phases 11–12, MIR-based).
//!
//! Uses `read`/`write` metadata recorded in MIR plus MIR liveness to derive
//! non-lexical access regions, then checks read-immutability, read/write and
//! write/write conflicts, and move-during-access.

use std::collections::{BTreeSet, HashMap, HashSet};

use diag::Diagnostic;
use hir::HirAccess;
use resolve::{DefId, DefTable};

use crate::alias;
use mir::{BlockId, LocalId, Mir, Operand, ReadTarget, Rvalue, Stmt, Terminator};

use crate::cfg;
use crate::mir_liveness::{FnLive, MirLiveness, Point};
use crate::queries;
use crate::view_roots::{self, Roots};

#[path = "mir_access/deferred_storage.rs"]
mod deferred_storage;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum AccessKind {
    Read,
    Write,
}

struct Access {
    local: LocalId,
    kind: AccessKind,
    base: LocalId,
    path: Vec<DefId>,
    start: Point,
    end: Option<Point>,
    /// Basic blocks in which a loop-carried binding is live (Phase 13 rev 2). It is the
    /// region only when a closure extends the access: then the region is the union of
    /// this block set with the blocks of the point set and of the extension (rev 6).
    live_blocks: Option<HashSet<BlockId>>,
    /// The exact region: the points at which the binding is live (Phase 11 §5.1,
    /// `{ p : h ∈ live(p) }`), plus its definition, for a declared binding (loop-carried
    /// or not). It replaces the `[start, end]` interval and the block set (A11-04, Phase 13
    /// rev 6). `None` for synthesized accesses, and for a linear interval that a view reset
    /// or a closure extension replaced.
    points: Option<HashSet<Point>>,
    span: span::Span,
    /// Program storage this access is over (Phase 45 increment 10, E4506):
    /// the place is the `StorageId` itself, not the snapshot's frame local.
    storage: Option<ReadTarget>,
    /// The root set of a view access (Phase 54 rev 9, condition 3): the locals
    /// whose storage the view may denote at the access. `None` means the root is
    /// the access base alone.
    roots: Option<Roots>,
    /// Blocks, beyond the linear `[start, end]` interval, in which the access's
    /// view is still used: a copy reaches a later use through a branch or a back
    /// edge. Overlap is checked against these blocks too.
    reach: Option<HashSet<BlockId>>,
    /// A view copy, call result, or store synthesized by the root analysis (not a
    /// source-level binding). Two synthesized accesses of one local describe a
    /// single binding's sequence, so they never conflict with each other.
    synthetic: bool,
    /// The access is a compiler temporary (`$…`): an element or field reference in a chain
    /// (`grid[0][1]`), whose derivations of one storage are one access sequence.
    chain: Option<LocalId>,
    /// The region was extended past the lexical last use because a closure that
    /// captures the view can still run (A54-13, A54-14). Owner uses inside the
    /// extension are accesses of the view even when the view's own binding is no
    /// longer live.
    extended: bool,
}

/// Flow-linked class-handle alias groups for one body (Phase 25 rev 4, G08):
/// locals that may denote the same object share a root. Canonicalized on
/// construction, so lookups below are plain map reads.
#[derive(Default)]
struct HandleGroups {
    root: HashMap<LocalId, LocalId>,
}

impl HandleGroups {
    fn same(&self, a: LocalId, b: LocalId) -> bool {
        self.root.get(&a).copied().unwrap_or(a) == self.root.get(&b).copied().unwrap_or(b)
    }
}

/// Builds handle groups for one body: union-find over locals linked by
/// handle-copying assignments (`Copy`/`Move` of statically overlapping class
/// types, including upcasts) and `read`-binding borrows (`AccessRef`), plus
/// call results that may flow a class-typed argument back. The result links
/// use the callee's return-alias facts (Phase 23 call-return alias): the
/// destination links only to arguments at indices that may flow to the
/// return value (identity-style callees), and fresh factory allocations stay
/// separate. An unknown callee keeps the historical link-every-argument
/// fallback. Independent constructions never merge. Same-class-typed
/// parameters are deliberately NOT merged (caller-side moves block the
/// direct double-borrow case).
fn build_handle_groups(
    body: &mir::MirBody,
    cx: &ty::TyCtx,
    class_base: &HashMap<DefId, DefId>,
    ret_alias: &queries::ReturnAliasMap,
) -> HandleGroups {
    let mut parent: HashMap<LocalId, LocalId> = HashMap::new();
    fn find(parent: &mut HashMap<LocalId, LocalId>, mut x: LocalId) -> LocalId {
        while let Some(&p) = parent.get(&x) {
            if p == x {
                break;
            }
            x = p;
        }
        x
    }
    let ty_of = |local: LocalId| -> Option<ty::TyId> {
        body.locals.iter().find(|l| l.id == local).map(|l| l.ty)
    };
    let handle_ty = |local: LocalId| -> Option<ty::TyId> {
        let ty = ty_of(local)?;
        match cx.kind(cx.resolve(ty)) {
            ty::TyKind::Class(_, _) => Some(ty),
            _ => None,
        }
    };
    let link = |parent: &mut HashMap<LocalId, LocalId>, a: LocalId, b: LocalId| {
        let (ra, rb) = (find(parent, a), find(parent, b));
        if ra != rb {
            parent.insert(ra, rb);
        }
    };
    for block in &body.blocks {
        diag::cancel::checkpoint();
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            if let Stmt::Assign(dst, rvalue) = stmt {
                match rvalue {
                    Rvalue::Use(op) => {
                        if let Some(src) = operand_local(op) {
                            if let (Some(dt), Some(st)) = (handle_ty(*dst), handle_ty(src)) {
                                if alias::class_overlap(cx, class_base, dt, st) {
                                    link(&mut parent, *dst, src);
                                }
                            }
                        }
                    }
                    Rvalue::AccessRef { base, .. } => {
                        if let Some(src) = operand_local(base) {
                            if let (Some(dt), Some(st)) = (handle_ty(*dst), handle_ty(src)) {
                                if alias::class_overlap(cx, class_base, dt, st) {
                                    link(&mut parent, *dst, src);
                                }
                            }
                        }
                    }
                    Rvalue::Call { def, args, .. } => {
                        if handle_ty(*dst).is_none() {
                            continue;
                        }
                        // Phase 23 call-return alias: link the result only to
                        // arguments that may flow back through the return
                        // value. `None` is an unknown callee (no MIR body) and
                        // keeps the link-every-argument fallback.
                        let flowing: Option<&BTreeSet<usize>> = ret_alias.for_def(*def);
                        let dst_ty = handle_ty(*dst).unwrap_or_else(|| cx.unit_id());
                        for (index, arg) in args.iter().enumerate() {
                            if flowing.is_some_and(|set| !set.contains(&index)) {
                                continue;
                            }
                            let Some(local) = operand_local(arg) else {
                                continue;
                            };
                            let Some(arg_ty) = handle_ty(local) else {
                                continue;
                            };
                            if alias::class_overlap(cx, class_base, dst_ty, arg_ty) {
                                link(&mut parent, *dst, local);
                            }
                        }
                    }
                    Rvalue::CallClosure { callee, args, .. } => {
                        if handle_ty(*dst).is_none() {
                            continue;
                        }
                        // Phase 23 closure-target union: link the result only
                        // to arguments that may flow back through a resolved
                        // target's return value, plus every capture source (a
                        // capture that flows back is a same-body local, not an
                        // argument index). Unresolvable targets keep the
                        // link-every-argument fallback.
                        let mut flowing: Option<BTreeSet<usize>> = None;
                        let mut capture_sources: Vec<LocalId> = Vec::new();
                        let mut known = false;
                        if let Some(targets) = queries::closure_call_targets(body, callee) {
                            known = true;
                            let mut all_known = true;
                            let mut union = BTreeSet::new();
                            for target in &targets {
                                match ret_alias.closure_ret(target.id) {
                                    Some(ret) => {
                                        union.extend(ret.params.iter().copied());
                                        if ret.returns_capture {
                                            capture_sources
                                                .extend(target.captures.iter().filter_map(|c| *c));
                                        }
                                    }
                                    None => all_known = false,
                                }
                            }
                            if all_known {
                                flowing = Some(union);
                            } else {
                                known = false;
                            }
                        }
                        let dst_ty = handle_ty(*dst).unwrap_or_else(|| cx.unit_id());
                        let mut link_arg = |local: LocalId| {
                            let Some(arg_ty) = handle_ty(local) else {
                                return;
                            };
                            if alias::class_overlap(cx, class_base, dst_ty, arg_ty) {
                                link(&mut parent, *dst, local);
                            }
                        };
                        for source in capture_sources {
                            link_arg(source);
                        }
                        for (index, arg) in args.iter().enumerate() {
                            if !known || flowing.as_ref().is_some_and(|set| set.contains(&index)) {
                                if let Some(local) = operand_local(arg) {
                                    link_arg(local);
                                }
                            }
                        }
                    }
                    Rvalue::VirtualCall { args, .. } | Rvalue::InterfaceCall { args, .. } => {
                        if handle_ty(*dst).is_none() {
                            continue;
                        }
                        let dst_ty = handle_ty(*dst).unwrap_or_else(|| cx.unit_id());
                        for arg in args.iter() {
                            let Some(local) = operand_local(arg) else {
                                continue;
                            };
                            let Some(arg_ty) = handle_ty(local) else {
                                continue;
                            };
                            if alias::class_overlap(cx, class_base, dst_ty, arg_ty) {
                                link(&mut parent, *dst, local);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    let mut root = HashMap::new();
    let locals: Vec<LocalId> = parent.keys().copied().collect();
    for local in locals {
        let r = find(&mut parent, local);
        root.insert(local, r);
    }
    HandleGroups { root }
}

fn places_overlap(
    a_base: LocalId,
    a_path: &[DefId],
    b_base: LocalId,
    b_path: &[DefId],
    groups: &HandleGroups,
) -> bool {
    if a_base == b_base {
        return alias::paths_overlap(a_path, b_path);
    }
    groups.same(a_base, b_base) && alias::paths_overlap(a_path, b_path)
}

/// Checks `read`/`write` contracts across all MIR bodies.
#[allow(clippy::too_many_arguments)]
pub fn check_access(
    mir: &Mir,
    liveness: &MirLiveness,
    effects: &alias::EffectMap,
    cx: &ty::TyCtx,
    class_base: &HashMap<DefId, DefId>,
    tables: &ty::TypeTables,
    instances: &[ty::StructInstance],
    defs: &DefTable,
) -> Vec<Diagnostic> {
    check_access_except(
        mir,
        liveness,
        effects,
        cx,
        class_base,
        tables,
        instances,
        defs,
        &Default::default(),
    )
}

/// Skip only validated clean bodies. Global summaries still see the full program.
#[allow(clippy::too_many_arguments)]
pub fn check_access_except(
    mir: &Mir,
    liveness: &MirLiveness,
    effects: &alias::EffectMap,
    cx: &ty::TyCtx,
    class_base: &HashMap<DefId, DefId>,
    tables: &ty::TypeTables,
    instances: &[ty::StructInstance],
    defs: &DefTable,
    clean: &std::collections::HashSet<String>,
) -> Vec<Diagnostic> {
    check_access_except_cached(
        mir, liveness, effects, cx, class_base, tables, instances, defs, clean, None,
    )
}
#[allow(clippy::too_many_arguments)]
pub fn check_access_except_cached(
    mir: &Mir,
    liveness: &MirLiveness,
    effects: &alias::EffectMap,
    cx: &ty::TyCtx,
    class_base: &HashMap<DefId, DefId>,
    tables: &ty::TypeTables,
    instances: &[ty::StructInstance],
    defs: &DefTable,
    clean: &std::collections::HashSet<String>,
    mut cache: Option<LoanInputs<'_>>,
) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    // Phase 23 precision facts, computed once per check: per-callee
    // return-alias sets and the by-reference-environment closure ids.
    let ret_alias = queries::return_alias_params(mir);
    let call_sigs = call_signatures(
        mir,
        cx,
        tables,
        instances,
        cache.as_mut().map(|(c, n, raw)| (&mut **c, *n, *raw)),
    );

    let borrows_env = queries::closure_borrows_env(mir);
    let cold_closures: BTreeSet<_> = mir
        .bodies
        .iter()
        .filter(|body| body.async_task.is_some())
        .filter_map(|body| body.closure)
        .collect();
    let storage_effects = deferred_storage::analyze(mir, cx, tables);
    let closures = closure_env(mir, liveness, cx, &call_sigs, tables, instances);

    let param_modes = param_access_modes(mir);
    // Most programs never pass a borrowed string to a consuming parameter.
    let retention = std::cell::OnceCell::new();
    for body in mir.bodies.iter() {
        if clean.contains(&body.name) {
            continue;
        }
        diag::cancel::checkpoint();
        let Some(fn_live) = liveness.functions.get(&body.key) else {
            continue;
        };
        let closure = body.closure.and_then(|c| closures.get(&c));
        // The locals that may carry a view's roots: every non-scalar local, so the
        // receiver of a `slice_mut` (an owned array field) counts as a root.
        let view_locals: HashSet<LocalId> = body
            .locals
            .iter()
            .filter(|l| {
                !matches!(
                    cx.kind(cx.resolve(l.ty)),
                    ty::TyKind::Bool
                        | ty::TyKind::Int(_)
                        | ty::TyKind::Uint(_)
                        | ty::TyKind::Float(_)
                        | ty::TyKind::Char
                        | ty::TyKind::Unit
                        | ty::TyKind::Never
                )
            })
            .map(|l| l.id)
            .collect();
        let copies = copy_locals(body, cx, tables, instances);
        // A body whose locals are all scalar cannot hold a view, so the view
        // dataflow has nothing to compute. Skipping it keeps a deeply nested
        // expression chain (all i32/bool temporaries) from paying the full
        // per-block worklist (A03-18).
        let views = if view_locals.is_empty() {
            None
        } else {
            let owners: HashSet<LocalId> = body
                .locals
                .iter()
                .filter(|l| {
                    ty::needs_drop_of(cx, tables, instances, l.ty)
                        && !contains_slice(cx, tables, l.ty, 0, false)
                })
                .map(|l| l.id)
                .collect();
            Some(view_roots::analyze_env(
                body,
                &view_locals,
                &call_sigs,
                closure_roots(closure),
                &copies,
                &owners,
                &value_kinds(body, cx, tables, instances),
            ))
        };
        let (view_defs, view_stores) = views
            .as_ref()
            .map(|views| views.defs_and_stores(body))
            .unwrap_or_default();
        let mut accesses = attach_view_roots(
            body,
            fn_live,
            collect_accesses(body, fn_live),
            &view_defs,
            &view_stores,
            cx,
            tables,
        );
        // A view captured by a closure stays an access of its root for as long as the closure
        // can run (Phase 54 rev 9, condition 6): the copy lives in the environment, so the
        // capture is not its last use. A closure carried by an aggregate keeps it live to the
        // aggregate's last use (A54-14).
        let embedded = embedded_closure_targets(body);
        let aliases = place_aliases(body);
        extend_captured_view_regions(
            body,
            fn_live,
            &mut accesses,
            cx,
            tables,
            &embedded,
            &aliases,
        );
        // A pooled `parallel for` runs its body to completion within the statement: each capture of
        // an outer place is an access of that place at the statement, a write if the body writes it
        // (Phase 54 rev 9, condition 6), so a live view of the place conflicts with it.
        for (source, point, written) in crate::mir_parallel::pooled_capture_points(mir, body) {
            let span = body
                .locals
                .iter()
                .find(|l| l.id == source)
                .map(|l| l.span)
                .unwrap_or_else(dummy_span);
            // Phase 54 rev 17 (54-B1): a captured **view** carries its roots, so a
            // read alias of the same owner conflicts with a pooled write (the base
            // local alone would not match the alias's roots).
            let roots = views.as_ref().and_then(|views| {
                views
                    .state_before(body, point.0, point.1 as usize + 1)
                    .get(&source)
                    .cloned()
            });
            accesses.push(Access {
                local: source,
                kind: if written {
                    AccessKind::Write
                } else {
                    AccessKind::Read
                },
                base: source,
                path: Vec::new(),
                start: point,
                end: Some(point),
                live_blocks: None,
                points: None,
                span,
                storage: None,
                roots,
                reach: None,
                synthetic: true,
                chain: Some(chain_base(body, source)),
                extended: false,
            });
        }
        let groups = build_handle_groups(body, cx, class_base, &ret_alias);
        check_conflicts(&accesses, &groups, defs, &mut errors);
        check_owner_uses(body, fn_live, &accesses, &mut errors);
        if let Some(views) = &views {
            check_view_escapes(body, views, cx, tables, &mut errors);
            check_store_escapes(body, views, fn_live, closure, cx, tables, &mut errors);
        }

        let read_locals: HashSet<LocalId> = body
            .access
            .iter()
            .filter(|a| a.kind == HirAccess::Read)
            .map(|a| a.local)
            .chain(
                body.locals
                    .iter()
                    .enumerate()
                    .take(body.arg_count)
                    .filter(|(_, l)| l.access == HirAccess::Read)
                    .map(|(i, _)| i as LocalId),
            )
            .collect();

        for (b, block) in body.blocks.iter().enumerate() {
            diag::cancel::checkpoint();
            for (i, stmt) in block.stmts.iter().enumerate() {
                diag::cancel::checkpoint();
                let point = (b as u32, i as u32);
                check_stmt(
                    stmt,
                    point,
                    &accesses,
                    &read_locals,
                    &groups,
                    &fn_live.def_point,
                    &mut errors,
                );
            }
            check_term(
                &block.term,
                (b as u32, block.stmts.len() as u32),
                &accesses,
                &groups,
                &mut errors,
            );
        }
        // Phase 45 increment 10 (E4506): storage effects of this body's own
        // statements against the storage access regions live at each point.
        check_storage_effects(body, &accesses, defs, &mut errors);
        deferred_storage::check(body, &accesses, &storage_effects, defs, &mut errors);
        check_view_store_permissions(body, &view_stores, cx, &mut errors);
        // G04 (Phase 23 rev 2): call effects against live accesses — local
        // places, then program storage (E4506).
        for (b, block) in body.blocks.iter().enumerate() {
            diag::cancel::checkpoint();
            for (i, stmt) in block.stmts.iter().enumerate() {
                diag::cancel::checkpoint();
                if let Stmt::Assign(_, rvalue) = stmt {
                    let point = (b as u32, i as u32);
                    // Construction does not execute the cold body. Local captures have
                    // loans; deferred_storage checks global effects at drive/scope points.
                    let cold_closure = if let Rvalue::CallClosure { callee, .. } = rvalue {
                        queries::closure_call_targets(body, callee).is_some_and(|targets| {
                            !targets.is_empty()
                                && targets.iter().all(|t| cold_closures.contains(&t.id))
                        })
                    } else {
                        false
                    };
                    if !cold_closure {
                        if let Some(views) = &views {
                            check_retained_views(
                                body,
                                point,
                                rvalue,
                                views,
                                &param_modes,
                                cx,
                                tables,
                                || {
                                    retention
                                        .get_or_init(|| queries::retention_params(mir, cx, tables))
                                },
                                &mut errors,
                            );
                        }
                        check_call_effects(
                            defs,
                            fn_live,
                            point,
                            rvalue,
                            &accesses,
                            &groups,
                            effects,
                            &borrows_env,
                            body,
                            cx,
                            tables,
                            &embedded,
                            &aliases,
                            &view_defs,
                            &mut errors,
                        );
                    }
                }
            }
        }
        // Phase 12 §5.7: the arguments of one direct call hold their accesses together.
        check_call_argument_accesses(body, cx, &param_modes, &groups, defs, &mut errors);
    }
    errors
}

/// Statement-level program-storage effects vs the storage access regions
/// live at each point (Phase 45 increment 10, **E4506**): stores conflict
/// with `read`/`write` regions, loads with `write` regions, `move`-loads
/// and `address_of` with any region they overlap. Reports are deduplicated
/// by (active access, offending operation) — one report per conflicting
/// statement, with a read-modify-write field assignment (the load + store
/// pair `g.field = v` lowers to) counting as a single operation — anchored
/// at the first overlapping point of that operation (phase-12 §5.2's dedup
/// rule for the storage row; phase-45 rev 14).
fn check_storage_effects(
    body: &mir::MirBody,
    accesses: &[Access],
    defs: &DefTable,
    errors: &mut Vec<Diagnostic>,
) {
    let storage_accesses: Vec<&Access> = accesses.iter().filter(|a| a.storage.is_some()).collect();
    if storage_accesses.is_empty() {
        return;
    }
    // Defining point/statement per uniquely defined local — the link that
    // groups a read-modify-write's store with the load feeding it.
    let defs_of = def_points(body);
    let mut reported: HashSet<(LocalId, Point)> = HashSet::new();
    for (b, block) in body.blocks.iter().enumerate() {
        diag::cancel::checkpoint();
        for (i, stmt) in block.stmts.iter().enumerate() {
            diag::cancel::checkpoint();
            let point = (b as u32, i as u32);
            let (target, effect) = match stmt {
                Stmt::GlobalStore { def, .. } => {
                    (ReadTarget::Global(*def), alias::StorageEffectKind::Write)
                }
                Stmt::StaticStore { id, .. } => {
                    (ReadTarget::Static(id.def), alias::StorageEffectKind::Write)
                }
                Stmt::Assign(_, Rvalue::GlobalLoad { def, by_move, .. }) => (
                    ReadTarget::Global(*def),
                    alias::StorageEffect::of_access(ReadTarget::Global(*def), *by_move).kind,
                ),
                Stmt::Assign(_, Rvalue::StaticLoad { id, by_move, .. }) => (
                    ReadTarget::Static(id.def),
                    alias::StorageEffect::of_access(ReadTarget::Static(id.def), *by_move).kind,
                ),
                Stmt::Assign(_, Rvalue::StorageAddr { target }) => {
                    let target = match target {
                        mir::StorageRef::Global(g) => ReadTarget::Global(g.decl),
                        mir::StorageRef::Static(id) => ReadTarget::Static(id.def),
                    };
                    (target, alias::StorageEffectKind::Read)
                }
                _ => continue,
            };
            // One source statement is one operation: a store whose value
            // derives from a load of the same storage (the read-modify-write
            // lowering of `g.field = v`, or `g op= v`) shares that load's
            // key, so the two halves report once together.
            let rmw_load = match stmt {
                Stmt::GlobalStore { value, .. } | Stmt::StaticStore { value, .. } => {
                    feeding_load_point(body, &defs_of, target, value, point)
                }
                _ => None,
            };
            let op_key = rmw_load.unwrap_or(point);
            // Loads and moves carry their recorded read span; a
            // read-modify-write store adopts its feeding load's span (the
            // same operation's source text); a standalone store has no span
            // of its own, so the active access anchors the report.
            let effect_span = match effect {
                alias::StorageEffectKind::Write => rmw_load.and_then(|load_point| {
                    let span = crate::init::access_span(body, target, load_point, dummy_span());
                    (span.lo < span.hi).then_some(span)
                }),
                _ => {
                    let span = crate::init::access_span(body, target, point, dummy_span());
                    (span.lo < span.hi).then_some(span)
                }
            };
            for access in storage_accesses
                .iter()
                .filter(|a| a.storage == Some(target))
            {
                if !active_at(access, point) || !storage_effect_conflicts(access.kind, effect) {
                    continue;
                }
                if !reported.insert((access.local, op_key)) {
                    continue;
                }
                let name = storage_name(defs, target);
                let effect_word = match effect {
                    alias::StorageEffectKind::Read => "read",
                    alias::StorageEffectKind::Write => "write",
                    alias::StorageEffectKind::Move => "move",
                };
                let message = format!(
                    "conflicting `{effect_word}` and `{}` accesses to program storage `{name}`",
                    access_word(access.kind)
                );
                errors.push(storage_conflict(
                    defs,
                    target,
                    message,
                    "this access is still active",
                    access.span,
                    effect_span,
                ));
            }
        }
    }
}

/// The defining point and statement of each *uniquely* defined local;
/// locals defined more than once are omitted (Phase 45 rev 14). Used to
/// link a read-modify-write store back to the load feeding it.
fn def_points(body: &mir::MirBody) -> HashMap<LocalId, (Point, &Stmt)> {
    let mut out: HashMap<LocalId, (Point, &Stmt)> = HashMap::new();
    let mut ambiguous: HashSet<LocalId> = HashSet::new();
    for (b, block) in body.blocks.iter().enumerate() {
        diag::cancel::checkpoint();
        for (i, stmt) in block.stmts.iter().enumerate() {
            diag::cancel::checkpoint();
            if let Stmt::Assign(local, _) = stmt {
                if out.insert(*local, ((b as u32, i as u32), stmt)).is_some() {
                    ambiguous.insert(*local);
                }
            }
        }
    }
    for local in ambiguous {
        out.remove(&local);
    }
    out
}

/// The point of the load that feeds a read-modify-write store, or `None`
/// for a standalone store (Phase 45 rev 14). Walks the stored value back
/// through synthetic temporaries (MIR `$t`, HIR `$tmp`); a load of the
/// same storage in the store's block links, so the load and store halves
/// of one `g.field = v` statement share one report key. The walk stops at
/// source-level locals: `let t = g; g = t;` is two statements and still
/// reports twice.
fn feeding_load_point(
    body: &mir::MirBody,
    defs_of: &HashMap<LocalId, (Point, &Stmt)>,
    target: ReadTarget,
    value: &Operand,
    store_point: Point,
) -> Option<Point> {
    let mut stack: Vec<LocalId> = vec![operand_local(value)?];
    let mut seen: HashSet<LocalId> = HashSet::new();
    while let Some(local) = stack.pop() {
        diag::cancel::checkpoint();
        if !seen.insert(local) {
            continue;
        }
        let decl = body.locals.iter().find(|l| l.id == local)?;
        if !decl.name.as_ref().starts_with('$') {
            // Source-level locals define their own statements: never link
            // across them.
            continue;
        }
        let &(point, stmt) = defs_of.get(&local)?;
        if point.0 != store_point.0 {
            // Operations never span basic blocks.
            continue;
        }
        if let Stmt::Assign(_, rvalue) = stmt {
            match rvalue {
                Rvalue::GlobalLoad { def, .. } if ReadTarget::Global(*def) == target => {
                    return Some(point);
                }
                Rvalue::StaticLoad { id, .. } if ReadTarget::Static(id.def) == target => {
                    return Some(point);
                }
                _ => {}
            }
            for op in mir::walk::rvalue_operands(rvalue) {
                if let Some(next) = operand_local(op) {
                    stack.push(next);
                }
            }
        }
    }
    None
}

fn collect_accesses(body: &mir::MirBody, fn_live: &FnLive) -> Vec<Access> {
    let mut out = Vec::new();
    for decl in &body.access {
        let kind = match decl.kind {
            HirAccess::Read => AccessKind::Read,
            HirAccess::Write => AccessKind::Write,
            _ => continue,
        };
        let explicit_start = body.blocks.iter().enumerate().find_map(|(b, block)| {
            block
                .stmts
                .iter()
                .position(|s| matches!(s, Stmt::BeginLoan(id) if *id == decl.id))
                .map(|i| (b as u32, i as u32))
        });
        let start = explicit_start
            .or_else(|| fn_live.def_point.get(&decl.local).copied())
            .unwrap_or((0, 0));
        // The region is the liveness of the binding, from its definition (Phase 11 §5.1).
        // A loop-carried region wraps the back edge; as a point set it still ends at the
        // point where the binding is dead, so a write after its last use on a path that
        // leaves the loop is not a conflict (A11-04, Phase 13 rev 6). The block set is kept
        // for a loop-carried access as the fallback of a closure-extended region.
        let mut points = fn_live
            .region_points
            .get(&decl.local)
            .cloned()
            .unwrap_or_default();
        if explicit_start.is_some() {
            points.retain(|&point| def_reaches(body, start, decl.local, point));
        }
        points.insert(start);
        let (end, live_blocks) = if fn_live.loop_carried.contains(&decl.local) {
            (None, Some(live_blocks_of(fn_live, decl.local)))
        } else {
            match fn_live.last_use.get(&decl.local).copied() {
                Some(end) => (Some(end), None),
                None => continue,
            }
        };
        out.push(Access {
            local: decl.local,
            kind,
            base: decl.base,
            path: decl.path.clone(),
            start,
            end,
            live_blocks,
            points: Some(points),
            span: decl.span,
            storage: decl.storage,
            roots: explicit_start.map(|_| view_roots::Roots::at(decl.base, decl.path.clone())),
            reach: None,
            synthetic: false,
            chain: None,
            extended: false,
        });
    }
    out
}

/// The set of basic blocks in which `local` is live, from the block-boundary
/// liveness sets (Phase 13 rev 2). Used as the region of a loop-carried access.
fn live_blocks_of(fn_live: &FnLive, local: LocalId) -> HashSet<BlockId> {
    let mut out = HashSet::new();
    for (block, locals) in fn_live.live_in.iter().chain(fn_live.live_out.iter()) {
        if locals.contains(&local) {
            out.insert(*block);
        }
    }
    out
}

/// The display name of program storage (Phase 45 increment 10, E4506).
fn storage_name(defs: &DefTable, target: ReadTarget) -> String {
    match target {
        ReadTarget::Global(def) | ReadTarget::Static(def) => defs.get(def).name.to_string(),
        ReadTarget::Local(id) => format!("%{id}"),
    }
}

/// The declaration span of program storage (for E4506 notes).
fn storage_span(defs: &DefTable, target: ReadTarget) -> span::Span {
    match target {
        ReadTarget::Global(def) | ReadTarget::Static(def) => defs.get(def).span,
        ReadTarget::Local(_) => dummy_span(),
    }
}

/// The E11xx mode matrix for program storage (Phase 45 increment 10,
/// E4506; phase-12 §5.2 + the E1103 MoveAccess rule): read/read is
/// compatible, a `write` effect conflicts with any active access, a
/// `move` conflicts with any active access, and a `read` conflicts with a
/// `write` access.
fn storage_effect_conflicts(access: AccessKind, effect: alias::StorageEffectKind) -> bool {
    use alias::StorageEffectKind;
    match (access, effect) {
        (AccessKind::Read, StorageEffectKind::Read) => false,
        (AccessKind::Read, StorageEffectKind::Write | StorageEffectKind::Move) => true,
        (AccessKind::Write, _) => true,
    }
}

/// The **E4506** conflict between one program-storage effect and one
/// active storage access: primary at the active access (the anchor of the
/// E11xx matrix), the conflicting effect's span as secondary when it has
/// one, and a note carrying the storage's declaration.
fn storage_conflict(
    defs: &DefTable,
    target: ReadTarget,
    message: String,
    label: &str,
    access_span: span::Span,
    effect_span: Option<span::Span>,
) -> Diagnostic {
    let mut diagnostic = Diagnostic::error("E4506", message).with_primary(access_span, label);
    if let Some(span) = effect_span {
        diagnostic = diagnostic.with_secondary(span);
    }
    let decl_span = storage_span(defs, target);
    if decl_span != access_span && decl_span.lo < decl_span.hi {
        let name = storage_name(defs, target);
        diagnostic = diagnostic.with_note(
            Diagnostic::note(format!("`{name}` is program storage declared here"))
                .with_primary(decl_span, "declared here"),
        );
    }
    diagnostic
}

/// The named binding a local derives from: follow element, field, reference, range and
/// `tail` temporaries back to the first local that is not a compiler temporary (or to the
/// local itself when it is named or has no definition).
fn chain_base(body: &mir::MirBody, local: LocalId) -> LocalId {
    let mut current = local;
    for _ in 0..32 {
        let is_temp = body
            .locals
            .iter()
            .find(|l| l.id == current)
            .is_some_and(|l| l.name.starts_with('$'));
        if !is_temp {
            break;
        }
        let next = body
            .blocks
            .iter()
            .flat_map(|b| b.stmts.iter())
            .find_map(|s| match s {
                Stmt::Assign(dst, Rvalue::Index(Operand::Copy(b) | Operand::Move(b), _, _))
                | Stmt::Assign(dst, Rvalue::Field(Operand::Copy(b) | Operand::Move(b), _, _))
                | Stmt::Assign(
                    dst,
                    Rvalue::AccessRef {
                        base: Operand::Copy(b) | Operand::Move(b),
                        ..
                    },
                )
                | Stmt::Assign(
                    dst,
                    Rvalue::SliceRange {
                        base: Operand::Copy(b) | Operand::Move(b),
                        ..
                    },
                )
                | Stmt::Assign(
                    dst,
                    Rvalue::SliceTail {
                        base: Operand::Copy(b) | Operand::Move(b),
                        ..
                    },
                )
                | Stmt::Assign(dst, Rvalue::Use(Operand::Copy(b) | Operand::Move(b)))
                    if *dst == current =>
                {
                    Some(*b)
                }
                _ => None,
            });
        match next {
            Some(b) => current = b,
            None => break,
        }
    }
    current
}

/// Exact phase delta against the raw body that lowering actually replayed.
/// These passes only append locals and rewrite statements. Any other change
/// makes the body ineligible. A patch records the final length and each
/// inserted statement. All other slots consume the next raw statement.
#[derive(Default, PartialEq)]
struct PhaseDelta {
    locals: Vec<mir::LocalDecl>,
    blocks: Vec<BlockPatch>,
}
#[derive(PartialEq)]
struct BlockPatch {
    index: usize,
    len: usize,
    inserted: Vec<(usize, Stmt)>,
}
impl PhaseDelta {
    fn compatible(raw: &mir::MirBody, phase: &mir::MirBody) -> bool {
        let mir::MirBody {
            return_access,
            async_task,
            owner,
            key,
            name,
            closure,
            capture_tys,
            has_env,
            ret,
            arg_count,
            locals,
            access,
            blocks,
            entry,
            read_spans,
        } = phase;
        if *return_access != raw.return_access
            || *async_task != raw.async_task
            || *owner != raw.owner
            || key != &raw.key
            || name != &raw.name
            || *closure != raw.closure
            || capture_tys != &raw.capture_tys
            || *has_env != raw.has_env
            || *ret != raw.ret
            || *arg_count != raw.arg_count
            || access != &raw.access
            || *entry != raw.entry
            // read_spans only supplies initialization diagnostics, which run fresh.
            || read_spans.len() != raw.read_spans.len()
            || blocks.len() != raw.blocks.len()
            || !locals.starts_with(&raw.locals)
        {
            return false;
        }
        true
    }

    // Compare output slices directly. A replay hit neither rebuilds the
    // patch nor clones any of the inserted drop statements.
    fn matches(&self, raw: &mir::MirBody, phase: &mir::MirBody) -> bool {
        if phase.locals[raw.locals.len()..] != self.locals {
            return false;
        }
        let mut patches = self.blocks.iter().peekable();
        for (i, (before, after)) in raw.blocks.iter().zip(&phase.blocks).enumerate() {
            if before.term != after.term {
                return false;
            }
            if let Some(p) = patches.next_if(|p| p.index == i) {
                if p.len != after.stmts.len() {
                    return false;
                }
                let mut src = 0;
                let mut dst = 0;
                for (pos, stmt) in &p.inserted {
                    let end = src + *pos - dst;
                    if before.stmts.get(src..end) != Some(&after.stmts[dst..*pos])
                        || after.stmts[*pos] != *stmt
                    {
                        return false;
                    }
                    src = end;
                    dst = pos + 1;
                }
                if before.stmts.get(src..src + p.len - dst) != Some(&after.stmts[dst..]) {
                    return false;
                }
            } else if before.stmts != after.stmts {
                return false;
            }
        }
        patches.next().is_none()
    }

    fn between(raw: &mir::MirBody, phase: &mir::MirBody) -> Option<Self> {
        if !Self::compatible(raw, phase) {
            return None;
        }
        let locals = &phase.locals;
        let blocks = &phase.blocks;
        let mut delta = Self {
            locals: locals[raw.locals.len()..].to_vec(),
            blocks: Vec::new(),
        };
        for (index, (before, after)) in raw.blocks.iter().zip(blocks).enumerate() {
            if before.term != after.term {
                return None;
            }
            let mut cursor = 0;
            let mut inserted = Vec::new();
            for (pos, stmt) in after.stmts.iter().enumerate() {
                if before.stmts.get(cursor) == Some(stmt) {
                    cursor += 1;
                } else {
                    inserted.push((pos, stmt.clone()));
                }
            }
            if cursor != before.stmts.len() || !inserted.is_empty() {
                delta.blocks.push(BlockPatch {
                    index,
                    len: after.stmts.len(),
                    inserted,
                });
            }
        }
        Some(delta)
    }
}

type LoanInputs<'a> = (&'a mut LoanCache, &'a HashSet<String>, &'a Mir);

/// One generation per MIR phase. Only publish from a successful build.
/// Candidates must already pass frontend replay and dependency invalidation.
#[derive(Default)]
pub struct LoanCache {
    bodies: HashMap<String, PhaseDelta>,
    seed: view_roots::CallSigs,
    solved: view_roots::CallSigs,
    logical: queries::ReturnAliasMap,
    returned: queries::ReturnAliasMap,
    pub valid: HashSet<String>,
    pub hits: usize,
    pub references: usize,
}

impl LoanCache {
    fn restore(
        &mut self,
        mir: &Mir,
        raw: &Mir,
        candidates: &HashSet<String>,
        sigs: &mut view_roots::CallSigs,
        logical: &queries::ReturnAliasMap,
        returned: &queries::ReturnAliasMap,
    ) {
        self.valid.clear();
        self.hits = 0;
        self.references = 0;
        let mut old = std::mem::take(&mut self.bodies);
        let mut callers: HashMap<&str, Vec<&str>> = HashMap::new();
        let mut dirty = Vec::new();
        for (b, original) in mir.bodies.iter().zip(&raw.bodies) {
            let name = &b.name;
            let previous = old.remove_entry(name);
            let same = candidates.contains(name)
                && previous.as_ref().is_some_and(|(_, d)| {
                    PhaseDelta::compatible(original, b) && d.matches(original, b)
                });
            if same {
                let (key, delta) = previous.unwrap();
                self.bodies.insert(key, delta);
            } else if let Some(delta) = PhaseDelta::between(original, b) {
                self.bodies.insert(name.clone(), delta);
            }
            let mut ok = same
                && b.closure.is_none()
                && self.seed.borrowed.get(name) == sigs.borrowed.get(name)
                && self.seed.tasks.get(name) == sigs.tasks.get(name)
                && self.logical.for_call(name, b.owner) == logical.for_call(name, b.owner)
                && self.returned.for_call(name, b.owner) == returned.for_call(name, b.owner)
                && b.locals.iter().all(|l| {
                    self.seed.task_types.contains(&l.ty) == sigs.task_types.contains(&l.ty)
                        && self.seed.direct_tasks.contains(&l.ty)
                            == sigs.direct_tasks.contains(&l.ty)
                        && self.seed.task_outputs.get(&l.ty) == sigs.task_outputs.get(&l.ty)
                });
            if ok {
                for stmt in b.blocks.iter().flat_map(|bb| &bb.stmts) {
                    let Stmt::Assign(_, rv) = stmt else { continue };
                    match rv {
                        Rvalue::Call {
                            name: target, def, ..
                        } => {
                            // Only specialized summaries can change during iteration.
                            // Ordinary parameter permissions are checked directly below.
                            if sigs.tasks.contains_key(target) || sigs.borrowed.contains_key(target)
                            {
                                callers.entry(target).or_default().push(name);
                            }
                            ok &= self.seed.pushes.contains(target) == sigs.pushes.contains(target)
                                && self.seed.functions.get(def) == sigs.functions.get(def)
                                && self.seed.tasks.get(target) == sigs.tasks.get(target)
                                && self.seed.borrowed.get(target) == sigs.borrowed.get(target);
                        }
                        Rvalue::CallClosure { .. }
                        | Rvalue::ClosureCtor { .. }
                        | Rvalue::ParallelFor { .. }
                        | Rvalue::VirtualCall { .. }
                        | Rvalue::InterfaceCall { .. }
                        | Rvalue::FnAddr { .. } => ok = false,
                        _ => {}
                    }
                }
            }
            if ok {
                self.valid.insert(name.clone());
            } else {
                dirty.push(name.as_str());
            }
        }
        // Phase-local changes (including drop elaboration) can invalidate an
        // entire recursive component even when source fingerprints match.
        while let Some(target) = dirty.pop() {
            for &caller in callers.get(target).into_iter().flatten() {
                if self.valid.remove(caller) {
                    dirty.push(caller);
                }
            }
        }
        self.seed = sigs.clone();
        self.logical = logical.clone();
        self.returned = returned.clone();
        for name in &self.valid {
            if let Some(sig) = self.solved.borrowed.remove(name) {
                sigs.borrowed.insert(name.clone(), sig);
                self.hits += 1;
            }
            if let Some(sig) = self.solved.tasks.remove(name) {
                sigs.tasks.insert(name.clone(), sig);
                self.hits += 1;
            }
        }
    }
}

/// The declared permission of each parameter a callee's result may derive from (Phase 54
/// rev 10, condition 5), for every callee with a body. A value-returning body with no
/// flowing parameter still declares a **library view** when its result is a view of the
/// receiver (Phase 41 rev 16, A41-09): a `read`/`write` result, a `Slice<T>`, or a
/// `Copyable` iterator/aggregate that carries a pointer. The receiver is parameter 0, and
/// the loan permission is its declared access, so `Array.slice`/`iter`/`get` are seen even
/// though their bodies build a fresh wrapper instead of returning the parameter.
fn call_signatures(
    mir: &Mir,
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
    instances: &[ty::StructInstance],
    mut cache: Option<LoanInputs<'_>>,
) -> view_roots::CallSigs {
    // Match the canonical receiver and concrete element type. Scalar pushes
    // and user-defined methods named push must not acquire a loan.
    let pushes = mir
        .bodies
        .iter()
        .filter(|body| {
            body.arg_count == 2
                && tables.library_array.is_some_and(|array| {
                    tables.methods.get(&(array, "push".into())) == Some(&body.owner)
                })
                && matches!(cx.kind(cx.resolve(body.locals[0].ty)),
                ty::TyKind::Struct(def, _) if Some(*def) == tables.library_array)
                && matches!(cx.kind(cx.resolve(body.locals[1].ty)), ty::TyKind::Slice(_))
        })
        .map(|body| body.name.clone())
        .collect();
    let logical_alias = &queries::return_container_loans(mir, &pushes);
    let captures: HashMap<_, BTreeSet<_>> = mir
        .bodies
        .iter()
        .filter(|body| body.async_task.is_some())
        .map(|body| {
            (
                body.key.clone(),
                body.locals
                    .iter()
                    .take(body.arg_count)
                    .enumerate()
                    .filter(|(_, local)| {
                        local.access == HirAccess::Write
                            || !(ty::type_copyable_of(cx, tables, instances, local.ty)
                                && ty::meta::pointer_free_of(cx, tables, instances, local.ty))
                    })
                    .map(|(index, _)| index)
                    .collect(),
            )
        })
        .collect();
    let ret_alias = queries::return_loan_params_seeded(mir, &captures);
    let functions = mir
        .bodies
        .iter()
        .filter(|body| body.closure.is_none())
        .filter_map(|body| {
            let indices = if body.async_task.is_some() || contains_task(cx, tables, body.ret, 0) {
                ret_alias.for_call(&body.name, body.owner)
            } else {
                logical_alias.for_def(body.owner)
            };
            if let Some(indices) = indices {
                // A constructor with no parameter loans is a known fresh
                // array. Unknown roots would mask later pushes of local views.
                if !indices.is_empty()
                    || matches!(cx.kind(cx.resolve(body.ret)),
                        ty::TyKind::Struct(def, _) if Some(*def) == tables.library_array)
                    || body.async_task.is_some()
                    || contains_task(cx, tables, body.ret, 0)
                {
                    let sig = indices
                        .iter()
                        .filter(|&&i| i < body.arg_count)
                        .filter_map(|&i| {
                            body.locals
                                .get(i)
                                .map(|l| (i, view_roots::perm_of_access(l.access)))
                        })
                        .collect();
                    return Some((body.owner, sig));
                }
            }
            if body.arg_count == 0 {
                return None;
            }
            if !ty::meta::returns_receiver_view(cx, tables, instances, body.owner, body.ret) {
                return None;
            }
            let perm = view_roots::perm_of_access(body.locals[0].access);
            Some((body.owner, vec![(0, perm)]))
        })
        .collect();
    let closures = mir
        .bodies
        .iter()
        .filter_map(|body| {
            let id = body.closure?;
            if body.async_task.is_some() {
                return Some((id, (Vec::new(), true)));
            }
            let ret = ret_alias.closure_ret(id)?;
            let parameters = ret
                .params
                .iter()
                .filter_map(|&i| {
                    body.locals
                        .get(i)
                        .map(|l| (i, view_roots::perm_of_access(l.access)))
                })
                .collect();
            Some((id, (parameters, ret.returns_capture)))
        })
        .collect();
    fn contains_qualified_output(cx: &ty::TyCtx, ty: ty::TyId) -> bool {
        let mut seen = HashSet::new();
        let mut pending = vec![ty];
        while let Some(ty) = pending.pop() {
            let ty = cx.resolve(ty);
            if !seen.insert(ty) {
                continue;
            }
            match cx.kind(ty) {
                ty::TyKind::QualifiedOutput(..) => return true,
                ty::TyKind::Struct(_, args)
                | ty::TyKind::Class(_, args)
                | ty::TyKind::Enum(_, args)
                | ty::TyKind::Interface(_, args) => pending.extend(args.types().iter().copied()),
                ty::TyKind::Tuple(types) => pending.extend(types.iter().copied()),
                ty::TyKind::Func(sig) => {
                    pending.extend(sig.params.iter().copied());
                    pending.push(sig.ret);
                }
                ty::TyKind::Optional(inner)
                | ty::TyKind::Slice(inner)
                | ty::TyKind::OwnedSlice(inner)
                | ty::TyKind::Ptr(inner)
                | ty::TyKind::NonNull(inner)
                | ty::TyKind::Pinned(inner)
                | ty::TyKind::Awaited(inner)
                | ty::TyKind::PackElement(inner, _)
                | ty::TyKind::Array(inner, _) => pending.push(*inner),
                ty::TyKind::Result(ok, err) => pending.extend([*ok, *err]),
                _ => {}
            }
        }
        false
    }
    let mut sigs = view_roots::CallSigs {
        pushes,
        functions,
        closures,
        ..Default::default()
    };
    for body in &mir.bodies {
        if body.async_task.is_none()
            && body.closure.is_none()
            && matches!(
                body.return_access,
                Some(ast::Access::Read | ast::Access::Write)
            )
            // Existing receiver-path accessors retain their canonical field-place
            // contract. This extra summary transports Task/qualified outputs.
            && (body.locals.iter().any(|local| {
                contains_task(cx, tables, local.ty, 0)
                    || contains_qualified_output(cx, local.ty)
            }) || body.blocks.iter().flat_map(|block| &block.stmts).any(|stmt| {
                matches!(stmt, Stmt::Assign(_, Rvalue::Call { def, output_access: Some(_), .. })
                    if !tables.fn_ret_access.contains_key(def))
            }))
        {
            sigs.borrowed
                .insert(body.name.clone(), view_roots::BorrowSig::default());
        }
        for local in &body.locals {
            if let Some(output) = ty::task_output_info(cx, tables, local.ty) {
                sigs.direct_tasks.insert(local.ty);
                if let Some(access) = output.access {
                    sigs.task_outputs.insert(
                        local.ty,
                        match access {
                            ast::Access::Write => view_roots::Perm::Write,
                            ast::Access::Read => view_roots::Perm::Read,
                            ast::Access::Move => view_roots::Perm::Own,
                        },
                    );
                }
            }
        }
        sigs.task_types.extend(
            body.locals
                .iter()
                .filter(|local| contains_task(cx, tables, local.ty, 0))
                .map(|local| local.ty),
        );
        if body.async_task.is_some() || contains_task(cx, tables, body.ret, 0) {
            let mut sig = view_roots::TaskSig::default();
            if let Some(indices) = captures.get(&body.key) {
                sig.params.extend(
                    indices
                        .iter()
                        .map(|&i| (i, view_roots::perm_of_access(body.locals[i].access))),
                );
            }
            if body.async_task.is_some() {
                sig.captures = task_capture_modes(mir, body, cx, tables, instances);
            }
            if let Some(id) = body.closure {
                sigs.task_closures.insert(id, sig);
            } else {
                sigs.tasks.insert(body.name.clone(), sig);
            }
        }
    }
    // Reuse the canonical root transfer to specialize factory summaries. These
    // maps contain only parameter/capture indices and permissions: a finite lattice.
    let reference = (cfg!(test) || std::env::var_os("TN_VERIFY_SEMANTIC_CACHE").is_some())
        .then(|| sigs.clone());
    if let Some((state, names, raw)) = &mut cache {
        state.restore(mir, raw, names, &mut sigs, logical_alias, &ret_alias);
    }
    specialize_signatures(
        mir,
        logical_alias,
        cx,
        tables,
        instances,
        &ret_alias,
        &mut sigs,
        false,
        cache.as_ref().map(|(c, _, _)| &c.valid),
    );
    if let Some((state, _, _)) = cache {
        state.solved = sigs.clone();
    }
    if let Some(mut expected) = reference {
        specialize_signatures(
            mir,
            logical_alias,
            cx,
            tables,
            instances,
            &ret_alias,
            &mut expected,
            true,
            None,
        );
        assert_eq!(sigs.borrowed, expected.borrowed);
        assert_eq!(sigs.tasks, expected.tasks);
        assert_eq!(sigs.task_closures, expected.task_closures);
    }
    sigs
}

#[allow(clippy::too_many_arguments)]
fn specialize_signatures(
    mir: &Mir,
    logical_alias: &queries::ReturnAliasMap,
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
    instances: &[ty::StructInstance],
    ret_alias: &queries::ReturnAliasMap,
    sigs: &mut view_roots::CallSigs,
    all: bool,
    valid: Option<&HashSet<String>>,
) {
    // Only borrowed, tasks and task_closures change during this fixed point.
    // Direct calls consult the concrete symbol. A closure call may consult
    // any lifted task, so wake all such callers on a closure change.
    let mut callers: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut indirect = Vec::new();
    let mut pending = vec![false; mir.bodies.len()];
    for (index, body) in mir.bodies.iter().enumerate() {
        diag::cancel::checkpoint();
        if !sigs.borrowed.contains_key(&body.name)
            && !body.closure.map_or_else(
                || sigs.tasks.contains_key(&body.name),
                |id| sigs.task_closures.contains_key(&id),
            )
        {
            continue;
        }
        pending[index] = !valid.is_some_and(|v| v.contains(&body.name));
        for stmt in body.blocks.iter().flat_map(|block| &block.stmts) {
            match stmt {
                Stmt::Assign(_, Rvalue::Call { name, .. }) => {
                    callers.entry(name).or_default().push(index)
                }
                Stmt::Assign(_, Rvalue::CallClosure { .. }) => indirect.push(index),
                _ => {}
            }
        }
    }
    loop {
        let mut changed = false;
        let snapshot = sigs.clone();
        let active = std::mem::replace(&mut pending, vec![false; mir.bodies.len()]);
        for (index, body) in mir.bodies.iter().enumerate() {
            if !all && !active[index] {
                continue;
            }
            let mut schedule = |closure: bool| {
                // Revisit the producer too: widening reads its prior summary.
                pending[index] = true;
                let readers = if closure {
                    Some(&indirect)
                } else {
                    callers.get(body.name.as_str())
                };
                for &caller in readers.into_iter().flatten() {
                    pending[caller] = true;
                }
            };
            let existing = match body.closure {
                Some(id) => snapshot.task_closures.get(&id),
                None => snapshot.tasks.get(&body.name),
            };
            let borrowed = snapshot.borrowed.get(&body.name);
            if existing.is_none() && borrowed.is_none() {
                continue;
            }
            let env: Vec<_> = body
                .capture_tys
                .iter()
                .enumerate()
                .map(|(index, _)| {
                    Roots::owner(TASK_CAPTURE_ROOT + index as u32, view_roots::Perm::Write)
                })
                .collect();
            let owners = body
                .locals
                .iter()
                .filter(|local| {
                    ty::needs_drop_of(cx, tables, instances, local.ty)
                        && !contains_slice(cx, tables, local.ty, 0, false)
                })
                .map(|local| local.id)
                .collect();
            let roots = view_roots::analyze_env(
                body,
                &view_candidates(body, cx),
                &snapshot,
                &env,
                &copy_locals(body, cx, tables, instances),
                &owners,
                &value_kinds(body, cx, tables, instances),
            );
            let returned_roots = roots.returns(body);
            if let Some(existing) = borrowed {
                let mut next = existing.clone();
                let output = match body.return_access {
                    Some(ast::Access::Write) => view_roots::Perm::Write,
                    _ => view_roots::Perm::Read,
                };
                for (_, _, returned) in &returned_roots {
                    if returned.unknown {
                        if let Some(indices) = logical_alias.for_call(&body.name, body.owner) {
                            for &index in indices.iter().filter(|&&index| index < body.arg_count) {
                                let permission = view_roots::borrow_perm(
                                    view_roots::perm_of_access(body.locals[index].access),
                                    output,
                                );
                                next.add_param(index, Vec::new(), permission, true);
                            }
                        }
                    }
                    for (root, path) in &returned.set {
                        let index = *root as usize;
                        if index >= body.arg_count {
                            continue;
                        }
                        let permission = view_roots::borrow_perm(returned.perm, output);
                        next.add_param(
                            index,
                            path.clone(),
                            permission,
                            returned.broad.contains(root),
                        );
                        if returned.task_result
                            && ty::task_output(cx, tables, body.locals[index].ty).is_some()
                            && returned.after_await.contains_key(&(*root, path.clone()))
                        {
                            next.awaited.insert(index);
                        }
                    }
                }
                if &next != existing {
                    changed = true;
                    schedule(false);
                    sigs.borrowed.insert(body.name.clone(), next);
                }
            }
            let Some(existing) = existing else {
                continue;
            };
            let mut next = existing.clone();
            for (_, _, returned) in returned_roots {
                let pending = body.async_task.is_none();
                if pending {
                    if returned.loans.is_empty() {
                        for (root, _) in &returned.set {
                            if let Some(local) = body
                                .locals
                                .get(*root as usize)
                                .filter(|_| (*root as usize) < body.arg_count)
                            {
                                if contains_task(cx, tables, local.ty, 0) {
                                    next.params
                                        .entry(*root as usize)
                                        .or_insert(view_roots::perm_of_access(local.access));
                                    next.forwarded_params.insert(*root as usize);
                                }
                            }
                        }
                    }
                    add_task_signature_roots(&mut next, &returned.loans, false, body.arg_count);
                    add_task_signature_roots(
                        &mut next,
                        &returned.after_await,
                        true,
                        body.arg_count,
                    );
                } else if holds_slice(cx, tables, body.ret, 0)
                    || body
                        .async_task
                        .and_then(|task| ty::task_output_info(cx, tables, task))
                        .is_some_and(|output| output.access.is_some())
                {
                    let output_mode = body
                        .async_task
                        .and_then(|task| ty::task_output_info(cx, tables, task))
                        .and_then(|output| output.access)
                        .map(|access| match access {
                            ast::Access::Write => view_roots::Perm::Write,
                            ast::Access::Read => view_roots::Perm::Read,
                            ast::Access::Move => view_roots::Perm::Own,
                        })
                        .unwrap_or(view_roots::Perm::Read);
                    let result = if contains_task(cx, tables, body.ret, 0) {
                        returned.loans.clone()
                    } else {
                        returned
                            .set
                            .iter()
                            .cloned()
                            .map(|root| (root, output_mode))
                            .collect()
                    };
                    add_task_signature_roots(&mut next, &result, true, body.arg_count);
                }
                if returned.unknown {
                    // Preserve the existing conservative parameter fallback at
                    // opaque boundaries; known empty factories remain empty.
                    let aliases = if pending { ret_alias } else { logical_alias };
                    if let Some(indices) = aliases.for_call(&body.name, body.owner) {
                        for &index in indices {
                            if let Some(local) =
                                body.locals.get(index).filter(|_| index < body.arg_count)
                            {
                                let mode = if pending {
                                    view_roots::perm_of_access(local.access)
                                } else {
                                    view_roots::Perm::Read
                                };
                                let map = if pending {
                                    &mut next.params
                                } else {
                                    &mut next.result_params
                                };
                                map.entry(index)
                                    .and_modify(|p| *p = (*p).max(mode))
                                    .or_insert(mode);
                            }
                        }
                    }
                }
            }
            if &next != existing {
                changed = true;
                schedule(body.closure.is_some());
                if let Some(id) = body.closure {
                    sigs.task_closures.insert(id, next);
                } else {
                    sigs.tasks.insert(body.name.clone(), next);
                }
            }
        }
        if !changed {
            break;
        }
    }
}

const TASK_CAPTURE_ROOT: u32 = 1 << 31;

fn add_task_signature_roots(
    sig: &mut view_roots::TaskSig,
    roots: &std::collections::BTreeMap<view_roots::Root, view_roots::Perm>,
    result: bool,
    params: usize,
) {
    for ((root, _), permission) in roots {
        let (index, captured) = if *root >= TASK_CAPTURE_ROOT {
            ((*root - TASK_CAPTURE_ROOT) as usize, true)
        } else if (*root as usize) < params {
            (*root as usize, false)
        } else {
            continue;
        };
        let target = match (result, captured) {
            (false, false) => &mut sig.params,
            (false, true) => &mut sig.captures,
            (true, false) => &mut sig.result_params,
            (true, true) => &mut sig.result_captures,
        };
        target
            .entry(index)
            .and_modify(|p| *p = (*p).max(*permission))
            .or_insert(*permission);
    }
}

fn contains_task(cx: &ty::TyCtx, tables: &ty::TypeTables, t: ty::TyId, _depth: usize) -> bool {
    let mut visited = HashSet::new();
    let mut work = vec![t];
    while let Some(t) = work.pop() {
        diag::cancel::checkpoint();
        let t = cx.resolve(t);
        if !visited.insert(t) {
            continue;
        }
        if ty::task_output(cx, tables, t).is_some() {
            return true;
        }
        match cx.kind(t) {
            ty::TyKind::Array(t, _)
            | ty::TyKind::Optional(t)
            | ty::TyKind::OwnedSlice(t)
            | ty::TyKind::Slice(t)
            | ty::TyKind::QualifiedOutput(t, _) => work.push(*t),
            ty::TyKind::Tuple(ts) => work.extend(ts),
            ty::TyKind::Result(a, b) => work.extend([*a, *b]),
            ty::TyKind::Struct(def, args) => {
                if let Some(fields) = tables.struct_instance_fields.get(&(
                    *def,
                    args.types.clone(),
                    args.consts.clone(),
                )) {
                    work.extend(fields);
                } else if let Some(fields) = tables.struct_fields.get(def) {
                    work.extend(fields.iter().map(|(_, _, t)| *t));
                }
            }
            ty::TyKind::Enum(def, args) => {
                if let Some(payloads) =
                    tables
                        .enum_payloads
                        .get(&(*def, args.types.clone(), args.consts.clone()))
                {
                    work.extend(payloads.iter().flatten());
                } else if let Some(variants) = tables.enum_variants.get(def) {
                    for variant in variants {
                        if let Some(fields) = tables.variant_tys.get(variant) {
                            work.extend(fields);
                        }
                    }
                }
            }
            ty::TyKind::Param(_) => return true,
            _ => {}
        }
    }
    false
}

fn task_capture_modes(
    mir: &Mir,
    body: &mir::MirBody,
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
    instances: &[ty::StructInstance],
) -> std::collections::BTreeMap<usize, view_roots::Perm> {
    use view_roots::Perm;
    let mut modes = std::collections::BTreeMap::new();
    let mut sources: HashMap<LocalId, BTreeSet<usize>> = HashMap::new();
    for block in &body.blocks {
        for stmt in &block.stmts {
            if let Stmt::Assign(local, rv) = stmt {
                let entry = match rv {
                    Rvalue::EnvLoad { index, by_ref, ty }
                        if *by_ref
                            || !(ty::type_copyable_of(cx, tables, instances, *ty)
                                && ty::meta::pointer_free_of(cx, tables, instances, *ty)) =>
                    {
                        Some((*index, Perm::Read))
                    }
                    Rvalue::EnvAddr { index, .. } => Some((*index, Perm::Read)),
                    Rvalue::CaptureTake { index, .. } => Some((*index, Perm::Own)),
                    _ => None,
                };
                if let Some((index, mode)) = entry {
                    sources.insert(*local, BTreeSet::from([index as usize]));
                    modes.insert(index as usize, mode);
                }
            }
        }
    }
    loop {
        let before = sources.clone();
        for block in &body.blocks {
            for stmt in &block.stmts {
                if let Stmt::Assign(
                    dst,
                    rv @ (Rvalue::Use(_)
                    | Rvalue::Field(..)
                    | Rvalue::AccessRef { .. }
                    | Rvalue::AccessIndexRef { .. }
                    | Rvalue::Index(..)),
                ) = stmt
                {
                    for op in mir::walk::rvalue_operands(rv) {
                        if let Some(local) = operand_local(op) {
                            sources
                                .entry(*dst)
                                .or_default()
                                .extend(before.get(&local).into_iter().flatten());
                        }
                    }
                }
            }
        }
        if before == sources {
            break;
        }
    }
    let parameters: HashMap<_, _> = mir
        .bodies
        .iter()
        .filter(|b| b.closure.is_none())
        .map(|b| {
            (
                b.name.as_str(),
                b.locals
                    .iter()
                    .take(b.arg_count)
                    .map(|l| l.access)
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    for block in &body.blocks {
        for stmt in &block.stmts {
            let mut written = Vec::new();
            match stmt {
                Stmt::StoreEnv {
                    index,
                    by_ref: true,
                    ..
                } => {
                    modes.insert(*index as usize, Perm::Write);
                }
                Stmt::StoreField { base, .. } | Stmt::StoreTupleField { base, .. } => {
                    written.push(*base)
                }
                Stmt::Assign(
                    _,
                    Rvalue::IndexSet { base, .. }
                    | Rvalue::AccessRef {
                        base,
                        kind: HirAccess::Write,
                        ..
                    },
                ) => written.extend(operand_local(base)),
                Stmt::Assign(_, Rvalue::Call { name, args, .. }) => {
                    if let Some(params) = parameters.get(name.as_str()) {
                        written.extend(
                            args.iter()
                                .zip(params)
                                .filter(|(_, p)| **p == HirAccess::Write)
                                .filter_map(|(op, _)| operand_local(op)),
                        );
                    }
                }
                _ => {}
            }
            for local in written {
                for index in sources.get(&local).into_iter().flatten() {
                    modes.insert(*index, Perm::Write);
                }
            }
        }
    }
    modes
}

/// The locals that may carry a view's roots: every non-scalar local.
fn view_candidates(body: &mir::MirBody, cx: &ty::TyCtx) -> HashSet<LocalId> {
    body.locals
        .iter()
        .filter(|l| {
            !matches!(
                cx.kind(cx.resolve(l.ty)),
                ty::TyKind::Bool
                    | ty::TyKind::Int(_)
                    | ty::TyKind::Uint(_)
                    | ty::TyKind::Float(_)
                    | ty::TyKind::Char
                    | ty::TyKind::Unit
                    | ty::TyKind::Never
            )
        })
        .map(|l| l.id)
        .collect()
}

/// The locals whose type is `Copyable`: MIR lowers a copy of one as `Operand::Move`,
/// and the ownership analysis treats that `Move` as a copy. The view-root transfer
/// needs the same distinction, or a copy of an owned view looks like an ownership
/// transfer and becomes a new root (Phase 54 rev 9, condition 3).
pub fn copy_locals(
    body: &mir::MirBody,
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
    instances: &[ty::StructInstance],
) -> HashSet<LocalId> {
    body.locals
        .iter()
        // A compiler temporary is a single-use rvalue: assigning it into a binding
        // transfers ownership, it does not alias (a literal's `$t`, a call's result
        // already derives through the call rule). Only a named copy can alias a
        // value the program can still use.
        .filter(|l| !l.name.as_ref().starts_with('$'))
        .filter(|l| ty::type_copyable_of(cx, tables, instances, l.ty))
        .map(|l| l.id)
        .collect()
}

/// Values whose own slot is copied/transferred by consumption, rather than borrowed.
/// A managed handle may still carry external roots; the transfer keeps those.
fn value_kinds(
    body: &mir::MirBody,
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
    instances: &[ty::StructInstance],
) -> HashMap<LocalId, view_roots::ValueKind> {
    body.locals
        .iter()
        .filter_map(|l| {
            if ty::type_copyable_of(cx, tables, instances, l.ty)
                && ty::meta::pointer_free_of(cx, tables, instances, l.ty)
            {
                Some((l.id, view_roots::ValueKind::Independent))
            } else if matches!(
                cx.kind(cx.resolve(l.ty)),
                ty::TyKind::Interface(..) | ty::TyKind::Class(..)
            ) && matches!(l.access, HirAccess::Owned | HirAccess::Move)
            {
                Some((l.id, view_roots::ValueKind::ManagedHandle))
            } else {
                None
            }
        })
        .collect()
}

/// Whether `view` is used after `point` along some path before it is assigned again. Drops
/// and scope markers do not count as uses: a view is only read or written by a real use.
fn used_after(body: &mir::MirBody, view: LocalId, point: Point) -> bool {
    let real_use = |stmt: &Stmt| {
        !matches!(
            stmt,
            Stmt::Drop(_) | Stmt::DropOld(_) | Stmt::DropIfFlag { .. } | Stmt::ScopeEnd(_)
        ) && stmt_uses(stmt, view)
    };
    // Scans a block from `from`: Some(true) on a use, Some(false) on a redefinition, and
    // None when control falls through to the successors.
    let scan = |block: BlockId, from: usize| -> Option<bool> {
        let data = &body.blocks[block as usize];
        for stmt in data.stmts.iter().skip(from) {
            diag::cancel::checkpoint();
            if real_use(stmt) {
                return Some(true);
            }
            if matches!(stmt, Stmt::Assign(d, _) if *d == view) {
                return Some(false);
            }
        }
        // A returned use is the return check's escape (E5410), not a use after the scope.
        None
    };
    if let Some(result) = scan(point.0, point.1 as usize) {
        return result;
    }
    let mut visited = HashSet::new();
    let mut work: Vec<BlockId> = cfg::successors(&body.blocks[point.0 as usize]);
    while let Some(block) = work.pop() {
        diag::cancel::checkpoint();
        if !visited.insert(block) {
            continue;
        }
        match scan(block, 0) {
            Some(result) => {
                if result {
                    return true;
                }
            }
            None => work.extend(cfg::successors(&body.blocks[block as usize])),
        }
    }
    false
}

/// Scope ends (Phase 54 rev 9, condition 7 (b)), checked on the drop-elaborated MIR, where an
/// owner's scope end is its drop obligation (`Stmt::Drop` / `Stmt::DropIfFlag`). A view of the
/// owner that is still live at that point outlives the owner's scope: E5410. A returned view
/// is the return check's escape, so the return terminator's own use is not reported here.
pub fn check_scope_escapes(
    mir: &Mir,
    liveness: &MirLiveness,
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
    instances: &[ty::StructInstance],
) -> Vec<Diagnostic> {
    check_scope_escapes_cached(mir, liveness, cx, tables, instances, None)
}
#[allow(clippy::too_many_arguments)]
pub fn check_scope_escapes_cached(
    mir: &Mir,
    liveness: &MirLiveness,
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
    instances: &[ty::StructInstance],
    mut cache: Option<LoanInputs<'_>>,
) -> Vec<Diagnostic> {
    let call_sigs = call_signatures(
        mir,
        cx,
        tables,
        instances,
        cache.as_mut().map(|(c, n, raw)| (&mut **c, *n, *raw)),
    );

    let closures = closure_env(mir, liveness, cx, &call_sigs, tables, instances);

    let mut errors = Vec::new();
    for body in &mir.bodies {
        diag::cancel::checkpoint();
        if !body
            .blocks
            .iter()
            .flat_map(|block| &block.stmts)
            .any(|stmt| matches!(stmt, Stmt::ScopeEnd(_)))
        {
            continue;
        }
        if let Some((state, _, _)) = &mut cache {
            if state.valid.contains(&body.name) {
                state.references += 1;
                continue;
            }
        }
        let closure = body.closure.and_then(|c| closures.get(&c));
        let params: HashSet<LocalId> = body
            .locals
            .iter()
            .take(body.arg_count)
            .map(|l| l.id)
            .collect();
        // A body whose locals are all scalar cannot hold a view, so there is no
        // scope escape to find; skipping the dataflow keeps a deeply nested
        // scalar expression chain from paying it per block (A03-18).
        let candidates = view_candidates(body, cx);
        if candidates.is_empty() {
            continue;
        }
        let owners: HashSet<LocalId> = body
            .locals
            .iter()
            .filter(|l| {
                ty::needs_drop_of(cx, tables, instances, l.ty)
                    && !contains_slice(cx, tables, l.ty, 0, false)
            })
            .map(|l| l.id)
            .collect();
        let views = view_roots::analyze_env(
            body,
            &candidates,
            &call_sigs,
            closure_roots(closure),
            &copy_locals(body, cx, tables, instances),
            &owners,
            &value_kinds(body, cx, tables, instances),
        );
        // The locals that can hold a slice, computed once per body (CR-ty-11).
        let mut slice_holders: HashSet<LocalId> = body
            .locals
            .iter()
            .filter(|l| holds_slice(cx, tables, l.ty, 0))
            .map(|l| l.id)
            .collect();
        for stmt in body.blocks.iter().flat_map(|block| &block.stmts) {
            if let Stmt::Assign(local, Rvalue::AsyncScopeEnter) = stmt {
                slice_holders.insert(*local);
            }
        }
        for (block_index, block) in body.blocks.iter().enumerate() {
            diag::cancel::checkpoint();
            let block_id = block_index as BlockId;
            if !block
                .stmts
                .iter()
                .any(|stmt| matches!(stmt, Stmt::ScopeEnd(_)))
            {
                continue;
            }
            // One replay of the block: the state before each `ScopeEnd`.
            views.for_each_state_before(body, block_id, |stmt_index, state| {
                // The owner's scope end is its ScopeEnd marker (Phase 54 rev 9, condition 7 (b)).
                let owner = match &block.stmts[stmt_index] {
                    Stmt::ScopeEnd(local) => *local,
                    _ => return,
                };
                if params.contains(&owner) {
                    return;
                }
                let point = (block_id, stmt_index as u32);
                for (view, roots) in state {
                    // Only a value that can hold a slice is a view: a pointer copied out of an
                    // owner (`NonNull`, a handle) is not, and does not outlive the owner.
                    if (!slice_holders.contains(view)
                        && roots.loans.is_empty()
                        && roots.after_await.is_empty())
                        || *view == owner
                        || !roots.set.iter().any(|(root, _)| *root == owner)
                    {
                        continue;
                    }
                    if let Terminator::Return(Some(op)) = &block.term {
                        if operand_local(op) == Some(*view) {
                            continue;
                        }
                    }
                    if !used_after(body, *view, point) {
                        continue;
                    }
                    errors.push(
                        Diagnostic::error("E5410", "a view outlives the scope of its owner")
                            .with_primary(
                                local_span_of(body, *view),
                                "this view is used after its owner's scope ends",
                            )
                            .with_secondary(local_span_of(body, owner)),
                    );
                }
            });
        }
    }
    errors
}

fn local_span_of(body: &mir::MirBody, local: LocalId) -> span::Span {
    body.locals
        .iter()
        .find(|l| l.id == local)
        .map(|l| l.span)
        .unwrap_or_else(dummy_span)
}

fn check_conflicts(
    accesses: &[Access],
    groups: &HandleGroups,
    defs: &DefTable,
    errors: &mut Vec<Diagnostic>,
) {
    for i in 0..accesses.len() {
        diag::cancel::checkpoint();
        for j in (i + 1)..accesses.len() {
            diag::cancel::checkpoint();
            let a = &accesses[i];
            let b = &accesses[j];
            if (a.synthetic || b.synthetic) && a.local == b.local {
                continue;
            }
            // Accesses of one binding's chain (`grid[0][1]` and `grid` itself) are one sequence:
            // a write through an element of a binding is a use of that binding, not a conflict.
            if a.synthetic && b.synthetic && a.chain.is_some() && a.chain == b.chain {
                continue;
            }
            // Storage accesses overlap by `StorageId` identity; a storage
            // access and a local place never overlap (Phase 45 increment
            // 10, E4506).
            let storage_pair = match (a.storage, b.storage) {
                (Some(_), None) | (None, Some(_)) => continue,
                (Some(sa), Some(sb)) if sa == sb => Some(sa),
                (Some(_), Some(_)) => continue,
                (None, None) => {
                    if !access_places_overlap(a, b, groups)
                        || !regions_overlap(a, b)
                        || (a.kind == AccessKind::Read && b.kind == AccessKind::Read)
                    {
                        continue;
                    }
                    let (code, message) =
                        if a.kind == AccessKind::Write && b.kind == AccessKind::Write {
                            ("E1102", "conflicting `write` accesses")
                        } else {
                            ("E1101", "conflicting `read` and `write` accesses")
                        };
                    errors.push(
                        Diagnostic::error(code, message)
                            .with_primary(a.span, "this access is still active")
                            .with_secondary(b.span),
                    );
                    continue;
                }
            };
            if !regions_overlap(a, b) || (a.kind == AccessKind::Read && b.kind == AccessKind::Read)
            {
                continue;
            }
            let target = storage_pair.expect("storage pair");
            let name = storage_name(defs, target);
            let (ka, kb) = (access_word(a.kind), access_word(b.kind));
            errors.push(
                Diagnostic::error(
                    "E4506",
                    format!("conflicting `{ka}` and `{kb}` accesses to program storage `{name}`"),
                )
                .with_primary(a.span, "this access is still active")
                .with_secondary(b.span),
            );
        }
    }
}

/// The backtick-free mode word for an access kind (E4506 messages).
fn access_word(kind: AccessKind) -> &'static str {
    match kind {
        AccessKind::Read => "read",
        AccessKind::Write => "write",
    }
}

/// Whether two accesses act on the same storage. A view access compares root
/// sets (an unresolved root overlaps everything); a plain access keeps the
/// base and path comparison.
fn access_places_overlap(a: &Access, b: &Access, groups: &HandleGroups) -> bool {
    if a.roots.is_none() && b.roots.is_none() {
        return places_overlap(a.base, &a.path, b.base, &b.path, groups);
    }
    let ra = a
        .roots
        .clone()
        .unwrap_or_else(|| Roots::at(a.base, a.path.clone()));
    let rb = b
        .roots
        .clone()
        .unwrap_or_else(|| Roots::at(b.base, b.path.clone()));
    ra.unknown
        || rb.unknown
        || ra.set.iter().any(|(la, pa)| {
            rb.set
                .iter()
                .any(|(lb, pb)| la == lb && alias::paths_overlap(pa, pb))
        })
}

/// Whether `access`'s region covers block `block`.
fn covers_block(access: &Access, block: BlockId) -> bool {
    match (&access.points, &access.live_blocks) {
        (None, Some(blocks)) => blocks.contains(&block),
        _ => block_span_hits(access, &HashSet::from([block])),
    }
}

/// Whether `point` is in the region of `access`: its point set when it has one, else its
/// block set (a closure-extended loop-carried region), else its linear interval.
fn in_region(access: &Access, point: Point) -> bool {
    match (&access.points, &access.live_blocks) {
        (Some(points), _) => points.contains(&point),
        (None, Some(blocks)) => blocks.contains(&point.0),
        (None, None) => interval_contains(access, point),
    }
}

fn regions_overlap(a: &Access, b: &Access) -> bool {
    // A view reaching a block through a branch or a back edge overlaps any access
    // whose region covers that block (Phase 54 rev 9, condition 3).
    if let Some(reach) = &a.reach {
        if reach.iter().any(|&block| covers_block(b, block)) {
            return true;
        }
    }
    if let Some(reach) = &b.reach {
        if reach.iter().any(|&block| covers_block(a, block)) {
            return true;
        }
    }
    let a_end = a.end.unwrap_or((u32::MAX, u32::MAX));
    let b_end = b.end.unwrap_or((u32::MAX, u32::MAX));
    // A synthesized view copy that is the last use of its source meets the
    // source's next binding at one point: a use happens before the definition in
    // the same statement, so the shared point is not an overlap. The synthetic
    // side is linear by construction; the binding it feeds may be loop-carried
    // (its `end` is the whole loop), which is why the check is on the synthetic
    // side only.
    let linear_synthetic =
        (a.synthetic && a.live_blocks.is_none()) || (b.synthetic && b.live_blocks.is_none());
    if linear_synthetic
        && ((a_end == b.start && a.start != b.start) || (b_end == a.start && b.start != a.start))
    {
        return false;
    }
    match (&a.points, &b.points) {
        // Two exact regions overlap iff some point is live in both.
        (Some(pa), Some(pb)) => pa.iter().any(|p| pb.contains(p)),
        (Some(pa), None) => pa.iter().any(|&p| in_region(b, p)),
        (None, Some(pb)) => pb.iter().any(|&p| in_region(a, p)),
        (None, None) => match (&a.live_blocks, &b.live_blocks) {
            // Both wrap a back edge: they overlap iff they share a live block.
            (Some(ba), Some(bb)) => ba.iter().any(|block| bb.contains(block)),
            // One wraps, one is a linear interval: overlap iff the interval's
            // block span intersects the wrapping access's live blocks.
            (Some(ba), None) => block_span_hits(b, ba),
            (None, Some(bb)) => block_span_hits(a, bb),
            (None, None) => a.start <= b_end && b.start <= a_end,
        },
    }
}

/// Whether `point` lies in the linear interval `start..=end` of `access`.
fn interval_contains(access: &Access, point: Point) -> bool {
    access.start <= point && point <= access.end.unwrap_or((u32::MAX, u32::MAX))
}

/// Whether the linear interval of `access` (`start..=end`) covers any block in
/// `blocks`. `access` here is non-loop-carried, so `end` is always `Some`.
fn block_span_hits(access: &Access, blocks: &HashSet<BlockId>) -> bool {
    if let Some(points) = &access.points {
        return points.iter().any(|point| blocks.contains(&point.0));
    }
    let end = access.end.unwrap_or((u32::MAX, u32::MAX));
    blocks
        .iter()
        .any(|&block| access.start.0 <= block && block <= end.0)
}

/// Whether `stmt` reads `local` (an operand, or the base of a field store).
fn stmt_uses(stmt: &Stmt, local: LocalId) -> bool {
    mir::walk::stmt_operands(stmt)
        .iter()
        .any(|op| matches!(op, Operand::Copy(l) | Operand::Move(l) if *l == local))
        || matches!(
            stmt,
            Stmt::StoreField { base, .. } | Stmt::StoreTupleField { base, .. } if *base == local
        )
}

fn term_uses(term: &Terminator, local: LocalId) -> bool {
    match term {
        Terminator::Branch { cond, .. } => {
            matches!(cond, Operand::Copy(l) | Operand::Move(l) if *l == local)
        }
        Terminator::Return(Some(op)) => {
            matches!(op, Operand::Copy(l) | Operand::Move(l) if *l == local)
        }
        _ => false,
    }
}

/// The blocks, reached from the end of `from`, in which `local` is used before it
/// is assigned again. Propagation stops at a block that assigns `local`; that
/// block is included only when it also uses it.
fn reached_uses(body: &mir::MirBody, from: BlockId, local: LocalId) -> HashSet<BlockId> {
    let mut found = HashSet::new();
    let mut visited = HashSet::new();
    let mut work: Vec<BlockId> = cfg::successors(&body.blocks[from as usize]);
    while let Some(block) = work.pop() {
        diag::cancel::checkpoint();
        if !visited.insert(block) {
            continue;
        }
        let data = &body.blocks[block as usize];
        // An upward-exposed use: a use before the block's first assignment of `local`.
        // A use after that assignment reads the new value, not the one that reaches here.
        let mut exposed = false;
        let mut killed = false;
        for stmt in &data.stmts {
            diag::cancel::checkpoint();
            if stmt_uses(stmt, local) {
                exposed = true;
                break;
            }
            if matches!(stmt, Stmt::Assign(d, _) if *d == local) {
                killed = true;
                break;
            }
        }
        if !exposed && !killed && term_uses(&data.term, local) {
            exposed = true;
        }
        if exposed {
            found.insert(block);
        }
        if !killed {
            work.extend(cfg::successors(data));
        }
    }
    found
}

/// A use of an owner local: the point, the local, the field path it touches (empty:
/// the whole local), and whether it writes.
type OwnerUse = (Point, LocalId, Vec<DefId>, bool);

/// The uses of owner locals in `body`. An `AccessRef` is a declaration, already an
/// access, so it is not a use here.
fn owner_uses(body: &mir::MirBody) -> Vec<OwnerUse> {
    let mut out = Vec::new();
    for (b, block) in body.blocks.iter().enumerate() {
        diag::cancel::checkpoint();
        for (i, stmt) in block.stmts.iter().enumerate() {
            diag::cancel::checkpoint();
            let point = (b as BlockId, i as u32);
            // Phase 54 rev 17 (54-B1): a store to the **whole** owner drops the old
            // value, which releases the block a live view reads. An `AccessRef` is a
            // declaration (already an access), not a use; every other assignment to a
            // local is a write of it.
            if let Stmt::Assign(local, rvalue) = stmt {
                if !matches!(rvalue, Rvalue::AccessRef { .. }) {
                    out.push((point, *local, Vec::new(), true));
                }
            }
            match stmt {
                Stmt::Assign(_, Rvalue::AccessRef { .. }) => {}
                Stmt::Assign(_, Rvalue::Field(base, field, _)) => {
                    if let Some(local) = operand_local(base) {
                        out.push((point, local, vec![*field], false));
                    }
                }
                Stmt::Assign(_, Rvalue::IndexSet { base, .. }) => {
                    for op in mir::walk::stmt_operands(stmt) {
                        if let Some(local) = operand_local(op) {
                            out.push((
                                point,
                                local,
                                Vec::new(),
                                operand_local(base) == Some(local),
                            ));
                        }
                    }
                }
                Stmt::StoreField { base, field, .. } => {
                    out.push((point, *base, vec![*field], true));
                    for op in mir::walk::stmt_operands(stmt) {
                        if let Some(local) = operand_local(op) {
                            out.push((point, local, Vec::new(), false));
                        }
                    }
                }
                // A tuple element has no `DefId`; use an empty path (the whole base).
                Stmt::StoreTupleField { base, .. } => {
                    out.push((point, *base, Vec::new(), true));
                    for op in mir::walk::stmt_operands(stmt) {
                        if let Some(local) = operand_local(op) {
                            out.push((point, local, Vec::new(), false));
                        }
                    }
                }
                _ => {
                    for op in mir::walk::stmt_operands(stmt) {
                        if let Some(local) = operand_local(op) {
                            out.push((point, local, Vec::new(), false));
                        }
                    }
                }
            }
        }
        let point = (b as BlockId, block.stmts.len() as u32);
        match &block.term {
            Terminator::Branch { cond, .. } => {
                if let Some(local) = operand_local(cond) {
                    out.push((point, local, Vec::new(), false));
                }
            }
            Terminator::Return(Some(op)) => {
                if let Some(local) = operand_local(op) {
                    out.push((point, local, Vec::new(), false));
                }
            }
            _ => {}
        }
    }
    out
}

/// Whether the view local `view` is live at `point`: used after it, before it is
/// assigned again, along some path. This is the view's region, exact across branches
/// (a use in another branch does not make the points of this branch live). The point
/// of the view's own creation is never covered.
fn view_live_at(body: &mir::MirBody, fn_live: &FnLive, view: LocalId, point: Point) -> bool {
    let (block_id, index) = point;
    let block = &body.blocks[block_id as usize];
    for stmt in block.stmts.iter().skip(index as usize) {
        diag::cancel::checkpoint();
        if stmt_uses(stmt, view) {
            return true;
        }
        if matches!(stmt, Stmt::Assign(d, _) if *d == view) {
            return false;
        }
    }
    if term_uses(&block.term, view) {
        return true;
    }
    fn_live
        .live_out
        .get(&block_id)
        .is_some_and(|set| set.contains(&view))
}

/// The first statement index of `block` that assigns `local`, if any.
fn first_def_in(block: &mir::BasicBlock, local: LocalId) -> Option<u32> {
    block
        .stmts
        .iter()
        .position(|s| matches!(s, Stmt::Assign(d, _) if *d == local))
        .map(|i| i as u32)
}

/// Whether the definition of `view` at `def` reaches `point` without an intervening
/// assignment of `view`. A view's region is its derivation's region: after the view is
/// reassigned, the old derivation no longer applies, even if the view is still live.
fn def_reaches(body: &mir::MirBody, def: Point, view: LocalId, point: Point) -> bool {
    if point.0 == def.0 && point.1 > def.1 {
        let block = &body.blocks[def.0 as usize];
        let reassigned_between = block.stmts.iter().enumerate().any(|(i, s)| {
            (i as u32) > def.1
                && (i as u32) < point.1
                && matches!(s, Stmt::Assign(d, _) if *d == view)
        });
        if !reassigned_between {
            return true;
        }
    }
    let mut visited = HashSet::new();
    let mut work: Vec<BlockId> = cfg::successors(&body.blocks[def.0 as usize]);
    while let Some(block_id) = work.pop() {
        diag::cancel::checkpoint();
        if !visited.insert(block_id) {
            continue;
        }
        let block = &body.blocks[block_id as usize];
        let first = first_def_in(block, view);
        if block_id == point.0 && first.is_none_or(|fd| point.1 <= fd) {
            return true;
        }
        if first.is_none() {
            work.extend(cfg::successors(block));
        }
    }
    false
}

/// E5410 (Phase 54 rev 9, condition 7): a view of a local must not outlive it. A returned
/// value of a type that can hold a slice, whose roots include a local other than itself,
/// is a view of that local, and the local's storage is gone when the function returns. An
/// owned transfer (a move of a local into the returned value) has no such root.
fn check_view_escapes(
    body: &mir::MirBody,
    views: &view_roots::ViewRoots,
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
    errors: &mut Vec<Diagnostic>,
) {
    let params: HashSet<LocalId> = body
        .locals
        .iter()
        .take(body.arg_count)
        .map(|l| l.id)
        .collect();
    for (_point, returned, roots) in views.returns(body) {
        if roots.unknown {
            // A closure that returns a value loaded from its environment hands out a view it
            // cannot bound (condition 7 (d), fail-closed): the same unknown-roots rule as a store.
            let closure_view = body.closure.is_some()
                && body
                    .locals
                    .iter()
                    .find(|l| l.id == returned)
                    .is_some_and(|l| holds_slice(cx, tables, l.ty, 0));
            if closure_view {
                errors.push(
                    Diagnostic::error("E5410", "a closure returns a view of its environment")
                        .with_primary(
                            local_span_of(body, returned),
                            "this value is a capture of an enclosing scope",
                        )
                        .with_note(Diagnostic::note(
                            "return an owned value, not a view of a captured local",
                        )),
                );
            }
            continue;
        }
        // Only a value that can hold a slice is a view: a handle or a plain aggregate is not.
        let holds = !roots.loans.is_empty()
            || !roots.after_await.is_empty()
            || body
                .async_task
                .and_then(|task| ty::task_output_info(cx, tables, task))
                .is_some_and(|output| output.access.is_some())
            || body
                .locals
                .iter()
                .find(|l| l.id == returned)
                .is_some_and(|l| holds_slice(cx, tables, l.ty, 0));
        if !holds {
            continue;
        }
        for (owner, _) in &roots.set {
            // A moved owner dies here. A shared view only forwards the
            // caller's loan, including inside Err(value) on failed insertion.
            let consumed = params.contains(owner)
                && matches!(
                    body.locals[*owner as usize].access,
                    HirAccess::Move | HirAccess::Owned
                )
                && !ty::meta::shared_view(cx, tables, body.locals[*owner as usize].ty)
                && body
                    .locals
                    .iter()
                    .any(|l| l.id == returned && resource_view(cx, tables, l.ty));
            if *owner == returned || (params.contains(owner) && !consumed) {
                continue;
            }
            if roots.perm == view_roots::Perm::Own
                && roots.set == roots.own
                && matches!(cx.kind(cx.resolve(body.ret)), ty::TyKind::Struct(def, _) if Some(*def) == tables.library_array)
            {
                continue;
            }
            let span = body
                .locals
                .iter()
                .find(|l| l.id == *owner)
                .map(|l| l.span)
                .unwrap_or_else(dummy_span);

            errors.push(
                Diagnostic::error("E5410", "a view of a local escapes the function")
                    .with_primary(span, "this local does not outlive the function")
                    .with_note(Diagnostic::note(
                        "return an owned value (a move or a copy), not a view of a local",
                    )),
            );
        }
    }
}

/// The scope-end marker point of `local`, if the lowering emitted one (a block-declared local).
/// A local without one lives to the end of the function.
fn scope_end_point(body: &mir::MirBody, local: LocalId) -> Option<Point> {
    body.blocks.iter().enumerate().find_map(|(b, block)| {
        block
            .stmts
            .iter()
            .position(|s| matches!(s, Stmt::ScopeEnd(l) if *l == local))
            .map(|i| (b as BlockId, i as u32))
    })
}

/// Stores of a view into a place that outlives its owner (Phase 54 rev 9, condition 7 (c)):
/// a view of a local written into a field (or an element) of a parameter, of a local that
/// lives to the end of the function, or of a local declared before the owner (so it outlives
/// the owner's scope). A parameter's lifetime is unknown to the callee, so it always counts.
/// The first id of the creating frame's owners as a closure body sees them. A body numbers its
/// own locals from zero, so an outer owner is tagged with this offset to keep the two apart.
const OUTER_OWNER: LocalId = 1 << 30;

/// What a closure body knows of the frame that created it (Phase 54 rev 9, condition 7 (d)):
/// the roots of each capture at the creation site, and the declaration order and scope ends
/// of that frame's locals, so a store of a captured view into a captured place is compared in
/// the frame that declares both.
pub struct ClosureEnv {
    roots: Vec<view_roots::Roots>,
    first_def: HashMap<LocalId, Point>,
    scoped: HashSet<LocalId>,
    /// The creating frame's execution order (`cfg::execution_order`), so the two
    /// `first_def` points below are compared by execution rather than by block
    /// index (A10-05).
    order: Vec<u32>,
}

/// A capture's roots, as the closure body sees them: the creator's owners tagged `OUTER_OWNER`.
/// Roots that already name an outer owner (a closure created inside a closure) are unknown: two
/// frames are not told apart.
fn outer_roots(roots: view_roots::Roots) -> view_roots::Roots {
    let names_outer = roots
        .own
        .iter()
        .chain(roots.set.iter())
        .any(|(l, _)| *l >= OUTER_OWNER);
    if roots.unknown || names_outer {
        return view_roots::Roots {
            task_result: false,
            async_scope: 0,
            loans: Default::default(),
            after_await: Default::default(),
            own: BTreeSet::new(),
            set: BTreeSet::new(),
            broad: BTreeSet::new(),
            unknown: true,
            perm: view_roots::Perm::Read,
        };
    }
    let tag = |set: &BTreeSet<(LocalId, Vec<DefId>)>| -> BTreeSet<(LocalId, Vec<DefId>)> {
        set.iter()
            .map(|(l, p)| (l + OUTER_OWNER, p.clone()))
            .collect()
    };
    view_roots::Roots {
        task_result: roots.task_result,
        async_scope: 0,
        loans: roots
            .loans
            .iter()
            .map(|((local, path), mode)| ((local + OUTER_OWNER, path.clone()), *mode))
            .collect(),
        after_await: roots
            .after_await
            .iter()
            .map(|((local, path), mode)| ((local + OUTER_OWNER, path.clone()), *mode))
            .collect(),
        own: tag(&roots.own),
        set: tag(&roots.set),
        broad: roots
            .broad
            .iter()
            .map(|local| local + OUTER_OWNER)
            .collect(),
        unknown: false,
        perm: roots.perm,
    }
}

fn closure_roots(closure: Option<&ClosureEnv>) -> &[view_roots::Roots] {
    closure.map(|env| env.roots.as_slice()).unwrap_or(&[])
}

/// The roots of each closure's captures, taken at the body that creates it. Iterated to a fixed
/// point: a closure created inside another closure takes its captures' roots from that closure's
/// environment. A capture whose roots are not known stays unknown.
pub fn closure_env(
    mir: &Mir,
    liveness: &MirLiveness,
    cx: &ty::TyCtx,
    sigs: &view_roots::CallSigs,
    tables: &ty::TypeTables,
    instances: &[ty::StructInstance],
) -> HashMap<u32, ClosureEnv> {
    // A program with no closure constructor has no closure environment;
    // skipping the fixed point avoids re-running the per-body view dataflow
    // once per body (A03-18: a deeply nested expression chain has no closures
    // but many blocks, and closure_env used to dominate the access check).
    let has_closures = mir.bodies.iter().any(|body| {
        body.blocks.iter().any(|block| {
            block
                .stmts
                .iter()
                .any(|stmt| matches!(stmt, Stmt::Assign(_, Rvalue::ClosureCtor { .. })))
        })
    });
    if !has_closures {
        return HashMap::new();
    }
    let mut env: HashMap<u32, ClosureEnv> = HashMap::new();
    for _ in 0..=mir.bodies.len() {
        diag::cancel::checkpoint();
        let mut next: HashMap<u32, ClosureEnv> = HashMap::new();
        for body in &mir.bodies {
            diag::cancel::checkpoint();
            let Some(fn_live) = liveness.functions.get(&body.key) else {
                continue;
            };
            let owners: HashSet<LocalId> = body
                .locals
                .iter()
                .filter(|l| {
                    ty::needs_drop_of(cx, tables, instances, l.ty)
                        && !contains_slice(cx, tables, l.ty, 0, false)
                })
                .map(|l| l.id)
                .collect();
            let views = view_roots::analyze_env(
                body,
                &view_candidates(body, cx),
                sigs,
                closure_roots(body.closure.and_then(|c| env.get(&c))),
                &copy_locals(body, cx, tables, instances),
                &owners,
                &value_kinds(body, cx, tables, instances),
            );
            // A by-reference capture passes the address of its source local.
            let mut address_of: HashMap<LocalId, LocalId> = HashMap::new();
            let mut scoped: HashSet<LocalId> = HashSet::new();
            for block in &body.blocks {
                diag::cancel::checkpoint();
                for stmt in &block.stmts {
                    diag::cancel::checkpoint();
                    match stmt {
                        Stmt::Assign(dst, Rvalue::AddressOf(Operand::Copy(src))) => {
                            address_of.insert(*dst, *src);
                        }
                        Stmt::ScopeEnd(local) => {
                            scoped.insert(*local);
                        }
                        _ => {}
                    }
                }
            }
            for (b, block) in body.blocks.iter().enumerate() {
                diag::cancel::checkpoint();
                for (i, stmt) in block.stmts.iter().enumerate() {
                    diag::cancel::checkpoint();
                    let Stmt::Assign(_, Rvalue::ClosureCtor { id, captures, .. }) = stmt else {
                        continue;
                    };
                    let state = views.state_before(body, b as BlockId, i);
                    let roots = captures
                        .iter()
                        .map(|op| match operand_local(op) {
                            Some(local) => {
                                let source = address_of.get(&local).copied().unwrap_or(local);
                                let roots = state.get(&source).cloned().unwrap_or_else(|| {
                                    view_roots::Roots::owner(source, view_roots::Perm::Own)
                                });
                                outer_roots(roots)
                            }
                            None => view_roots::Roots::constant(),
                        })
                        .collect();
                    next.insert(
                        *id,
                        ClosureEnv {
                            roots,
                            first_def: fn_live.first_def.clone(),
                            scoped: scoped.clone(),
                            order: cfg::execution_order(body),
                        },
                    );
                }
            }
        }
        let stable = next.len() == env.len()
            && next
                .iter()
                .all(|(id, e)| env.get(id).is_some_and(|old| old.roots == e.roots));
        env = next;
        if stable {
            break;
        }
    }
    env
}

/// Whether storing a view of the creating frame's local `owner` into the captured place `target`
/// outlives `owner`, in the order of the frame that declares both. An owner without a scope end is
/// not refused here, as for a local.
fn outer_store_escapes(env: &ClosureEnv, target: &view_roots::Roots, owner: LocalId) -> bool {
    // The creator's ids, decoded from their tagged form.
    let owner = owner - OUTER_OWNER;
    if !env.scoped.contains(&owner) {
        return false;
    }
    target
        .set
        .iter()
        .filter(|(t, _)| *t >= OUTER_OWNER && *t - OUTER_OWNER != owner)
        .any(|(t, _)| {
            let t = t - OUTER_OWNER;
            !env.scoped.contains(&t)
                || match (env.first_def.get(&t), env.first_def.get(&owner)) {
                    // `t` was first defined before `owner` in the frame that
                    // declares both (A10-05: execution order, not block index).
                    (Some(a), Some(b)) => cfg::point_after(&env.order, *b, *a),
                    _ => true,
                }
        })
}

fn check_store_escapes(
    body: &mir::MirBody,
    views: &view_roots::ViewRoots,
    fn_live: &FnLive,
    closure: Option<&ClosureEnv>,
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
    errors: &mut Vec<Diagnostic>,
) {
    let params: HashSet<LocalId> = body
        .locals
        .iter()
        .take(body.arg_count)
        .map(|l| l.id)
        .collect();
    let order = cfg::execution_order(body);
    for (b, block) in body.blocks.iter().enumerate() {
        diag::cancel::checkpoint();
        let block_id = b as BlockId;
        for (i, stmt) in block.stmts.iter().enumerate() {
            diag::cancel::checkpoint();
            // An opaque resource cannot be handed out by storing it in
            // caller-owned, captured or persistent storage.
            let escaping = match stmt {
                Stmt::Assign(dst, _)
                    if params.contains(dst)
                        && body.locals[*dst as usize].access == HirAccess::Write =>
                {
                    Some(*dst)
                }
                Stmt::StoreEnv { value, .. }
                | Stmt::StaticStore { value, .. }
                | Stmt::GlobalStore { value, .. } => operand_local(value),
                Stmt::StoreField { base, value, .. }
                | Stmt::StoreTupleField { base, value, .. }
                    if params.contains(base) =>
                {
                    operand_local(value)
                }
                _ => None,
            };
            if let Some(v) = escaping {
                // A borrowed slice parameter (including an inspect_view slot)
                // also cannot be published through persistent or captured storage.
                // Follow aliases, but keep independent owned results valid.
                let borrowed_slice = |id: LocalId| {
                    params.contains(&id)
                        && body.locals[id as usize].access == HirAccess::Read
                        && matches!(
                            cx.kind(cx.resolve(body.locals[id as usize].ty)),
                            ty::TyKind::Slice(_)
                        )
                };
                let escapes_param = |ty| {
                    matches!(
                        stmt,
                        Stmt::StoreEnv { .. } | Stmt::StaticStore { .. } | Stmt::GlobalStore { .. }
                    ) && contains_slice(cx, tables, ty, 0, false)
                        && (borrowed_slice(v)
                            || views
                                .state_before(body, block_id, i)
                                .get(&v)
                                .is_some_and(|roots| {
                                    roots.set.iter().any(|(owner, _)| borrowed_slice(*owner))
                                }))
                };
                if body
                    .locals
                    .iter()
                    .any(|l| l.id == v && (resource_view(cx, tables, l.ty) || escapes_param(l.ty)))
                {
                    errors.push(
                        Diagnostic::error("E5410", "a borrowed resource escapes its owner")
                            .with_primary(
                                local_span_of(body, v),
                                "keep the view inside its owner's scope",
                            ),
                    );
                }
            }
            let (base, value) = match stmt {
                Stmt::StoreField { base, value, .. }
                | Stmt::StoreTupleField { base, value, .. } => (*base, operand_local(value)),
                Stmt::Assign(_, Rvalue::IndexSet { base, value, .. }) => {
                    match operand_local(base) {
                        Some(base) => (base, operand_local(value)),
                        None => continue,
                    }
                }
                _ => continue,
            };
            let Some(value) = value else {
                continue;
            };
            let state = views.state_before(body, block_id, i);
            let Some(roots) = state.get(&value) else {
                continue;
            };
            let holds = !roots.loans.is_empty()
                || !roots.after_await.is_empty()
                || body
                    .locals
                    .iter()
                    .find(|l| l.id == value)
                    .is_some_and(|l| holds_slice(cx, tables, l.ty, 0));
            if !holds {
                continue;
            }
            // A view that came from a closure's environment may view a local of an enclosing scope,
            // so it escapes into a parameter or into a captured place (both outlive this body),
            // which is refused rather than assumed sound (condition 7 (d), fail-closed).
            if roots.unknown {
                // A target that holds the creating frame's storage (a capture) outlives the body's
                // view, and so does an unknown target: the value may view any of them.
                let target_outlives = params.contains(&base)
                    || state
                        .get(&base)
                        .is_some_and(|r| r.unknown || r.set.iter().any(|(l, _)| *l >= OUTER_OWNER));
                if target_outlives {
                    errors.push(
                        Diagnostic::error(
                            "E5410",
                            "a view from an enclosing scope is stored where it outlives its owner",
                        )
                        .with_primary(
                            local_span_of(body, value),
                            "this value is a capture of an enclosing scope",
                        )
                        .with_note(Diagnostic::note(
                            "store an owned value, or keep the view inside the closure that captured it",
                        )),
                    );
                }
                continue;
            }
            for (owner, _) in &roots.set {
                if *owner == base || params.contains(owner) {
                    continue;
                }
                // An owner of the creating frame: this body is a closure, and its environment says
                // where the view's storage ends (Phase 54 rev 9, condition 7 (d)).
                if *owner >= OUTER_OWNER {
                    let escapes = params.contains(&base)
                        || match (state.get(&base), closure) {
                            (Some(target), _) if target.unknown => true,
                            (Some(target), Some(env)) => outer_store_escapes(env, target, *owner),
                            _ => false,
                        };
                    if escapes {
                        errors.push(
                            Diagnostic::error(
                                "E5410",
                                "a view of an enclosing scope is stored where it outlives its owner",
                            )
                            .with_primary(
                                local_span_of(body, value),
                                "this value views a local of an enclosing scope",
                            )
                            .with_note(Diagnostic::note(
                                "store an owned value, or keep the view inside the scope that owns it",
                            )),
                        );
                    }
                    continue;
                }
                // The owner must end in this function (a scope end), or the view could not
                // outlive it at all.
                if scope_end_point(body, *owner).is_none() {
                    continue;
                }
                // A store writes the storage its target denotes: for a view target, the owners it
                // views (the view local itself may die before them, and the storage outlives it).
                let targets: Vec<LocalId> = match state.get(&base) {
                    Some(target) if target.set.iter().any(|(r, _)| *r != base) => {
                        target.set.iter().map(|(r, _)| *r).collect()
                    }
                    _ => vec![base],
                };
                let base_outlives = targets.iter().any(|t| {
                    params.contains(t)
                        || scope_end_point(body, *t).is_none()
                        || match (fn_live.first_def.get(t), fn_live.first_def.get(owner)) {
                            // Same `Option` semantics as before (`None` sorts
                            // first), but compared in execution order (A10-05).
                            (Some(a), Some(b)) => cfg::point_after(&order, *b, *a),
                            (None, None) => false,
                            (None, Some(_)) => true,
                            (Some(_), None) => false,
                        }
                });
                if !base_outlives {
                    continue;
                }
                errors.push(
                    Diagnostic::error("E5410", "a view is stored where it outlives its owner")
                        .with_primary(local_span_of(body, *owner), "this local is the view's owner")
                        .with_note(Diagnostic::note(
                            "store an owned value, or keep the view in a place that ends with its owner",
                        )),
                );
            }
        }
    }
}

// A trusted resource view is borrowed even though it has a pointer ABI.
// Reuse the normal slice escape and root propagation machinery.
fn resource_type(tables: &ty::TypeTables, def: DefId) -> bool {
    tables.trusted_access_types.contains(&def)
        && tables
            .type_attrs
            .get(&def)
            .is_some_and(|attrs| attrs.iter().any(|a| a.path.as_ref() == "borrowed_resource"))
}

fn resource_view(cx: &ty::TyCtx, tables: &ty::TypeTables, ty: ty::TyId) -> bool {
    contains_view(cx, tables, ty, 0, ViewClass::Resource)
}

/// Whether a value of type `ty` can hold a view: a slice, or a closure that may capture one
/// (directly, or in a field, element or payload). Bounded depth: a recursive type is not
/// expanded past it. A function value carries roots only when a closure captured a view, so
/// the roots, not this type test alone, decide an escape.
fn holds_slice(cx: &ty::TyCtx, tables: &ty::TypeTables, ty: ty::TyId, depth: u32) -> bool {
    contains_slice(cx, tables, ty, depth, true)
}

/// An owner-only return is fresh; an owner with borrowed components still
/// carries their loans. Unknown recursive/generic components stay conservative.
fn contains_slice(
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
    ty: ty::TyId,
    depth: u32,
    owners: bool,
) -> bool {
    let class = if owners {
        ViewClass::WithOwners
    } else {
        ViewClass::Borrowed
    };
    contains_view(cx, tables, ty, depth, class)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ViewClass {
    WithOwners,
    Borrowed,
    Resource,
}

// Walk the same aggregate layouts for ordinary loans and resource views,
// including enum payloads and generic struct instances.
fn contains_view(
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
    ty: ty::TyId,
    depth: u32,
    class: ViewClass,
) -> bool {
    contains_view_at(cx, tables, ty, depth, class, &mut HashMap::new())
}

// Deep, acyclic owned records (e.g. optional groups around an owned map)
// must not acquire a loan merely because their layout exceeds eight edges.
// Memoize only the deep tail so common shallow queries stay allocation-free.
// An in-progress type uses the conservative answer, as does the stack limit.
fn contains_view_at(
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
    ty: ty::TyId,
    depth: u32,
    class: ViewClass,
    deep: &mut HashMap<ty::TyId, bool>,
) -> bool {
    if class != ViewClass::Resource && ty::task_output(cx, tables, ty).is_some() {
        return true;
    }
    let ty = cx.resolve(ty);
    if depth > 8 {
        if class == ViewClass::Resource || depth > 64 {
            return class != ViewClass::Resource;
        }
        if let Some(&result) = deep.get(&ty) {
            return result;
        }
        deep.insert(ty, true);
    }
    let mut contains = |t| contains_view_at(cx, tables, t, depth + 1, class, deep);
    let result = match cx.kind(ty) {
        ty::TyKind::Slice(_) | ty::TyKind::Func(_) | ty::TyKind::Param(_) => {
            class != ViewClass::Resource
        }
        ty::TyKind::OwnedSlice(elem) => class == ViewClass::WithOwners || contains(*elem),
        ty::TyKind::Array(elem, _) | ty::TyKind::Optional(elem) => contains(*elem),
        ty::TyKind::Tuple(elems) => elems.iter().any(|t| contains(*t)),
        ty::TyKind::Result(ok, err) => contains(*ok) || contains(*err),
        ty::TyKind::Struct(def, args) => {
            // Array stores elements behind a pointer. Follow direct Slice
            // elements only: descending through arbitrary owned elements
            // turns recursive DOMs such as Array<JsonValue> into false loans.
            if Some(*def) == tables.library_array {
                return class != ViewClass::Resource
                    && args
                        .types()
                        .iter()
                        .any(|t| matches!(cx.kind(cx.resolve(*t)), ty::TyKind::Slice(_)));
            }
            // Opaque resource views carry a loan even when their only field
            // is a native pointer. Keep that loan through copies and aggregates.
            if resource_type(tables, *def) {
                return true;
            }
            if let Some(fields) =
                tables
                    .struct_instance_fields
                    .get(&(*def, args.types.clone(), args.consts.clone()))
            {
                fields.iter().any(|field| contains(*field))
            } else {
                tables
                    .struct_fields
                    .get(def)
                    .is_some_and(|fields| fields.iter().any(|(_, _, field)| contains(*field)))
            }
        }
        ty::TyKind::Enum(def, args) => {
            if let Some(variants) =
                tables
                    .enum_payloads
                    .get(&(*def, args.types.clone(), args.consts.clone()))
            {
                variants.iter().flatten().any(|field| contains(*field))
            } else {
                tables.enum_variants.get(def).is_some_and(|variants| {
                    variants.iter().any(|v| {
                        tables
                            .variant_tys
                            .get(v)
                            .is_some_and(|fields| fields.iter().any(|field| contains(*field)))
                    })
                })
            }
        }
        _ => false,
    };
    if depth > 8 {
        deep.insert(ty, result);
    }
    result
}

/// Owner uses under a live view (Phase 54 rev 10, condition 5). A view is an active
/// access of its roots while it lives: a use of an owner that the view may denote, in
/// the view's region, conflicts with it. Any use conflicts with a write view; a write
/// conflicts with any view.
fn check_owner_uses(
    body: &mir::MirBody,
    fn_live: &FnLive,
    accesses: &[Access],
    errors: &mut Vec<Diagnostic>,
) {
    let uses = owner_uses(body);
    for view in accesses.iter() {
        let Some(roots) = &view.roots else {
            continue;
        };
        if roots.unknown {
            continue;
        }
        for (point, owner, use_path, writes) in &uses {
            if *owner == view.local {
                continue;
            }
            let overlaps = roots.set.iter().any(|(root, root_path)| {
                root == owner && alias::paths_overlap(root_path, use_path)
            });
            if !overlaps {
                continue;
            }
            if view.kind == AccessKind::Read && !writes {
                continue;
            }
            if *point == view.start
                || !def_reaches(body, view.start, view.local, *point)
                || (!view_live_at(body, fn_live, view.local, *point)
                    && !(view.extended && active_at(view, *point)))
            {
                continue;
            }
            let span = body
                .locals
                .iter()
                .find(|l| l.id == *owner)
                .map(|l| l.span)
                .unwrap_or_else(dummy_span);
            let (code, message) = if *writes && view.kind == AccessKind::Write {
                ("E1102", "conflicting `write` accesses")
            } else {
                ("E1101", "conflicting `read` and `write` accesses")
            };
            errors.push(
                Diagnostic::error(code, message)
                    .with_primary(span, "the owner is used while a view of it is live")
                    .with_secondary(view.span),
            );
        }
    }
}

/// The last point strictly between `after` and `before` at which `local` is used.
fn last_use_between(
    body: &mir::MirBody,
    order: &[u32],
    local: LocalId,
    after: Point,
    before: Point,
) -> Option<Point> {
    let mut found = None;
    for (b, block) in body.blocks.iter().enumerate() {
        diag::cancel::checkpoint();
        for (i, stmt) in block.stmts.iter().enumerate() {
            diag::cancel::checkpoint();
            let p = (b as BlockId, i as u32);
            if cfg::point_after(order, p, after)
                && cfg::point_after(order, before, p)
                && stmt_uses(stmt, local)
            {
                found = Some(p);
            }
        }
        let p = (b as BlockId, block.stmts.len() as u32);
        if cfg::point_after(order, p, after)
            && cfg::point_after(order, before, p)
            && term_uses(&block.term, local)
        {
            found = Some(p);
        }
    }
    found
}

/// Condition 4 (Phase 54 rev 9): a store through a *derived* view (a copy or a call
/// result, not the owner) needs write permission from both its source roots and its
/// own binding. A named copy must be a `let write`; a temporary inherits the
/// permission of its roots (an element of a writable view stays writable).
fn check_view_store_permissions(
    body: &mir::MirBody,
    view_stores: &[view_roots::ViewStore],
    cx: &ty::TyCtx,
    errors: &mut Vec<Diagnostic>,
) {
    for store in view_stores {
        let Some(decl) = body.locals.iter().find(|l| l.id == store.local) else {
            continue;
        };
        if !matches!(
            cx.kind(cx.resolve(decl.ty)),
            ty::TyKind::Slice(_) | ty::TyKind::OwnedSlice(_)
        ) {
            continue;
        }
        if store.roots.unknown || decl.access == HirAccess::Read {
            continue;
        }
        let derived = store.roots.set.iter().any(|(r, _)| *r != store.local);
        let temporary = decl.name.starts_with('$');
        let binding_is_write = decl.access == HirAccess::Write;
        // Read permission inherited from a `read` source (a copy or a field of one).
        let inherited_read = store.roots.perm == view_roots::Perm::Read;
        // A named copy of another view needs its own `write` binding.
        let copy_without_write = derived && !temporary && !binding_is_write;
        if inherited_read {
            // Phase 13 §5.2/§7 (A13-01): the `for write` collection access is a
            // compiler temp (`$…`, the HIR `temp_with(_, _, Write)` in `lower_for`)
            // bound as a `write` `AccessRef`; its store is the loop's element
            // store-back. When the collection's roots carry `read` permission the
            // loop has no mutable access to the collection, which phase 13 names
            // **E1301** — the specific code wins over phase 11's generic E1001
            // (§7). Every other inherited-read store stays E1001.
            let (code, message, label) = if temporary && binding_is_write {
                (
                    "E1301",
                    "`for write` requires mutable access to the collection",
                    "no mutable access to the collection",
                )
            } else {
                (
                    "E1001",
                    "cannot mutate through a `read` access",
                    "store through a view without write permission",
                )
            };
            errors.push(Diagnostic::error(code, message).with_primary(decl.span, label));
        } else if copy_without_write {
            errors.push(
                Diagnostic::error("E1001", "cannot mutate through a `read` access")
                    .with_primary(decl.span, "store through a view without write permission"),
            );
        }
    }
}

/// Attaches root sets to the declaration accesses of view locals, and adds one
/// access per view copy or call result that a later use can reach. A copy's region
/// runs from its assignment to its last use before the next assignment of the same
/// local, plus the blocks that reach a use (Phase 54 rev 9, condition 3).
fn attach_view_roots(
    body: &mir::MirBody,
    fn_live: &FnLive,
    mut accesses: Vec<Access>,
    view_defs: &[view_roots::ViewDef],
    view_stores: &[view_roots::ViewStore],
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
) -> Vec<Access> {
    // A local that can hold a view (a slice, or an aggregate or closure with one as a component):
    // its derived views are accesses of their roots, whatever the local's type (Phase 54 rev 9,
    // condition 7 (a): a constructor owns its storage and carries its views' owners).
    let order = cfg::execution_order(body);
    let is_slice = |local: LocalId| {
        body.locals.iter().find(|l| l.id == local).is_some_and(|l| {
            matches!(
                cx.kind(cx.resolve(l.ty)),
                ty::TyKind::Slice(_) | ty::TyKind::OwnedSlice(_)
            )
        })
    };
    let holds_view = |local: LocalId| {
        body.locals.iter().find(|l| l.id == local).is_some_and(|l| {
            // A closure value is not an aggregate of its captures here: its views are the closure's
            // escape checks, not synthesized accesses (keeps the capture-mode conflicts unchanged).
            !matches!(cx.kind(cx.resolve(l.ty)), ty::TyKind::Func(_))
                && holds_slice(cx, tables, l.ty, 0)
        })
    };
    for access in accesses.iter_mut() {
        let task_base = body
            .locals
            .iter()
            .find(|l| l.id == access.base)
            .is_some_and(|l| ty::task_output(cx, tables, l.ty).is_some());
        if task_base && access.roots.is_some() {
            if let Some(def) = view_defs
                .iter()
                .filter(|d| {
                    d.local == access.base
                        && cfg::point_after(&order, access.start, (d.block, d.index as u32))
                })
                .max_by_key(|d| (order[d.block as usize], d.index))
            {
                access.roots = Some(def.roots.clone());
            }
        }
        if access.storage.is_some() || !is_slice(access.local) {
            continue;
        }
        let Some(def) = view_defs
            .iter()
            .find(|d| d.is_access && d.local == access.local)
        else {
            continue;
        };
        access.roots = Some(def.roots.clone());
        // A reassignment discards the binding's derivation (Phase 54 rev 9): the
        // binding's region ends at its last use before the next assignment.
        let start = (def.block, def.index as u32);
        let next = view_defs
            .iter()
            .filter(|d| d.local == access.local)
            .map(|d| (d.block, d.index as u32))
            .filter(|&p| cfg::point_after(&order, p, start))
            .min_by_key(|&p| (order[p.0 as usize], p.1));
        if let (Some(next), Some(_), None) = (next, access.end, &access.live_blocks) {
            access.end =
                Some(last_use_between(body, &order, access.local, start, next).unwrap_or(start));
            // The reassignment-bounded interval replaces the liveness region.
            access.points = None;
        }
    }
    // Only a derived view (a copy or a call result) gets a synthesized access. An
    // owned value (an array literal) is its own root and has no alias to report.
    // An environment load is a capture of the enclosing frame's storage, not a view this body
    // derives: it gets no synthesized access of its own (its stores are the closure's escape check).
    let is_env_load = |d: &view_roots::ViewDef| {
        matches!(
            &body.blocks[d.block as usize].stmts[d.index],
            Stmt::Assign(_, Rvalue::EnvLoad { .. })
        )
    };
    for def in view_defs.iter().filter(|d| {
        // A mutable binding of a cursor borrows the cursor itself exclusively,
        // but must also keep the cursor's shared loan of the source alive.
        // The explicit access alone covers only the cursor's storage.
        (!d.is_access
            || (d.roots.perm == view_roots::Perm::Read
                && body
                    .locals
                    .iter()
                    .any(|l| l.id == d.local && ty::meta::borrowed_cursor(cx, tables, l.ty))))
            && (is_slice(d.local)
                || (holds_view(d.local) && !is_env_load(d))
                || !d.roots.loans.is_empty()
                || !d.roots.after_await.is_empty())
            && (d.roots.unknown || d.roots.set.iter().any(|(r, _)| *r != d.local))
    }) {
        let block = &body.blocks[def.block as usize];
        let local = def.local;
        // Named receiver loans already have an exact region. Do not
        // produce a second, synthetic diagnostic for the same loan.
        if !def.is_access
            && body.access.iter().any(|a| a.local == local && !a.loan_only)
            && body
                .locals
                .iter()
                .any(|l| l.id == local && resource_view(cx, tables, l.ty))
            && def.roots.loans.is_empty()
            && view_defs.iter().filter(|v| v.local == local).count() == 1
        {
            continue;
        }
        let mut last_use: Option<usize> = None;
        let mut redefined = false;
        for (i, stmt) in block.stmts.iter().enumerate().skip(def.index + 1) {
            diag::cancel::checkpoint();
            if matches!(stmt, Stmt::Assign(d, _) if *d == local) {
                redefined = true;
                break;
            }
            if stmt_uses(stmt, local) {
                last_use = Some(i);
            }
        }
        if !redefined && term_uses(&block.term, local) {
            last_use = Some(block.stmts.len());
        }
        let reach = reached_uses(body, def.block, local);
        if last_use.is_none() && reach.is_empty() {
            continue;
        }
        let point = (def.block, def.index as u32);
        let end = last_use.map(|i| (def.block, i as u32)).unwrap_or(point);
        // An aggregate's view is a read of its carried owners; a write goes through an element.
        // A value that owns storage carrying other owners (an aggregate, or a copy of one) is a
        // read of them; a plain view (own = carried) writes through to them.
        let owns_and_carries = def.roots.own != def.roots.set;
        let task = body
            .locals
            .iter()
            .find(|l| l.id == local)
            .is_some_and(|l| ty::task_output(cx, tables, l.ty).is_some());
        let kind = if def.roots.perm == view_roots::Perm::Write
            && (task || (!def.is_aggregate && !owns_and_carries))
            && !ty::meta::shared_view(cx, tables, body.locals[local as usize].ty)
        {
            AccessKind::Write
        } else {
            AccessKind::Read
        };
        let span = body
            .locals
            .iter()
            .find(|l| l.id == local)
            .map(|l| l.span)
            .unwrap_or_else(dummy_span);
        // A copy may be used only in a successor (e.g. after a fallible
        // wait). Its last use in the defining block alone is insufficient.
        let points = if !reach.is_empty()
            && body
                .locals
                .iter()
                .any(|l| l.id == local && resource_view(cx, tables, l.ty))
        {
            let mut region = HashSet::from([point]);
            for (b, block) in body.blocks.iter().enumerate() {
                let b = b as BlockId;
                if b != def.block
                    && !fn_live
                        .live_in
                        .get(&b)
                        .is_some_and(|set| set.contains(&local))
                {
                    continue;
                }
                for i in 0..=block.stmts.len() {
                    let p = (b, i as u32);
                    if view_live_at(body, fn_live, local, p) && def_reaches(body, point, local, p) {
                        region.insert(p);
                    }
                }
            }
            Some(region)
        } else {
            None
        };
        accesses.push(Access {
            local,
            kind,
            base: local,
            path: Vec::new(),
            start: point,
            end: Some(end),
            live_blocks: None,
            points,
            span,
            storage: None,
            roots: Some(def.roots.clone()),
            reach: (!reach.is_empty()).then_some(reach.clone()),
            synthetic: true,
            chain: Some(chain_base(body, local)),
            extended: false,
        });
        // Pending exclusivity belongs to each captured root, not to the Task's
        // value permission. Keep mixed read/write captures independent, including
        // when a task is moved into an ordinary aggregate.
        for (root, mode) in &def.roots.loans {
            if *mode != view_roots::Perm::Write {
                continue;
            }
            let mut roots = def.roots.clone();
            roots.set = BTreeSet::from([root.clone()]);
            roots.own = roots.set.clone();
            roots.unknown = false;
            accesses.push(Access {
                local,
                kind: AccessKind::Write,
                base: local,
                path: Vec::new(),
                start: point,
                end: Some(end),
                live_blocks: None,
                points: None,
                span,
                storage: None,
                roots: Some(roots),
                reach: (!reach.is_empty()).then_some(reach.clone()),
                synthetic: true,
                chain: Some(chain_base(body, local)),
                extended: false,
            });
        }
    }
    // A store through a view is a write of the stored-through local's roots at
    // that point. A store through a root (a parameter or an owned array) is a write
    // too, so a later copy that is still live conflicts with it.
    for store in view_stores.iter().filter(|s| is_slice(s.local)) {
        let point = (store.block, store.index as u32);
        // A temporary has no source span; the diagnostic points at the nearest named
        // root instead (the local the view is derived from).
        let span_of = |local: LocalId| {
            body.locals
                .iter()
                .find(|l| l.id == local)
                .map(|l| l.span)
                .filter(|s| *s != dummy_span())
        };
        let span = span_of(store.local)
            .or_else(|| store.roots.set.iter().find_map(|(r, _)| span_of(*r)))
            .unwrap_or_else(dummy_span);
        accesses.push(Access {
            local: store.local,
            kind: AccessKind::Write,
            base: store.local,
            path: Vec::new(),
            start: point,
            end: Some(point),
            live_blocks: None,
            points: None,
            span,
            storage: None,
            roots: Some(store.roots.clone()),
            reach: None,
            synthetic: true,
            chain: Some(chain_base(body, store.local)),
            extended: false,
        });
    }
    accesses
}

/// Extends a view's region when a closure captures it (Phase 54 rev 9, condition 6;
/// A54-13, A54-14).
///
/// A captured `read` view is a live read access of its root for as long as the closure can
/// run: the copy lives in the closure's environment, so the capture in the enclosing body is
/// not its last use. A closure that is called directly ends its region at the closure
/// binding's own last use (its drop); a closure stored in an aggregate or field is
/// reachable through that place, so its captures stay live to the last use of the
/// aggregate, transitively through copies and further field projections (A54-14). An
/// access that was already longer keeps its end. A writer of the original inside that
/// window then conflicts, exactly as the plain access region does; a closure that borrows
/// its environment makes its call an unknown effect, so a call in the window conflicts with
/// the captured read too. A write view keeps its mode (E1102 is the write/write case).
fn extend_captured_view_regions(
    body: &mir::MirBody,
    fn_live: &FnLive,
    accesses: &mut [Access],
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
    embedded: &HashMap<LocalId, BTreeSet<queries::ClosureTarget>>,
    aliases: &HashMap<LocalId, Vec<LocalId>>,
) {
    // A by-reference capture passes the address of its source local.
    let mut address_of: HashMap<LocalId, LocalId> = HashMap::new();
    for block in &body.blocks {
        diag::cancel::checkpoint();
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            if let Stmt::Assign(dst, Rvalue::AddressOf(Operand::Copy(src))) = stmt {
                address_of.insert(*dst, *src);
            }
        }
    }
    for block in &body.blocks {
        diag::cancel::checkpoint();
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            let Stmt::Assign(_, Rvalue::CallClosure { callee, .. }) = stmt else {
                continue;
            };
            let Some(callee_local) = operand_local(callee) else {
                continue;
            };
            // A directly-called closure value is callable until the binding's last use
            // (its drop), as before.
            if let Some(targets) = queries::closure_call_targets(body, callee) {
                let Some(end) = fn_live.last_use.get(&callee_local).copied() else {
                    continue;
                };
                extend_for_targets(accesses, &targets, &address_of, end);
                continue;
            }
            // A value loaded out of an aggregate or field: the closure it carries is
            // callable until the aggregate family's last use, so every capture stays
            // live across the whole window, not just to the field load.
            let Some(place) =
                closure_targets_through_place(body, cx, tables, callee, embedded, aliases)
            else {
                continue;
            };
            let Some(end) = place
                .family
                .iter()
                .filter_map(|local| fn_live.last_use.get(local).copied())
                .max()
            else {
                continue;
            };
            extend_for_targets(accesses, &place.targets, &address_of, end);
        }
    }
}

/// Extends every captured view's access end to `end`.
fn extend_for_targets(
    accesses: &mut [Access],
    targets: &[queries::ClosureTarget],
    address_of: &HashMap<LocalId, LocalId>,
    end: Point,
) {
    for target in targets {
        for capture in target.captures.iter().flatten() {
            let source = address_of.get(capture).copied().unwrap_or(*capture);
            for access in accesses
                .iter_mut()
                .filter(|a| !a.synthetic && a.local == source && a.roots.is_some())
            {
                if access.end.is_none_or(|current| end > current) {
                    access.end = Some(access.end.unwrap_or(end).max(end));
                    access.extended = true;
                    // A closure can run past the liveness of the binding, so the region is the
                    // union of the point set and the extension. A loop-carried region keeps its
                    // block set, to which the blocks of both are added (conservative, A11-04).
                    if let Some(points) = access.points.take() {
                        if let Some(blocks) = &mut access.live_blocks {
                            blocks.extend(points.iter().map(|p| p.0));
                            blocks.extend(access.start.0..=end.0);
                        }
                    }
                }
            }
        }
    }
}

/// The closures each local's value may carry (A54-14).
///
/// A closure stored in a struct/tuple field or array element is still callable
/// through that place. MIR has no per-field place at this level, so the map is a
/// may-set over the whole local: a closure embedded in any component is included.
/// That is conservative in the sound direction - it can only extend a capture's
/// region, never shorten it. A value that arrives from another function (a call
/// result or a parameter) is unknown here and contributes nothing; a closure passed
/// to another function that calls it stays outside this rule (E5410 still bounds
/// the escape).
fn embedded_closure_targets(
    body: &mir::MirBody,
) -> HashMap<LocalId, BTreeSet<queries::ClosureTarget>> {
    let mut embedded: HashMap<LocalId, BTreeSet<queries::ClosureTarget>> = HashMap::new();
    let mut changed = true;
    while changed {
        diag::cancel::checkpoint();
        changed = false;
        for block in &body.blocks {
            diag::cancel::checkpoint();
            for stmt in &block.stmts {
                diag::cancel::checkpoint();
                match stmt {
                    Stmt::Assign(dst, rvalue) => match rvalue {
                        Rvalue::ClosureCtor { id, captures, .. } => {
                            let target = queries::ClosureTarget {
                                id: *id,
                                captures: captures.iter().map(operand_local).collect(),
                            };
                            changed |= embedded.entry(*dst).or_default().insert(target);
                        }
                        Rvalue::Use(op) | Rvalue::Field(op, ..) | Rvalue::Index(op, ..) => {
                            if let Some(src) = operand_local(op) {
                                changed |= propagate_embedded(&mut embedded, src, *dst);
                            }
                        }
                        Rvalue::AccessRef { base, .. } => {
                            if let Some(src) = operand_local(base) {
                                changed |= propagate_embedded(&mut embedded, src, *dst);
                            }
                        }
                        Rvalue::AccessIndexRef { base, .. } => {
                            if let Some(src) = operand_local(base) {
                                changed |= propagate_embedded(&mut embedded, src, *dst);
                            }
                        }
                        Rvalue::MoveField { base, .. }
                        | Rvalue::MovePayload { base, .. }
                        | Rvalue::MoveIndex { base, .. } => {
                            if let Some(src) = operand_local(base) {
                                changed |= propagate_embedded(&mut embedded, src, *dst);
                            }
                        }
                        Rvalue::StructCtor { args, .. } => {
                            for arg in args {
                                if let Some(src) = operand_local(arg) {
                                    changed |= propagate_embedded(&mut embedded, src, *dst);
                                }
                            }
                        }
                        Rvalue::ArrayCtor { elems, .. } => {
                            for elem in elems {
                                if let Some(src) = operand_local(elem) {
                                    changed |= propagate_embedded(&mut embedded, src, *dst);
                                }
                            }
                        }
                        _ => {}
                    },
                    Stmt::StoreField { base, value, .. }
                    | Stmt::StoreTupleField { base, value, .. } => {
                        if let Some(src) = operand_local(value) {
                            changed |= propagate_embedded(&mut embedded, src, *base);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    embedded
}

fn propagate_embedded(
    embedded: &mut HashMap<LocalId, BTreeSet<queries::ClosureTarget>>,
    src: LocalId,
    dst: LocalId,
) -> bool {
    let Some(targets) = embedded.get(&src).cloned() else {
        return false;
    };
    let entry = embedded.entry(dst).or_default();
    let before = entry.len();
    entry.extend(targets);
    entry.len() != before
}

/// Groups locals that may denote the same aggregate value: a copy/move alias and a
/// field projection. A capture carried by a closure stored in the aggregate is live
/// until every alias of that aggregate has had its last use (A54-14).
pub(crate) fn place_aliases(body: &mir::MirBody) -> HashMap<LocalId, Vec<LocalId>> {
    let mut aliases: HashMap<LocalId, Vec<LocalId>> = HashMap::new();
    fn link(aliases: &mut HashMap<LocalId, Vec<LocalId>>, a: LocalId, b: LocalId) {
        aliases.entry(a).or_default().push(b);
        aliases.entry(b).or_default().push(a);
    }
    for block in &body.blocks {
        diag::cancel::checkpoint();
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            let Stmt::Assign(dst, rvalue) = stmt else {
                continue;
            };
            let source = match rvalue {
                Rvalue::Use(op) | Rvalue::Field(op, ..) | Rvalue::Index(op, ..) => {
                    operand_local(op)
                }
                Rvalue::AccessRef { base, .. } => operand_local(base),
                Rvalue::AccessIndexRef { base, .. } => operand_local(base),
                Rvalue::MoveField { base, .. }
                | Rvalue::MovePayload { base, .. }
                | Rvalue::MoveIndex { base, .. } => operand_local(base),
                _ => None,
            };
            if let Some(source) = source {
                link(&mut aliases, *dst, source);
            }
        }
    }
    aliases
}

fn place_family(aliases: &HashMap<LocalId, Vec<LocalId>>, root: LocalId) -> HashSet<LocalId> {
    let mut family = HashSet::new();
    let mut work = vec![root];
    while let Some(local) = work.pop() {
        diag::cancel::checkpoint();
        if !family.insert(local) {
            continue;
        }
        if let Some(next) = aliases.get(&local) {
            work.extend(next.iter().copied());
        }
    }
    family
}

/// The statically-known closures a place may hold, and the aggregate family they
/// belong to (A54-14).
struct PlaceClosureTargets {
    targets: Vec<queries::ClosureTarget>,
    family: HashSet<LocalId>,
}

/// Resolves a call through a place (a field of a struct/tuple, or a local derived
/// from one) to the closures that place may carry.
///
/// Returns `None` (unknown) unless every member of the place family is built from
/// constructors, copies and field projections visible in this body: a parameter, a
/// call result, or a field written from such a value could carry a closure this body
/// does not know. This keeps the historical `Unknown` fallback for a closure passed
/// to another function that calls it (the residual of A54-14).
fn closure_targets_through_place(
    body: &mir::MirBody,
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
    callee: &Operand,
    embedded: &HashMap<LocalId, BTreeSet<queries::ClosureTarget>>,
    aliases: &HashMap<LocalId, Vec<LocalId>>,
) -> Option<PlaceClosureTargets> {
    let callee_local = operand_local(callee)?;
    let family = place_family(aliases, callee_local);
    // A call may store an unknown closure into the aggregate through an argument
    // (e.g. `install(holder, f)`); the contents are no longer statically known.
    if family_passed_to_call(body, &family) {
        return None;
    }
    for local in &family {
        if !place_value_known(body, cx, tables, *local, &mut HashSet::new()) {
            return None;
        }
    }
    let mut targets: BTreeSet<queries::ClosureTarget> = BTreeSet::new();
    for local in &family {
        if let Some(found) = embedded.get(local) {
            targets.extend(found.iter().cloned());
        }
    }
    if targets.is_empty() {
        return None;
    }
    Some(PlaceClosureTargets {
        targets: targets.into_iter().collect(),
        family,
    })
}

/// Whether any local in `family` is passed as an argument to a call, which may
/// write an unknown closure into the aggregate (A54-14, conservative guard).
fn family_passed_to_call(body: &mir::MirBody, family: &HashSet<LocalId>) -> bool {
    for block in &body.blocks {
        diag::cancel::checkpoint();
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            let Stmt::Assign(_, rvalue) = stmt else {
                continue;
            };
            let args = match rvalue {
                Rvalue::Call { args, .. }
                | Rvalue::CallClosure { args, .. }
                | Rvalue::VirtualCall { args, .. }
                | Rvalue::InterfaceCall { args, .. } => args,
                _ => continue,
            };
            if args
                .iter()
                .filter_map(operand_local)
                .any(|local| family.contains(&local))
            {
                return true;
            }
        }
    }
    false
}

/// Whether every closure the value of `local` may carry is statically known: its
/// definitions are constructors, copies and projections (never a call, a global load
/// or a parameter), and every field it stores from is known too. A value that cannot
/// carry a closure by type is trivially known.
fn place_value_known(
    body: &mir::MirBody,
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
    local: LocalId,
    visiting: &mut HashSet<LocalId>,
) -> bool {
    if !visiting.insert(local) {
        // A cycle (a loop-carried value) is not proven known.
        return false;
    }
    let mut defined = false;
    let mut known = true;
    for block in &body.blocks {
        diag::cancel::checkpoint();
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            match stmt {
                Stmt::Assign(dst, rvalue) if *dst == local => {
                    defined = true;
                    if !rvalue_known(body, cx, tables, rvalue, visiting) {
                        known = false;
                    }
                }
                // A field store can add a closure to the value without defining it.
                Stmt::StoreField { base, value, .. }
                | Stmt::StoreTupleField { base, value, .. }
                    if *base == local && !operand_known(body, cx, tables, value, visiting) =>
                {
                    known = false;
                }
                _ => {}
            }
        }
    }
    visiting.remove(&local);
    defined && known
}

fn operand_known(
    body: &mir::MirBody,
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
    operand: &Operand,
    visiting: &mut HashSet<LocalId>,
) -> bool {
    match operand {
        Operand::Const(_, _) => true,
        Operand::Copy(local) | Operand::Move(local) => {
            let can_carry = body
                .locals
                .iter()
                .find(|l| l.id == *local)
                .is_some_and(|l| holds_slice(cx, tables, l.ty, 0));
            !can_carry || place_value_known(body, cx, tables, *local, visiting)
        }
    }
}

fn rvalue_known(
    body: &mir::MirBody,
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
    rvalue: &Rvalue,
    visiting: &mut HashSet<LocalId>,
) -> bool {
    match rvalue {
        Rvalue::ClosureCtor { .. } => true,
        Rvalue::Use(op)
        | Rvalue::Field(op, ..)
        | Rvalue::Index(op, ..)
        | Rvalue::AddressOf(op)
        | Rvalue::AccessRef { base: op, .. }
        | Rvalue::AccessIndexRef { base: op, .. } => operand_known(body, cx, tables, op, visiting),
        Rvalue::MoveField { base, .. }
        | Rvalue::MovePayload { base, .. }
        | Rvalue::MoveIndex { base, .. } => operand_known(body, cx, tables, base, visiting),
        Rvalue::StructCtor { args, .. } => args
            .iter()
            .all(|arg| operand_known(body, cx, tables, arg, visiting)),
        Rvalue::ArrayCtor { elems, .. } => elems
            .iter()
            .all(|elem| operand_known(body, cx, tables, elem, visiting)),
        // A call result, a global/static load and any other source may carry a
        // closure this body does not see.
        _ => false,
    }
}

fn check_stmt(
    stmt: &Stmt,
    point: Point,
    accesses: &[Access],
    read_locals: &HashSet<LocalId>,
    groups: &HandleGroups,
    def_points: &HashMap<LocalId, Point>,
    errors: &mut Vec<Diagnostic>,
) {
    match stmt {
        Stmt::StoreField { base, field, .. } => {
            // G08 (Phase 25 rev 4): a store through the read binding itself
            // is always a violation (pre-existing rule); a store through a
            // handle that shares a group with a `read`-accessed object
            // mutates that object, with field paths narrowing.
            let mut reported = false;
            if read_locals.contains(base) {
                errors.push(
                    Diagnostic::error("E1001", "cannot mutate through a `read` access")
                        .with_primary(span_of_access(accesses, *base), "mutation through `read`"),
                );
                reported = true;
            }
            if !reported {
                for access in accesses.iter().filter(|a| a.kind == AccessKind::Read) {
                    // The conflict is bounded by the read region (`access.end`): a
                    // field store after the read's last use is not a mutation
                    // "through" the access (A11-03). A view access names its roots,
                    // so the store overlaps only a root place at this field path (an
                    // aggregate's carried owners are not its own field slots).
                    let overlaps = match &access.roots {
                        Some(roots) => {
                            !roots.unknown
                                && roots.set.iter().any(|(root, path)| {
                                    groups.same(*root, *base)
                                        && alias::paths_overlap(path, std::slice::from_ref(field))
                                })
                        }
                        None => {
                            groups.same(access.base, *base)
                                && alias::paths_overlap(&access.path, std::slice::from_ref(field))
                        }
                    };
                    if overlaps && active_at(access, point) {
                        errors.push(
                            Diagnostic::error("E1001", "cannot mutate through a `read` access")
                                .with_primary(access.span, "mutation through `read`"),
                        );
                        break;
                    }
                }
            }
        }
        // A tuple element has no `DefId`; treat the store as a whole-base
        // mutation (an empty path overlaps every access to the base).
        Stmt::StoreTupleField { base, .. } => {
            let mut reported = false;
            if read_locals.contains(base) {
                errors.push(
                    Diagnostic::error("E1001", "cannot mutate through a `read` access")
                        .with_primary(span_of_access(accesses, *base), "mutation through `read`"),
                );
                reported = true;
            }
            if !reported {
                for access in accesses.iter().filter(|a| a.kind == AccessKind::Read) {
                    // Bounded by the read region, as the field store above (A11-03);
                    // a view access is matched through its roots.
                    let overlaps = match &access.roots {
                        Some(roots) => {
                            !roots.unknown
                                && roots.set.iter().any(|(root, path)| {
                                    groups.same(*root, *base) && alias::paths_overlap(path, &[])
                                })
                        }
                        None => {
                            groups.same(access.base, *base)
                                && alias::paths_overlap(&access.path, &[])
                        }
                    };
                    if overlaps && active_at(access, point) {
                        errors.push(
                            Diagnostic::error("E1001", "cannot mutate through a `read` access")
                                .with_primary(access.span, "mutation through `read`"),
                        );
                        break;
                    }
                }
            }
        }
        Stmt::Assign(local, rvalue) => {
            // A nested match may duplicate a fallback arm in several blocks.
            // Each by-reference payload projection declares a pattern binding
            // (like AccessRef), even when def_point records another copy.
            // By-value reads still need the definition check (Phase 12 §5.5).
            let is_mutation = !matches!(
                rvalue,
                Rvalue::AccessRef { .. } | Rvalue::Payload { by_ref: true, .. }
            ) && def_points.get(local) != Some(&point);
            if is_mutation && read_locals.contains(local) {
                errors.push(
                    Diagnostic::error("E1001", "cannot mutate through a `read` access")
                        .with_primary(
                            span_of_access(accesses, *local),
                            "assignment through `read`",
                        ),
                );
            }
            // Phase 11 §5.3: a whole-owner assignment during a live read
            // conflicts just like an element store (E1101).
            if is_mutation {
                if let Some(access) = accesses.iter().find(|a| {
                    a.kind == AccessKind::Read
                        // A branch assigning a new view starts its own loan here.
                        && !(a.synthetic && a.local == *local && a.start == point)
                        && groups.same(a.base, *local)
                        && active_at(a, point)
                }) {
                    errors.push(
                        Diagnostic::error("E1101", "conflicting `read` and `write` accesses")
                            .with_primary(access.span, "this access is still active"),
                    );
                }
            }
            // An element store through a `read` binding (`buffer[i] = v` with
            // `read buffer`) mutates the viewed storage the same way a field
            // store does (Phase 54 rev 9 condition 2).
            if let Rvalue::IndexSet {
                base: Operand::Copy(base) | Operand::Move(base),
                ..
            } = rvalue
            {
                if read_locals.contains(base) {
                    errors.push(
                        Diagnostic::error("E1001", "cannot mutate through a `read` access")
                            .with_primary(
                                span_of_access(accesses, *base),
                                "element store through `read`",
                            ),
                    );
                } else if let Some(access) = accesses.iter().find(|a| {
                    // Phase 12 §5.5: a per-element access is conservatively over
                    // the base, so an element store through the owner conflicts
                    // with a live read access on it (E1101). A view read
                    // (`roots`) is already reported by `check_owner_uses`.
                    a.kind == AccessKind::Read
                        && a.roots.is_none()
                        && groups.same(a.base, *base)
                        && active_at(a, point)
                }) {
                    errors.push(
                        Diagnostic::error("E1101", "conflicting `read` and `write` accesses")
                            .with_primary(access.span, "this access is still active"),
                    );
                }
            }
            check_moves_in_rvalue(
                rvalue,
                def_points
                    .get(local)
                    .filter(|p| **p == point)
                    .map(|_| *local),
                point,
                accesses,
                groups,
                errors,
            );
        }
        _ => {
            for op in mir::walk::stmt_operands(stmt) {
                if let Operand::Move(local) = op {
                    check_move(*local, None, point, accesses, groups, errors);
                }
            }
        }
    }
}

fn check_term(
    term: &Terminator,
    point: Point,
    accesses: &[Access],
    groups: &HandleGroups,
    errors: &mut Vec<Diagnostic>,
) {
    let op = match term {
        Terminator::Branch { cond, .. } => Some(cond),
        Terminator::Return(Some(op)) => Some(op),
        _ => None,
    };
    if let Some(Operand::Move(local)) = op {
        check_move(*local, None, point, accesses, groups, errors);
    }
}

fn check_moves_in_rvalue(
    rvalue: &Rvalue,
    destination: Option<LocalId>,
    point: Point,
    accesses: &[Access],
    groups: &HandleGroups,
    errors: &mut Vec<Diagnostic>,
) {
    // A move inside any rvalue — including the raw-pointer/pin forms — is a
    // move for access checking (A23-02 / RC-04).
    for op in cfg::narrow_rvalue_operands(rvalue) {
        if let Operand::Move(local) = op {
            check_move(*local, destination, point, accesses, groups, errors);
        }
    }
}

fn check_move(
    local: LocalId,
    destination: Option<LocalId>,
    point: Point,
    accesses: &[Access],
    groups: &HandleGroups,
    errors: &mut Vec<Diagnostic>,
) {
    for access in accesses {
        // A synthesized access is the binding's own sequence: a move of that binding
        // does not conflict with it.
        if access.synthetic
            && (access.local == local
                || (Some(access.local) == destination && access.start == point))
        {
            // The destination's loan starts after its initializer consumes its
            // inputs; it cannot conflict with creating that same destination.
            continue;
        }
        // Phase 54 rev 17 (54-B1): a view access names its roots, not its own local,
        // so moving the **owner** while a derived view is live is the same conflict
        // (`let v: Slice = xs; let ys = xs;` would free the block `v` reads).
        let reaches = match &access.roots {
            Some(roots) if !roots.unknown => roots.set.iter().any(|(root, _)| *root == local),
            // A view whose roots are unknown keeps the pre-existing base comparison;
            // fail-closing every move against it would reject unrelated code.
            Some(_) => false,
            None => places_overlap(access.base, &access.path, local, &[], groups),
        };
        if !reaches {
            continue;
        }
        if active_at(access, point) {
            errors.push(
                Diagnostic::error(
                    "E1103",
                    "cannot move a value while an access to it is active",
                )
                .with_primary(access.span, "access is still active here"),
            );
        }
    }
}

/// A resolved call effect on one caller place.
struct CallerEffect {
    local: LocalId,
    path: Vec<DefId>,
    read: bool,
    modify: bool,
}

fn active_at(access: &Access, point: Point) -> bool {
    if let Some(points) = &access.points {
        return points.contains(&point);
    }
    if access.start > point {
        return false;
    }
    match (&access.live_blocks, access.end) {
        // Loop-carried: active only in its live blocks (Phase 13 rev 2).
        (Some(blocks), _) => blocks.contains(&point.0),
        (None, Some(end)) => point <= end,
        (None, None) => true,
    }
}

/// The roots of `local` at a call: the latest recorded definition at or before
/// `point`. A view argument is a compiler temporary defined by the call's own
/// argument evaluation, so its definition is in the same block.
fn effect_roots_at(defs: &[view_roots::ViewDef], local: LocalId, point: Point) -> Option<Roots> {
    defs.iter()
        .filter(|d| d.local == local && (d.block, d.index as u32) <= point)
        .max_by_key(|d| (d.block, d.index))
        .map(|d| d.roots.clone())
}

/// Whether a resolved call effect may touch the storage a view access covers
/// (Phase 54 rev 17, 54-B1). A view access names its **roots**, not its own
/// local, so an effect on a view argument must be matched through the
/// argument's roots; matching only `base` missed `let v: Slice = xs; bump(xs)`
/// while `v` is live.
fn effect_touches_access(
    access: &Access,
    effect: &CallerEffect,
    defs: &[view_roots::ViewDef],
    point: Point,
    groups: &HandleGroups,
) -> bool {
    let Some(roots) = &access.roots else {
        return (effect.local == access.base || groups.same(effect.local, access.base))
            && alias::paths_overlap(&access.path, &effect.path);
    };
    if roots.unknown {
        return true;
    }
    match effect_roots_at(defs, effect.local, point) {
        Some(effect_roots) if !effect_roots.unknown => {
            effect_roots.set.iter().any(|(local, path)| {
                roots.set.iter().any(|(root, root_path)| {
                    (*root == *local || groups.same(*root, *local))
                        && alias::paths_overlap(root_path, path)
                })
            })
        }
        // The effect local is not a tracked view: compare the access's roots
        // with the local itself (a direct effect on the owner).
        _ => roots
            .set
            .iter()
            .any(|(root, path)| *root == effect.local && alias::paths_overlap(path, &effect.path)),
    }
}

fn operand_local(op: &Operand) -> Option<LocalId> {
    match op {
        Operand::Copy(local) | Operand::Move(local) => Some(*local),
        Operand::Const(_, _) => None,
    }
}

/// A move into opaque storage (e.g. Array.push) loses the source lifetime.
/// Consult the retention summary so a consumer that only reads the bytes
/// can still take the view by value. Use the state at the call, including
/// all incoming branches, rather than the last definition in block order.
#[allow(clippy::too_many_arguments)]
fn check_retained_views<'a>(
    body: &mir::MirBody,
    point: Point,
    call: &Rvalue,
    views: &view_roots::ViewRoots,
    modes: &HashMap<DefId, Vec<HirAccess>>,
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
    retention: impl Fn() -> &'a queries::RetentionMap,
    errors: &mut Vec<Diagnostic>,
) {
    let Rvalue::Call {
        def, args, span, ..
    } = call
    else {
        return;
    };
    let Some(params) = modes.get(def) else {
        return;
    };
    for (index, (arg, mode)) in args.iter().zip(params).enumerate() {
        if *mode != HirAccess::Move {
            continue;
        }
        let Some(local) = operand_local(arg) else {
            continue;
        };
        if !ty::meta::shared_view(cx, tables, body.locals[local as usize].ty) {
            continue;
        }
        let state = views.state_before(body, point.0, point.1 as usize);
        let borrowed = state.get(&local).is_some_and(|roots| {
            roots.set.iter().any(|(root, _)| {
                matches!(
                    cx.kind(cx.resolve(body.locals[*root as usize].ty)),
                    ty::TyKind::Struct(owner, _) if Some(*owner) == tables.owned_string_type
                )
            })
        });
        if borrowed && retention().may_retain(body, call, index) {
            errors.push(
                Diagnostic::error("E5410", "a borrowed string slice escapes its owner")
                    .with_primary(*span, "store an owned string instead"),
            );
        }
    }
}

/// Only the canonical String append methods rebase a slice into their
/// own buffer on growth. This exception ends at the argument's last use.
fn rebases_input(call: &Rvalue, view: LocalId, tables: &ty::TypeTables, defs: &DefTable) -> bool {
    let (Some(owner), Rvalue::Call { def, args, .. }) = (tables.owned_string_type, call) else {
        return false;
    };
    let name = &defs.get(*def).name;
    matches!(name.as_ref(), "push_str" | "try_push_str")
        && tables.methods.get(&(owner, name.clone())) == Some(def)
        && args.get(1).and_then(operand_local) == Some(view)
}

/// Checks one call rvalue's resolved effects against the accesses live at
/// its program point (Phase 23 rev 2, G04; dynamic-call refinement rev 3).
/// Direct calls translate callee formal effects through actual arguments.
/// Virtual/interface calls use a **sound receiver effect** bounded by the
/// dispatch contract, plus conservative whole-value read+modify on the
/// explicit non-receiver arguments. Closure calls union the effects of the
/// statically-known targets (Phase 23 closure-target union); unknown callees
/// (no MIR body), unresolvable closures, and targets that may touch their
/// environment by reference are the conservative `Unknown` fallback.
#[allow(clippy::too_many_arguments)]
fn check_call_effects(
    defs: &DefTable,
    fn_live: &FnLive,
    point: Point,
    rvalue: &Rvalue,
    accesses: &[Access],
    groups: &HandleGroups,
    effects: &alias::EffectMap,
    borrows_env: &BTreeSet<u32>,
    body: &mir::MirBody,
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
    embedded: &HashMap<LocalId, BTreeSet<queries::ClosureTarget>>,
    aliases: &HashMap<LocalId, Vec<LocalId>>,
    view_defs: &[view_roots::ViewDef],
    errors: &mut Vec<Diagnostic>,
) {
    let mut resolved: Vec<CallerEffect> = Vec::new();
    let mut unknown = false;
    let mut indirect_note: Option<&str> = None;
    let mut call_span: Option<span::Span> = None;
    // Phase 54 rev 17 (54-B1): the locals this call passes (the callee of an indirect call
    // included). The synthetic access a view argument carries is the argument's own use, so
    // an unknown callee cannot conflict with it: it may only touch that storage through the
    // handle it was given, which is exactly what the loan permits.
    let mut call_args: Vec<LocalId> = Vec::new();
    match rvalue {
        Rvalue::Call {
            def, args, span, ..
        } => {
            call_span = Some(*span);
            match effects.map.get(def) {
                Some(fx) => {
                    for (i, arg) in args.iter().enumerate() {
                        let Some(local) = operand_local(arg) else {
                            continue;
                        };
                        for place in fx.reads.iter().filter(|pl| pl.param == i) {
                            resolved.push(CallerEffect {
                                local,
                                path: place.path.clone(),
                                read: true,
                                modify: false,
                            });
                        }
                        for place in fx.modifies.iter().filter(|pl| pl.param == i) {
                            resolved.push(CallerEffect {
                                local,
                                path: place.path.clone(),
                                read: false,
                                modify: true,
                            });
                        }
                    }
                }
                None => unknown = true,
            }
        }
        Rvalue::VirtualCall {
            recv, slot, args, ..
        } => {
            if !push_dynamic_receiver_effect(recv, *slot, false, body, cx, tables, &mut resolved) {
                unknown = true;
            }
            push_dynamic_arg_effects(args, &mut resolved);
        }
        Rvalue::InterfaceCall {
            recv, slot, args, ..
        } => {
            if !push_dynamic_receiver_effect(recv, *slot, true, body, cx, tables, &mut resolved) {
                unknown = true;
            }
            push_dynamic_arg_effects(args, &mut resolved);
        }
        Rvalue::CallClosure { callee, args, .. } => {
            // Closure-target union: translate each statically-known target's
            // summary through the call arguments, exactly as a direct call
            // translates its callee. A closure reached through a field/aggregate
            // place is resolved from the aggregate (A54-14) instead of falling back
            // to `Unknown`. Anything unresolvable keeps the `Unknown` fallback.
            let targets = queries::closure_call_targets(body, callee).or_else(|| {
                closure_targets_through_place(body, cx, tables, callee, embedded, aliases)
                    .map(|place| place.targets)
            });
            match targets {
                Some(targets) if !targets.iter().any(|t| borrows_env.contains(&t.id)) => {
                    if let Some(local) = operand_local(callee) {
                        resolved.push(CallerEffect {
                            local,
                            path: Vec::new(),
                            read: true,
                            modify: false,
                        });
                    }
                    indirect_note = Some(
                        "resolved closure call: bounded by the target's effects on the arguments",
                    );
                    for target in &targets {
                        match effects.closures.get(&target.id) {
                            Some(target_fx) => {
                                for (i, arg) in args.iter().enumerate() {
                                    let Some(local) = operand_local(arg) else {
                                        continue;
                                    };
                                    for place in target_fx.reads.iter().filter(|pl| pl.param == i) {
                                        resolved.push(CallerEffect {
                                            local,
                                            path: place.path.clone(),
                                            read: true,
                                            modify: false,
                                        });
                                    }
                                    for place in
                                        target_fx.modifies.iter().filter(|pl| pl.param == i)
                                    {
                                        resolved.push(CallerEffect {
                                            local,
                                            path: place.path.clone(),
                                            read: false,
                                            modify: true,
                                        });
                                    }
                                }
                            }
                            None => unknown = true,
                        }
                    }
                }
                _ => unknown = true,
            }
        }
        _ => return,
    }

    match rvalue {
        Rvalue::Call { args, .. } => {
            call_args.extend(args.iter().filter_map(operand_local));
        }
        Rvalue::CallClosure { callee, args, .. } => {
            call_args.extend(args.iter().filter_map(operand_local));
            // A closure runs on its environment: its captures are the call's own
            // inputs, not accesses it conflicts with (the unknown fallback below).
            // The capture operand may be an `AccessRef` temporary, so the named
            // binding it derives from is the access that must be exempted.
            if let Some(targets) = queries::closure_call_targets(body, callee) {
                for target in targets {
                    for capture in target.captures.iter().flatten() {
                        call_args.push(*capture);
                        call_args.push(chain_base(body, *capture));
                    }
                }
            }
        }
        Rvalue::VirtualCall { recv, args, .. } | Rvalue::InterfaceCall { recv, args, .. } => {
            call_args.extend(operand_local(recv));
            call_args.extend(args.iter().filter_map(operand_local));
        }
        _ => {}
    }

    // The explicit receiver loan and the inferred cursor loan can describe
    // the very same conflict. Keep distinct sites, but report each only once.
    let mut reported = HashSet::new();
    for access in accesses.iter() {
        if !active_at(access, point) {
            continue;
        }
        // The view this statement creates is the call's own result, so the call's
        // effects on its roots are the loan it establishes, not a conflict with it
        // (`let write view = self.storage.slice_mut()`).
        let creates_view = access.synthetic && access.start == point;
        // A shared view is only a read of its source. Passing the view does
        // not license a write through a different argument of the same call.
        if access.synthetic && resolved.iter().any(|ce| ce.local == access.local) {
            let ty = body.locals[access.local as usize].ty;
            if !ty::meta::shared_view(cx, tables, ty) {
                continue;
            }
            if rebases_input(rvalue, access.local, tables, defs)
                && !view_live_at(body, fn_live, access.local, (point.0, point.1 + 1))
            {
                continue;
            }
        }
        let mut rank: u8 = 0;
        for ce in resolved.iter() {
            if creates_view
                || (access.synthetic && ce.local == access.local)
                || !effect_touches_access(access, ce, view_defs, point, groups)
            {
                continue;
            }
            if ce.modify
                && !ce.path.is_empty()
                && access.synthetic
                && access.kind == AccessKind::Read
                && access.roots.is_some()
                && body
                    .locals
                    .iter()
                    .any(|l| l.id == ce.local && ty::meta::borrowed_cursor(cx, tables, l.ty))
            {
                continue;
            }
            let r = alias::classify_conflict(access.kind == AccessKind::Write, ce.read, ce.modify);
            rank = rank.max(match r {
                alias::ConflictResult::NoConflict => 0,
                alias::ConflictResult::ReadWrite => 1,
                alias::ConflictResult::WriteWrite | alias::ConflictResult::Unknown => 2,
            });
        }
        if unknown && !creates_view && !(access.synthetic && call_args.contains(&access.local)) {
            rank = rank.max(if access.kind == AccessKind::Write {
                2
            } else {
                1
            });
        }
        if rank == 0 {
            continue;
        }
        let (code, message) = if rank == 2 && access.kind == AccessKind::Write {
            ("E1102", "call may conflict with an active `write` access")
        } else {
            ("E1101", "call may conflict with an active access")
        };
        if !reported.insert((code, access.span)) {
            continue;
        }
        let diagnostic = match call_span {
            Some(span) => Diagnostic::error(code, message)
                .with_primary(span, "call may touch this place")
                .with_secondary(access.span),
            None => {
                let note = if unknown {
                    "indirect or dynamic call with unknown effects"
                } else {
                    indirect_note.unwrap_or(
                        "dynamic dispatch bounds this call to the receiver and arguments",
                    )
                };
                Diagnostic::error(code, message)
                    .with_primary(access.span, "access is still active here")
                    .with_note(Diagnostic::note(note))
            }
        };
        errors.push(diagnostic);
    }
}

/// Access mode of each parameter of every callee with a body, in declaration order
/// (phase 12 §5.7). A parameter without a modifier is `Owned`.
fn param_access_modes(mir: &Mir) -> HashMap<DefId, Vec<HirAccess>> {
    let mut out = HashMap::new();
    for body in mir.bodies.iter().filter(|b| b.closure.is_none()) {
        diag::cancel::checkpoint();
        let modes = body
            .locals
            .iter()
            .take(body.arg_count)
            .map(|l| l.access)
            .collect();
        out.entry(body.owner).or_insert(modes);
    }
    out
}

/// One projection below a call argument's root binding (phase 12 §5.7).
#[derive(Clone, Copy, PartialEq)]
enum PlaceStep {
    Field(DefId),
    Tuple(u32),
    /// Any element of one base: element places overlap each other (phase 12 §5.5).
    Index,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ArgRoot {
    Local(LocalId),
    Global(DefId),
    Capture(u32),
}

/// The place a direct call argument designates (phase 12 §5.7): its root binding, the
/// projections below it, and whether the argument is itself an access handle (`AccessRef`),
/// whose declaration the access checker already reports against live accesses.
struct ArgPlace {
    root: ArgRoot,
    steps: Vec<PlaceStep>,
    handle: bool,
}

/// Resolves the place a call argument designates. A named binding designates itself; a
/// temporary designates the place it projects or copies, and any other temporary (a call
/// result, an arithmetic result) designates none, so it holds no access across the call.
fn arg_place(body: &mir::MirBody, cx: &ty::TyCtx, local: LocalId, depth: u32) -> Option<ArgPlace> {
    if depth > 32 {
        return None;
    }
    let is_named = !body
        .locals
        .iter()
        .find(|l| l.id == local)?
        .name
        .as_ref()
        .starts_with('$');
    let own = || ArgPlace {
        root: ArgRoot::Local(local),
        steps: Vec::new(),
        handle: false,
    };
    let defs_of: Vec<&Rvalue> = body
        .blocks
        .iter()
        .flat_map(|b| b.stmts.iter())
        .filter_map(|s| match s {
            Stmt::Assign(dst, rv) if *dst == local => Some(rv),
            _ => None,
        })
        .collect();
    let [def] = defs_of.as_slice() else {
        return is_named.then(own);
    };
    let storage = match def {
        Rvalue::GlobalAddr { def, .. } | Rvalue::GlobalLoad { def, .. } => {
            Some(ArgRoot::Global(*def))
        }
        Rvalue::EnvAddr { index, .. } | Rvalue::EnvLoad { index, .. } => {
            Some(ArgRoot::Capture(*index))
        }
        _ => None,
    };
    if let Some(root) = storage {
        return Some(ArgPlace {
            root,
            steps: Vec::new(),
            handle: false,
        });
    }
    let (base, extra, handle) = match def {
        Rvalue::AccessRef { base, path, .. } => (
            base,
            path.iter()
                .map(|(f, _)| PlaceStep::Field(*f))
                .collect::<Vec<PlaceStep>>(),
            body.access.iter().any(|a| a.local == local && !a.loan_only),
        ),
        Rvalue::AccessIndexRef {
            base, index, path, ..
        } => {
            let base_ty = body
                .locals
                .iter()
                .find(|l| Some(l.id) == operand_local(base))?
                .ty;
            let step = match (cx.kind(cx.resolve(base_ty)), index) {
                (ty::TyKind::Tuple(_), Operand::Const(hir::Const::Int(i), _)) => {
                    PlaceStep::Tuple(*i as u32)
                }
                _ => PlaceStep::Index,
            };
            let mut steps = vec![step];
            steps.extend(path.iter().map(|(f, _)| PlaceStep::Field(*f)));
            (base, steps, false)
        }
        _ if is_named => return Some(own()),
        Rvalue::Field(base, f, _) => (base, vec![PlaceStep::Field(*f)], false),
        Rvalue::TupleField { value, index, .. } => (value, vec![PlaceStep::Tuple(*index)], false),
        Rvalue::Index(base, _, _) => (base, vec![PlaceStep::Index], false),
        Rvalue::Use(base) => (base, Vec::new(), false),
        _ => return None,
    };
    let inner = arg_place(body, cx, operand_local(base)?, depth + 1)?;
    let mut steps = inner.steps;
    steps.extend(extra);
    Some(ArgPlace {
        root: inner.root,
        steps,
        handle,
    })
}

/// Whether two projections below one base may name overlapping state: the shorter one is a
/// prefix of the other, and two element steps (or an element and a field) always overlap.
fn steps_overlap(a: &[PlaceStep], b: &[PlaceStep]) -> bool {
    a.iter().zip(b).all(|(x, y)| match (x, y) {
        (PlaceStep::Field(f), PlaceStep::Field(g)) => f == g,
        (PlaceStep::Tuple(i), PlaceStep::Tuple(j)) => i == j,
        _ => true,
    })
}

/// Checks the arguments of each direct call against each other (phase 12 §5.7): two
/// arguments with a `read`/`write`/`move` parameter, whose places overlap, conflict unless
/// both are `read`. Two registered handle arguments are skipped: `check_conflicts` reports them.
fn check_call_argument_accesses(
    body: &mir::MirBody,
    cx: &ty::TyCtx,
    modes: &HashMap<DefId, Vec<HirAccess>>,
    groups: &HandleGroups,
    defs: &DefTable,
    errors: &mut Vec<Diagnostic>,
) {
    let word = |m: HirAccess| match m {
        HirAccess::Write => "write",
        HirAccess::Move => "move",
        _ => "read",
    };
    let name = |place: &ArgPlace| {
        let mut out = match place.root {
            ArgRoot::Local(local) => body
                .locals
                .iter()
                .find(|l| l.id == local)
                .map(|l| l.name.as_ref().to_string())
                .unwrap_or_default(),
            ArgRoot::Global(def) => defs.get(def).name.to_string(),
            ArgRoot::Capture(index) => format!("capture[{index}]"),
        };
        for step in &place.steps {
            match step {
                PlaceStep::Field(f) => {
                    out.push('.');
                    out.push_str(defs.get(*f).name.as_ref());
                }
                PlaceStep::Tuple(i) => {
                    out.push('.');
                    out.push_str(&i.to_string());
                }
                PlaceStep::Index => out.push_str("[..]"),
            }
        }
        out
    };
    for block in body.blocks.iter() {
        diag::cancel::checkpoint();
        for stmt in block.stmts.iter() {
            diag::cancel::checkpoint();
            let Stmt::Assign(
                _,
                Rvalue::Call {
                    def, args, span, ..
                },
            ) = stmt
            else {
                continue;
            };
            let Some(params) = modes.get(def) else {
                continue;
            };
            let held: Vec<(usize, HirAccess, ArgPlace)> = args
                .iter()
                .enumerate()
                .filter_map(|(i, arg)| {
                    let mode = *params.get(i)?;
                    if mode == HirAccess::Owned {
                        return None;
                    }
                    let place = arg_place(body, cx, operand_local(arg)?, 0)?;
                    Some((i, mode, place))
                })
                .collect();
            for (k, (i, mi, a)) in held.iter().enumerate() {
                for (j, mj, b) in &held[k + 1..] {
                    if *mi == HirAccess::Read && *mj == HirAccess::Read {
                        continue;
                    }
                    if a.handle && b.handle {
                        continue;
                    }
                    let same_root = match (a.root, b.root) {
                        (ArgRoot::Local(a), ArgRoot::Local(b)) => groups.same(a, b),
                        _ => a.root == b.root,
                    };
                    if !same_root || !steps_overlap(&a.steps, &b.steps) {
                        continue;
                    }
                    let (code, message) = if *mi == HirAccess::Move || *mj == HirAccess::Move {
                        (
                            "E1103",
                            "cannot move a value while an access to it is active",
                        )
                    } else if *mi == HirAccess::Write && *mj == HirAccess::Write {
                        ("E1102", "conflicting `write` accesses")
                    } else {
                        ("E1101", "conflicting `read` and `write` accesses")
                    };
                    errors.push(
                        Diagnostic::error(code, message)
                            .with_primary(
                                *span,
                                format!(
                                    "argument {} `{}` ({}) and argument {} `{}` ({}) access the same place",
                                    i + 1,
                                    name(a),
                                    word(*mi),
                                    j + 1,
                                    name(b),
                                    word(*mj)
                                ),
                            )
                            .with_note(Diagnostic::note(
                                "copy one argument into a local before the call and pass the copy",
                            )),
                    );
                }
            }
        }
    }
}

fn span_of_access(accesses: &[Access], local: LocalId) -> span::Span {
    accesses
        .iter()
        .find(|a| a.local == local)
        .map(|a| a.span)
        .unwrap_or_else(dummy_span)
}

/// Pushes the sound upper-bound **receiver effect** of a dynamically
/// dispatched method call (Phase 23 rev 3).
///
/// The effect comes from the dispatch contract's declared receiver access: an
/// interface method's `recv_access` for `InterfaceCall`, or the resolved base
/// class method's `recv_access` for `VirtualCall`. **E2502** rejects any
/// implementer/override whose receiver access is stronger than that bound
/// (`access_rank(impl) <= access_rank(contract)`), so the contract is a sound
/// upper bound over *every* possible target: a `read` receiver cannot be
/// mutated by any implementation, while `write`/`move`/no-explicit-access is
/// conservatively read+modify of the whole receiver place.
///
/// Returns `false` when the receiver type, slot, or contract cannot be
/// resolved, so the caller keeps the conservative `Unknown` fallback.
fn push_dynamic_receiver_effect(
    recv: &Operand,
    slot: u32,
    interface: bool,
    body: &mir::MirBody,
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
    out: &mut Vec<CallerEffect>,
) -> bool {
    let Some(local) = operand_local(recv) else {
        return false;
    };
    let Some(decl) = body.locals.iter().find(|l| l.id == local) else {
        return false;
    };
    let Some(declared) =
        alias::dynamic_receiver_declared_access(cx, tables, decl.ty, slot, interface)
    else {
        return false;
    };
    let (read, modify) = match declared {
        Some(ast::Access::Read) => (true, false),
        // `Write`/`Move`/no explicit access: the method may mutate the receiver.
        _ => (true, true),
    };
    out.push(CallerEffect {
        local,
        path: Vec::new(),
        read,
        modify,
    });
    true
}

/// Explicit non-receiver arguments of a dynamically dispatched call carry no
/// declared access, so each is conservatively whole-value read+modify
/// (Phase 23 rev 3).
fn push_dynamic_arg_effects(args: &[Operand], out: &mut Vec<CallerEffect>) {
    for arg in args {
        if let Some(local) = operand_local(arg) {
            out.push(CallerEffect {
                local,
                path: Vec::new(),
                read: true,
                modify: true,
            });
        }
    }
}

fn dummy_span() -> span::Span {
    span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alias;

    #[test]
    fn capture_tags_preserve_sticky_broad_roots() {
        let mut roots = view_roots::Roots::owner(3, view_roots::Perm::Read);
        roots.broad.insert(3);
        let outer = outer_roots(roots);
        assert_eq!(outer.broad, BTreeSet::from([OUTER_OWNER + 3]));
        assert_eq!(outer.set, BTreeSet::from([(OUTER_OWNER + 3, vec![])]));
        assert_eq!(outer.perm, view_roots::Perm::Read);
        assert!(!outer.unknown);
    }

    fn check_text(text: &str) -> Vec<String> {
        let mut sm = span::SourceMap::new();
        let src = sm.add("t.tn", text);
        let parsed = parser::parse(&sm, src);
        assert!(parsed.errors.is_empty(), "parse: {:?}", parsed.errors);
        let resolved = resolve::resolve(&parsed.ast, src);
        assert!(resolved.errors.is_empty(), "resolve: {:?}", resolved.errors);
        check_ast(parsed.ast, resolved, false)
    }

    fn check_async_text(text: &str) -> Vec<String> {
        let mut sm = span::SourceMap::new();
        let src = sm.add("async_loan.tn", text);
        let mut loader = resolve::loader::FsModuleLoader::new(".");
        let mut discovered = resolve::loader::discover_with(
            &mut loader,
            &mut sm,
            src,
            parser::ParseFeatures {
                partial_moves: true,
            },
        );
        assert!(
            discovered
                .diagnostics
                .iter()
                .all(|d| d.level != diag::Level::Error),
            "{:?}",
            discovered.diagnostics
        );
        let resolved = resolve::resolve_modules(&discovered.graph, &mut discovered.asts);
        assert!(resolved.errors.is_empty(), "{:?}", resolved.errors);
        let mut ast = discovered.asts.remove(0);
        for module in discovered.asts {
            ast.items.extend(module.items);
        }
        ast.items = ast
            .items
            .into_iter()
            .map(|item| item.unexport().clone())
            .collect();
        check_ast(ast, resolved, true)
    }

    fn check_ast(
        ast: ast::Crate,
        resolved: resolve::ResolveResult,
        partial_moves: bool,
    ) -> Vec<String> {
        let mut checked = ty::check(&ast, &resolved.defs, &resolved.res);
        let errors: Vec<_> = checked
            .errors
            .iter()
            .filter(|d| d.level == diag::Level::Error)
            .map(|d| d.code.clone())
            .collect();
        if !errors.is_empty() {
            return errors;
        }
        let lowered = hir::lower(&ast, &checked, &resolved.defs, &resolved.res);
        if !lowered.errors.is_empty() {
            return lowered.errors.iter().map(|d| d.code.clone()).collect();
        }
        let hir = lowered.hir;
        let instances = checked
            .instances
            .iter()
            .map(|(def, args)| (*def, args.clone()))
            .collect::<Vec<_>>();
        let methods = checked.tables.methods.clone();
        let mir = mir::lower(
            &hir,
            &mut checked.cx,
            &instances,
            &methods,
            &mut checked.tables,
            &mut checked.struct_instances,
            &resolved.defs,
            partial_moves,
        );
        assert!(mir.errors.is_empty(), "mir: {:?}", mir.errors);
        let liveness = crate::mir_liveness::analyze(&mir.mir);
        let escape = crate::mir_escape::analyze(&mir.mir);
        let extern_globals: std::collections::BTreeSet<resolve::DefId> =
            checked.tables.extern_globals.keys().copied().collect();
        let effects = alias::compute_effect_map(
            &mir.mir,
            &escape,
            &extern_globals,
            &checked.cx,
            &checked.tables,
        );
        check_access(
            &mir.mir,
            &liveness,
            &effects,
            &checked.cx,
            &checked.tables.class_base,
            &checked.tables,
            &checked.struct_instances,
            &resolved.defs,
        )
        .into_iter()
        .map(|d| d.code.clone())
        .collect()
    }

    const PRELUDE: &str = "struct P { v: i32, w: i32, }\n";

    #[test]
    fn async_spawn_storage_conflict_survives_cold_construction() {
        let codes = check_async_text("import core.task; let counter: i32 = 0; function main(): void { let read h = counter; concurrent { spawn { counter = 7; }; await task.yield_now(); println(h); } }");
        assert!(codes.iter().any(|c| c == "E4506"), "{codes:?}");
    }

    #[test]
    fn async_spawn_storage_access_started_after_spawn_conflicts_until_join() {
        for middle in ["", "concurrent { spawn { }; }"] {
            let codes = check_async_text(&format!("import core.task; let counter: i32 = 0; function main(): void {{ concurrent {{ spawn {{ counter = 7; }}; {middle} let read h = counter; await task.yield_now(); println(h); }} }}"));
            assert!(codes.iter().any(|c| c == "E4506"), "{middle}: {codes:?}");
        }
    }

    #[test]
    fn async_spawn_storage_allows_post_join_and_disjoint_globals() {
        for source in [
            "import core.task; let counter: i32 = 0; function main(): void { concurrent { spawn { counter = 7; }; } let read h = counter; println(h); }",
            "import core.task; let counter: i32 = 0; let other: i32 = 0; function main(): void { let read h = counter; concurrent { spawn { other = 7; }; await task.yield_now(); println(h); } }",
            "import core.task; let counter: i32 = 0; function main(): void { let read h = counter; concurrent { spawn { println(counter); }; println(h); } }",
        ] {
            let codes = check_async_text(source);
            assert!(codes.is_empty(), "{codes:?}");
        }
    }

    #[test]
    fn async_task_storage_effects_apply_when_driven_not_constructed() {
        let prefix = "import core.task; let counter: i32 = 0; async function change(): void { counter = 7; }";
        let codes = check_async_text(&format!("{prefix} function main(): void {{ let t = change(); let read h = counter; await t; println(h); }}"));
        assert!(codes.iter().any(|c| c == "E4506"), "{codes:?}");
        let codes = check_async_text(&format!("{prefix} function main(): void {{ let read h = counter; let t = change(); println(h); }}"));
        assert!(codes.is_empty(), "{codes:?}");
    }

    #[test]
    fn async_task_storage_survives_factory_forwarding_and_nested_spawn() {
        for source in [
            "import core.task; let counter: i32 = 0; async function change(): void { counter = 7; } function id<T>(move t: T): T { return move t; } function main(): void { let t = id(change()); let read h = counter; await t; println(h); }",
            "import core.task; let counter: i32 = 0; struct Wrapped { task: task.Task<void> } async function noop(): void {} async function change(): void { counter = 7; } function main(): void { let t = Wrapped(noop()); t.task = change(); let read h = counter; await t.task; println(h); }",
            "import core.task; let counter: i32 = 0; function main(): void { let x = 0; let read h = counter; concurrent { spawn { println(x); concurrent { spawn { x += 1; counter = 7; }; } }; await task.yield_now(); println(h); } }",
        ] {
            let codes = check_async_text(source);
            assert!(codes.iter().any(|c| c == "E4506"), "{codes:?}");
        }
    }

    #[test]
    fn async_storage_identity_closure_keeps_returned_task_effects() {
        let codes = check_async_text("import core.task; let counter: i32 = 0; async function change(): void { counter = 7; } function main(): void { let id = (move t: task.Task<void>) => { return move t; }; let t = id(change()); let read h = counter; await t; println(h); }");
        assert!(codes.iter().any(|c| c == "E4506"), "{codes:?}");
    }

    #[test]
    fn async_storage_factory_separates_call_return_and_drive() {
        let prefix = "import core.task; let counter: i32 = 0; async function change(): void { counter = 7; }";
        for (factory, drive, rejects) in [
            ("return change();", "", false),
            ("return change();", "await t;", true),
            ("counter = 9; return change();", "", true),
        ] {
            let codes = check_async_text(&format!("{prefix} function make(): task.Task<void> {{ {factory} }} function main(): void {{ let read h = counter; let t = make(); {drive} println(h); }}"));
            if rejects {
                assert!(
                    codes.iter().any(|c| c == "E4506"),
                    "{factory}, {drive}: {codes:?}"
                );
            } else {
                assert!(codes.is_empty(), "{codes:?}");
            }
        }
        let codes = check_async_text("import core.task; let counter: i32 = 0; async function noop(): void {} function make(): task.Task<void> { counter = 9; return noop(); } function main(): void { let t = make(); let read h = counter; await t; println(h); }");
        assert!(
            codes.is_empty(),
            "immediate writes must not be recharged at drive: {codes:?}"
        );
    }

    #[test]
    fn async_captured_spawn_can_await_borrowing_call() {
        let codes = check_async_text("import core.task.yield_now; struct Value { n: i32 } async function work(write a: Value, write b: Slice<i32>): i32 { await yield_now(); b[0] = a.n; return b[0]; } function main(): void { let a = Value(7); let b: [i32] = [0]; concurrent { spawn { println(await work(write a, write b)); }; } println(b[0]); }");
        assert!(codes.is_empty(), "{codes:?}");
    }

    #[test]
    fn async_captured_spawn_siblings_have_separate_loans() {
        let codes = check_async_text("import core.task.yield_now; struct Value { n: i32 } async function work(write a: Value): i32 { await yield_now(); return a.n; } function main(): void { let a = Value(7); let b = Value(8); concurrent { spawn { println(await work(write a)); }; spawn { println(await work(write b)); }; } }");
        assert!(codes.is_empty(), "{codes:?}");
    }

    #[test]
    fn async_captured_spawn_keeps_exclusive_loans_until_join() {
        for during in ["println(a.n);", "spawn { println(await work(write a)); };"] {
            let source = format!("import core.task.yield_now; struct Value {{ n: i32 }} async function work(write a: Value): i32 {{ await yield_now(); return a.n; }} function main(): void {{ let a = Value(7); concurrent {{ spawn {{ println(await work(write a)); }}; {during} }} }}");
            let codes = check_async_text(&source);
            assert!(
                codes.iter().any(|c| c == "E1101" || c == "E1102"),
                "{during}: {codes:?}"
            );
        }
    }

    #[test]
    fn async_captured_spawn_preserves_mixed_capture_permissions() {
        let source = "import core.task.yield_now; struct Value { n: i32 } async function work(read a: Value, write b: Value): i32 { await yield_now(); b.n = a.n; return b.n; } function main(): void { let a = Value(7); let b = Value(8); concurrent { spawn { println(await work(a, write b)); }; println(a.n); } println(b.n); }";
        assert!(check_async_text(source).is_empty());
        let codes = check_async_text(&source.replace("println(a.n);", "println(b.n);"));
        assert!(
            codes.iter().any(|c| c == "E1101" || c == "E1102"),
            "{codes:?}"
        );
    }

    #[test]
    fn async_captured_spawn_still_checks_body_alias_conflicts() {
        let codes = check_async_text("import core.task.yield_now; struct Value { n: i32 } async function work(write a: Value): i32 { await yield_now(); return a.n; } function main(): void { let a = Value(7); concurrent { spawn { let v = Value(a.n); let t = work(write v); println(v.n); println(await t); }; } }");
        assert!(
            codes.iter().any(|c| c == "E1101" || c == "E1102"),
            "{codes:?}"
        );
    }

    #[test]
    fn async_captured_spawn_scalar_write_stays_exclusive() {
        let codes = check_async_text(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/parallel/async_spawn_write_loan_conflict.tn"
        )));
        assert!(codes.iter().any(|c| c == "E1102"), "{codes:?}");
    }

    #[test]
    fn async_loan_write_capture_blocks_owner_read() {
        let codes = check_async_text("import core.task.yield_now; struct Value { n: i32 } async function work(write v: Value): i32 { await yield_now(); return v.n; } function main(): void { let v = Value { n: 1 }; let t = work(write v); println(v.n); println(await t); }");
        assert!(
            codes.iter().any(|code| code == "E1101" || code == "E1102"),
            "{codes:?}"
        );
    }

    #[test]
    fn async_loan_generic_factory_preserves_borrowed_read_slice() {
        let codes = check_async_text("import core.task; async function work<T>(read xs: Slice<T>): i32 { return 1; } function factory<T>(read xs: Slice<T>): task.Task<i32> { return work(xs); } function main(): void { let xs: [i32] = [1, 2]; let t = factory(xs); xs[0] = 3; println(await t); }");
        assert!(
            codes.iter().any(|code| code == "E1101" || code == "E1102"),
            "{codes:?}"
        );
    }

    #[test]
    fn async_loan_mixed_permissions_allow_read_owner_and_scalar_copies() {
        let codes = check_async_text("import core.task; struct Value { n: i32 } async function work(read a: Value, write b: Value, read n: i32): i32 { return a.n + b.n + n; } function main(): void { let a = Value { n: 1 }; let b = Value { n: 2 }; let n = 3; let t = work(a, write b, n); println(a.n); n = 4; println(await t); b.n = 5; println(b.n); }");
        assert!(codes.is_empty(), "{codes:?}");
    }

    #[test]
    fn async_loan_known_empty_factory_does_not_conflict_with_live_write() {
        let codes = check_async_text("import core.task.yield_now; function main(): void { let xs: [i32] = [1, 2]; let write view = xs; await yield_now(); view[0] = 3; println(view[0]); }");
        assert!(codes.is_empty(), "{codes:?}");
    }

    #[test]
    fn async_loan_wrappers_preserve_exclusive_root_paths() {
        for (binding, finish) in [
            ("let box = Box(work(write v));", "println(await box.task);"),
            (
                "let box: [task.Task<i32>; 1] = [work(write v)];",
                "println(await box[0]);",
            ),
            (
                "let box: task.Task<i32>? = work(write v);",
                "if (let move t = box) { println(await t); }",
            ),
        ] {
            let source = format!("import core.task; struct Value {{ n: i32 }} struct Box {{ task: task.Task<i32> }} async function work(write v: Value): i32 {{ return v.n; }} function main(): void {{ let v = Value {{ n: 1 }}; {binding} println(v.n); {finish} }}");
            let codes = check_async_text(&source);
            assert!(
                codes.iter().any(|code| code == "E1101" || code == "E1102"),
                "{binding}: {codes:?}"
            );
        }
    }

    #[test]
    fn async_loan_factory_preserves_per_root_read_permissions() {
        let codes = check_async_text("import core.task; async function work(read xs: Slice<i32>): i32 { return xs[0]; } function factory(write xs: Slice<i32>): task.Task<i32> { return work(xs); } function main(): void { let xs: [i32] = [1, 2]; let t = factory(write xs); println(xs[0]); println(await t); xs[0] = 3; }");
        assert!(codes.is_empty(), "{codes:?}");
    }

    #[test]
    fn async_loan_returned_external_slice_is_read_and_keeps_owner() {
        let source = "import core.task; async function work(write xs: Slice<i32>): read Slice<i32> { return xs; } function main(): void { let xs: [i32] = [1, 2]; let t = work(write xs); let s = await t; println(xs[0]); xs[0] = 3; println(s[0]); }";
        let codes = check_async_text(source);
        assert!(codes.iter().any(|code| code == "E1101"), "{codes:?}");
        let codes = check_async_text("import core.task; async function work(write xs: Slice<i32>): read Slice<i32> { return xs; } function main(): void { let xs: [i32] = [1, 2]; let t = work(write xs); let s = await t; println(xs[0]); println(s[0]); }");
        assert!(codes.is_empty(), "{codes:?}");
    }

    #[test]
    fn async_loan_read_result_cannot_be_promoted_by_write_parameter() {
        let codes = check_async_text("import core.task; async function work(write xs: Slice<i32>): read Slice<i32> { return xs; } function main(): void { let xs: [i32] = [1, 2]; let t = work(write xs); let s = await t; s[0] = 3; println(s[0]); }");
        assert!(
            codes.iter().any(|code| code == "E1100" || code == "E1001"),
            "{codes:?}"
        );
    }

    #[test]
    fn async_loan_task_cannot_escape_its_local_borrow_owner() {
        let codes = check_async_text("import core.task; struct Value { n: i32 } async function work(write v: Value): i32 { return v.n; } function bad(): task.Task<i32> { let v = Value { n: 1 }; return work(write v); } function main(): void { println(await bad()); }");
        assert!(codes.iter().any(|code| code == "E5410"), "{codes:?}");
    }

    #[test]
    fn async_loan_owned_task_capture_keeps_pending_root_until_child_join() {
        let codes = check_async_text("import core.task.yield_now; struct Value { n: i32 } async function work(write v: Value): i32 { await yield_now(); return v.n; } function main(): void { let v = Value { n: 1 }; let t = work(write v); concurrent { spawn { println(await t); }; println(v.n); } }");
        assert!(
            codes.iter().any(|code| code == "E1101" || code == "E1102"),
            "{codes:?}"
        );
    }

    #[test]
    fn async_loan_read_task_parameter_keeps_handle_as_well_as_payload_owner() {
        let codes = check_async_text("import core.task; struct Value { n: i32 } async function work(write v: Value): i32 { return v.n; } async function inspect(read t: task.Task<i32>): i32 { return 1; } function main(): void { let v = Value { n: 1 }; let t = work(write v); let u = inspect(t); println(await t); println(await u); }");
        assert!(
            codes
                .iter()
                .any(|code| code == "E1101" || code == "E1102" || code == "E1103"),
            "{codes:?}"
        );
    }

    #[test]
    fn async_loan_preserves_original_codec_access_guards() {
        for source in [
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../tests/layers/alloc_encoding_utf8.tn"
            )),
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../tests/layers/encoding_erased_adapter.tn"
            )),
        ] {
            let codes = check_async_text(source);
            assert!(codes.is_empty(), "{codes:?}");
        }
    }

    #[test]
    fn async_loan_owned_generic_identity_forwards_pending_and_completed_roots() {
        let codes = check_async_text("import core.task; struct Value { n: i32 } function id<T>(move x: T): T { return move x; } async function work(write v: Value): i32 { return v.n; } function main(): void { let v = Value { n: 1 }; let t = id(work(write v)); println(v.n); println(await t); }");
        assert!(
            codes.iter().any(|code| code == "E1101" || code == "E1102"),
            "{codes:?}"
        );
        let codes = check_async_text("import core.task; function id<T>(move x: T): T { return move x; } async function work(read xs: Slice<i32>): Slice<i32> { return xs; } function main(): void { let xs: [i32] = [1, 2]; let t = id(work(xs)); let s = await t; xs[0] = 3; println(s[0]); }");
        assert!(codes.iter().any(|code| code == "E1101"), "{codes:?}");
    }

    #[test]
    fn async_loan_generic_extract_keeps_concrete_write_output() {
        let source = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/parallel/async_generic_extract_place.tn"
        ));
        let codes = check_async_text(source);
        assert!(codes.is_empty(), "{codes:?}");
    }

    #[test]
    fn async_loan_generic_extract_keeps_concrete_read_output() {
        let source = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/parallel/async_generic_extract_read.tn"
        ));
        let codes = check_async_text(source);
        assert!(codes.is_empty(), "{codes:?}");
    }

    #[test]
    fn async_loan_generic_extract_read_result_keeps_external_owner() {
        let codes = check_async_text("import core.task; import core.ops; struct Value { n: i32 } Value implements ops.Drop { trusted function drop(read self): void {} } async function borrow(read v: Value): read Value { return v; } function extract<T>(move t: task.Task<T>): T { return await t; } function main(): void { let v = Value(1); let read r = extract(borrow(v)); v.n = 2; println(r.n); }");
        assert!(codes.iter().any(|code| code == "E1101"), "{codes:?}");
    }

    #[test]
    fn async_loan_generic_extract_write_result_keeps_exclusive_owner() {
        let codes = check_async_text("import core.task; struct Value { n: i32 } trusted async function borrow(write v: Value): write Value { return place(Ptr<Value>.from_address(address_of(v))); } function extract<T>(move t: task.Task<T>): T { return await t; } trusted function main(): void { let v = Value(1); let write r = extract(borrow(write v)); println(v.n); r.n = 2; }");
        assert!(
            codes.iter().any(|code| code == "E1101" || code == "E1102"),
            "{codes:?}"
        );
    }

    #[test]
    fn async_loan_generic_extract_read_narrows_write_without_promoting_result() {
        let source = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/parallel/async_generic_extract_narrow_read.tn"
        ));
        assert!(check_async_text(source).is_empty());
        let codes = check_async_text("import core.task; struct Value { n: i32 } trusted async function borrow(write v: Value): write Value { return place(Ptr<Value>.from_address(address_of(v))); } function extract<T>(move t: task.Task<T>): read T { return await t; } trusted function main(): void { let v = Value(1); let read r = extract(borrow(write v)); println(v.n); v.n = 2; println(r.n); }");
        assert!(codes.iter().any(|code| code == "E1101"), "{codes:?}");
        let codes = check_async_text("import core.task; struct Value { n: i32 } trusted async function borrow(write v: Value): write Value { return place(Ptr<Value>.from_address(address_of(v))); } function extract<T>(move t: task.Task<T>): read T { return await t; } trusted function main(): void { let v = Value(1); let read r = extract(borrow(write v)); println(v.n); println(r.n); }");
        assert!(codes.is_empty(), "{codes:?}");
    }

    #[test]
    fn async_loan_borrowed_task_handle_is_not_its_awaited_output() {
        let codes = check_async_text("import core.task; async function work(): i32 { return 1; } function alias<T>(read t: task.Task<T>): read task.Task<T> { return t; } function use<T>(read t: task.Task<T>): void {} function main(): void { let t = work(); let read r = alias(t); println(await t); use(r); }");
        assert!(
            codes.iter().any(|code| code == "E1101" || code == "E1103"),
            "{codes:?}"
        );
    }

    #[test]
    fn call_modifying_live_write_access_conflicts() {
        let codes = check_text(
            &(PRELUDE.to_string()
                + "function bump(p: P): void { p.v = 1; }\n\
                   function main(): void {\n\
                       let p = P(0, 0);\n\
                       let write x = p;\n\
                       bump(p);\n\
                       x.v = 2;\n\
                   }\n"),
        );
        assert!(
            codes.iter().any(|c| c == "E1102"),
            "expected E1102, got {codes:?}"
        );
    }

    #[test]
    fn call_modifying_live_read_access_conflicts() {
        let codes = check_text(
            &(PRELUDE.to_string()
                + "function bump(p: P): void { p.v = 1; }\n\
                   function main(): void {\n\
                       let p = P(0, 0);\n\
                       let read x = p;\n\
                       bump(p);\n\
                       print(x.v);\n\
                   }\n"),
        );
        assert!(
            codes.iter().any(|c| c == "E1101"),
            "expected E1101, got {codes:?}"
        );
    }

    #[test]
    fn call_disjoint_from_live_access_stays_clean() {
        // The call reads only field `w`; the live access covers field `v`.
        // No E1101/E1102 may fire (a pre-existing E1103 on the by-value
        // argument is independent of call-effect checking).
        let codes = check_text(
            &(PRELUDE.to_string()
                + "function touch_w(p: P): void { print(p.w); }\n\
                   function main(): void {\n\
                       let p = P(0, 0);\n\
                       let write x = p.v;\n\
                       touch_w(p);\n\
                       print(x);\n\
                   }\n"),
        );
        assert!(
            !codes.iter().any(|c| c == "E1101" || c == "E1102"),
            "unexpected call-effect conflict, got {codes:?}"
        );
    }

    #[test]
    fn read_only_interface_dispatch_in_for_body_stays_clean() {
        // Phase 23 rev 3 / Phase 27 rev 5 (G08): a `read self` interface
        // method called directly inside `for...of` over the same collection is
        // read-only, so it does not conflict with the collection's live `read`
        // region. This previously reported E1101 under the blanket
        // unknown-effect fallback for dynamic calls.
        let codes = check_text(
            "interface Shape { function area(read self): i32; }\n\
             struct Rect { w: i32, }\n\
             Rect implements Shape {\n\
                 function area(read self): i32 { return self.w; }\n\
             }\n\
             function main(): void {\n\
                 let shapes: [Shape] = [Rect(1)];\n\
                 for s of shapes { print(s.area()); }\n\
             }\n",
        );
        assert!(codes.is_empty(), "unexpected diagnostics, got {codes:?}");
    }

    #[test]
    fn sequential_read_then_write_loops_stay_clean() {
        // Phase 13 rev 2 (G08): a completed default `for...of` read loop must
        // not conflict with a later `for write ... of` loop over the same
        // collection. The read region ends at loop exit. This previously
        // reported a spurious E1101 because the loop-carried read region ran to
        // the end of the function.
        let codes = check_text(
            &(PRELUDE.to_string()
                + "function f(users: [P]): void {\n\
                       for user of users { print(user.v); }\n\
                       for write w of users { w.v = 1; }\n\
                       print(users[0].v);\n\
                   }\n"),
        );
        assert!(
            !codes.iter().any(|c| c == "E1101" || c == "E1102"),
            "unexpected loop conflict, got {codes:?}"
        );
    }

    #[test]
    fn write_inside_read_loop_still_conflicts() {
        // Phase 13 rev 2 (G08): the loop-region precision fix must not suppress
        // a genuine in-loop conflict. A `for write` nested in a default
        // `for...of` over the same collection shares live blocks and reports
        // E1101.
        let codes = check_text(
            &(PRELUDE.to_string()
                + "function f(users: [P]): void {\n\
                       for user of users {\n\
                           for write w of users { w.v = 1; }\n\
                           print(user.v);\n\
                       }\n\
                   }\n"),
        );
        assert!(
            codes.iter().any(|c| c == "E1101"),
            "expected E1101, got {codes:?}"
        );
    }

    #[test]
    fn mutating_virtual_dispatch_conflicts_with_aliased_read() {
        // Phase 23 rev 3 (G08): a `write self` virtual method stays a conflict
        // with a live `read` access on an aliased handle. The static receiver
        // type is `Base` and `Sub` overrides `scale`, so the call is a
        // `VirtualCall` whose resolved receiver effect is read+modify.
        let codes = check_text(
            "class Base {\n\
                 n: i32,\n\
                 virtual function scale(write self): void { self.n = self.n + 1; }\n\
             }\n\
             class Sub extends Base {\n\
                 override function scale(write self): void { self.n = self.n + 2; }\n\
             }\n\
             function call_it(c: Base): void {\n\
                 let read b = c;\n\
                 c.scale();\n\
                 print(b.n);\n\
             }\n\
             function main(): void { call_it(Sub(1)); }\n",
        );
        assert!(
            codes.iter().any(|c| c == "E1101" || c == "E1102"),
            "expected a call-effect conflict, got {codes:?}"
        );
    }

    #[test]
    fn store_through_aliased_handle_conflicts() {
        // `b` borrows `c`: one alias group. Storing through `c` while the
        // `read` access on `b` is live mutates the same object (E1001).
        let codes = check_text(
            "class Counter { n: i32, }\n\
             function main(): void {\n\
                 let c = Counter(0);\n\
                 let read b = c;\n\
                 c.n = 1;\n\
                 print(b.n);\n\
             }\n",
        );
        assert!(
            codes.iter().any(|c| c == "E1001"),
            "expected E1001, got {codes:?}"
        );
    }

    #[test]
    fn store_through_independent_handle_stays_clean() {
        // Two constructions never share a group: no conflict of any kind.
        let codes = check_text(
            "class Counter { n: i32, }\n\
             function main(): void {\n\
                 let c1 = Counter(0);\n\
                 let c2 = Counter(0);\n\
                 let read x = c1.n;\n\
                 c2.n = 1;\n\
                 print(x);\n\
             }\n",
        );
        assert!(codes.is_empty(), "unexpected diagnostics, got {codes:?}");
    }

    // -- Phase 23 closure-target union + call-return alias (G08/G04) --

    #[test]
    fn closure_call_disjoint_fields_stay_clean() {
        // The closure provably modifies only `t.w`; the live `write` access
        // covers `p.v`. Previously E1102 under the blanket `Unknown`
        // fallback for `CallClosure`.
        let codes = check_text(
            &(PRELUDE.to_string()
                + "function main(): void {\n\
                       let p = P(0, 0);\n\
                       let write a = p.v;\n\
                       let bump_w = (write t: P) => { t.w = 1; };\n\
                       bump_w(write p);\n\
                       print(a);\n\
                   }\n"),
        );
        assert!(
            !codes.iter().any(|c| c == "E1101" || c == "E1102"),
            "unexpected call-effect conflict, got {codes:?}"
        );
    }

    #[test]
    fn closure_call_same_field_conflicts() {
        // Same shape, but the closure touches the live field: still E1102.
        let codes = check_text(
            &(PRELUDE.to_string()
                + "function main(): void {\n\
                       let p = P(0, 0);\n\
                       let write a = p.v;\n\
                       let bump_v = (write t: P) => { t.v = 1; };\n\
                       bump_v(write p);\n\
                       print(a);\n\
                   }\n"),
        );
        assert!(
            codes.iter().any(|c| c == "E1102"),
            "expected E1102, got {codes:?}"
        );
    }

    #[test]
    fn closure_call_readonly_disjoint_stays_clean() {
        // A read-only closure against a live `read` access is read/read on
        // the same field: compatible, no conflict.
        let codes = check_text(
            &(PRELUDE.to_string()
                + "function main(): void {\n\
                       let p = P(0, 0);\n\
                       let read a = p.v;\n\
                       let show_v = (t: P) => { print(t.v); };\n\
                       show_v(p);\n\
                       print(a);\n\
                   }\n"),
        );
        assert!(
            !codes
                .iter()
                .any(|c| c == "E1101" || c == "E1102" || c == "E1103"),
            "unexpected diagnostics, got {codes:?}"
        );
    }

    #[test]
    fn closure_call_through_param_stays_unknown() {
        // The closure arrives as a parameter: no static target set, so the
        // `Unknown` fallback still conflicts with the live access.
        let codes = check_text(
            &(PRELUDE.to_string()
                + "function apply(f: function(write P) -> void, write p: P): void {\n\
                       f(write p);\n\
                   }\n\
                   function main(): void {\n\
                       let p = P(0, 0);\n\
                       let write a = p.v;\n\
                       apply((write t: P) => { t.w = 1; }, write p);\n\
                       print(a);\n\
                   }\n"),
        );
        assert!(
            codes.iter().any(|c| c == "E1102"),
            "expected E1102, got {codes:?}"
        );
    }

    #[test]
    fn closure_call_by_ref_capture_stays_unknown() {
        // The target mutates a by-reference capture (caller memory through
        // the environment), so the union bails out and the live `read`
        // access still conflicts.
        let codes = check_text(
            "function main(): void {\n\
                 let count = 0;\n\
                 let read r = count;\n\
                 let inc = () => { count += 1; };\n\
                 inc();\n\
                 print(r);\n\
             }\n",
        );
        assert!(
            codes.iter().any(|c| c == "E1101"),
            "expected E1101, got {codes:?}"
        );
    }

    #[test]
    fn call_return_alias_links_only_flowing_arguments() {
        // `first` returns only `a`: the result shares a group with `c1` but
        // not `c2`, so storing through it while reading `c2` stays clean.
        // The coarse rule linked every argument (false E1001, plus E1103s on
        // the result move through the merged group).
        let codes = check_text(
            "class Counter { n: i32, }\n\
             function first(read a: Counter, read b: Counter): Counter { return a; }\n\
             function main(): void {\n\
                 let c1 = Counter(0);\n\
                 let c2 = Counter(0);\n\
                 let read x = c2.n;\n\
                 let d = first(c1, c2);\n\
                 d.n = 1;\n\
                 print(x);\n\
                 print(d.n);\n\
             }\n",
        );
        assert!(codes.is_empty(), "unexpected diagnostics, got {codes:?}");
    }

    #[test]
    fn call_return_alias_keeps_true_conflicts() {
        // `ident` really does return its argument: storing through the
        // result while the source is read stays E1001.
        let codes = check_text(
            "class Counter { n: i32, }\n\
             function ident(c: Counter): Counter { return c; }\n\
             function main(): void {\n\
                 let c = Counter(0);\n\
                 let read b = c;\n\
                 let d = ident(c);\n\
                 d.n = 1;\n\
                 print(b.n);\n\
             }\n",
        );
        assert!(
            codes.iter().any(|c| c == "E1001"),
            "expected E1001, got {codes:?}"
        );
    }

    // -- program-storage access/effect conflicts (Phase 45 inc. 10, E4506) --

    /// Phase 12 §8 "dynamic index conservatism" (CR-analyses-15): a dynamic
    /// index carries no static projection in the access path, so `xs[i]` is
    /// conservatively overlapping any live region over `xs` and the write is the
    /// same read/write conflict as a static element store.
    #[test]
    fn dynamic_index_write_conflicts_with_a_live_read_region() {
        let codes = check_text(
            "function f(write xs: [i32], i: i64): void {\n\
                 let read r = xs;\n\
                 xs[i] = 1;\n\
                 print(r[0]);\n\
             }\n\
             function main(): void { let write a: [i32] = [1, 2]; f(write a, 0); }",
        );
        assert!(
            codes.iter().any(|code| code == "E1101"),
            "a dynamic element store must conflict with a live read region: {codes:?}"
        );
    }

    #[test]
    fn write_to_storage_in_read_region_reports_e4506() {
        let codes = check_text(
            "let counter: i32 = 0;\n\
             function main(): void {\n\
                 let read h = counter;\n\
                 counter = 1;\n\
                 print(h);\n\
             }\n",
        );
        assert_eq!(codes, ["E4506"], "{codes:?}");
    }

    #[test]
    fn read_of_storage_in_write_region_reports_e4506() {
        // The binding's own defining load precedes the region, so only the
        // later read conflicts.
        let codes = check_text(
            "let counter: i32 = 0;\n\
             function main(): void {\n\
                 let write h = counter;\n\
                 print(counter);\n\
                 print(h);\n\
             }\n",
        );
        assert_eq!(codes, ["E4506"], "{codes:?}");
    }

    #[test]
    fn move_of_storage_during_region_reports_e4506() {
        let codes = check_text(
            "let registry: i32 = 7;\n\
             function main(): void {\n\
                 let read h = registry;\n\
                 let taken: i32 = move registry;\n\
                 print(h);\n\
                 print(taken);\n\
             }\n",
        );
        assert_eq!(codes, ["E4506"], "{codes:?}");
    }

    #[test]
    fn callee_write_conflicts_with_caller_storage_region() {
        // The callee's summary derives `Write(StorageId)` from its body
        // (frozen decision 7); the caller's live `read` region conflicts
        // at the call — the design §18 `increment` example.
        let codes = check_text(
            "let counter: i32 = 0;\n\
             function bump(): void { counter += 1; }\n\
             function main(): void {\n\
                 let read h = counter;\n\
                 bump();\n\
                 print(h);\n\
             }\n",
        );
        assert_eq!(codes, ["E4506"], "{codes:?}");
    }

    #[test]
    fn field_write_in_write_region_reports_e4506_once() {
        // Phase 45 rev 14: `g.field = v` lowers as read-modify-write — one
        // load plus one store for a single source statement — so the active
        // region sees ONE offending operation and E4506 reports exactly
        // once (it previously reported twice, once per effect mode).
        let codes = check_text(
            "struct P { v: i32, w: i32, }\n\
             let g = P(0, 0);\n\
             function main(): void {\n\
                 let write h = g;\n\
                 g.v = 1;\n\
                 print(h.v);\n\
             }\n",
        );
        assert_eq!(codes, ["E4506"], "{codes:?}");
    }

    #[test]
    fn distinct_conflicting_statements_report_once_each() {
        // Phase 45 rev 14: distinct statements are distinct offending
        // operations — two conflicting stores in one region still report
        // twice (the old mode-keyed dedup collapsed them into one).
        let codes = check_text(
            "let counter: i32 = 0;\n\
             function main(): void {\n\
                 let write h = counter;\n\
                 counter = 1;\n\
                 counter = 2;\n\
                 print(h);\n\
             }\n",
        );
        assert_eq!(codes, ["E4506", "E4506"], "{codes:?}");
    }

    #[test]
    fn read_read_storage_regions_are_compatible() {
        let codes = check_text(
            "let counter: i32 = 0;\n\
             function main(): void {\n\
                 let read a = counter;\n\
                 let read b = counter;\n\
                 print(a);\n\
                 print(b);\n\
             }\n",
        );
        assert!(codes.is_empty(), "unexpected diagnostics, got {codes:?}");
    }

    #[test]
    fn storage_write_after_the_regions_end_is_clean() {
        // Non-overlapping regions never conflict (phase-12 §5.2): the
        // write follows both handles' last use, and the later call's
        // `Write(StorageId)` summary overlaps nothing.
        let codes = check_text(
            "let counter: i32 = 0;\n\
             function bump(): void { counter += 1; }\n\
             function main(): void {\n\
                 let read h = counter;\n\
                 print(h);\n\
                 counter = 5;\n\
                 bump();\n\
                 print(counter);\n\
             }\n",
        );
        assert!(codes.is_empty(), "unexpected diagnostics, got {codes:?}");
    }

    #[test]
    fn storage_conflicts_do_not_change_local_matrix_codes() {
        // Local `read`/`write` conflicts keep their E11xx codes; program
        // storage adds its own row instead of renumbering the matrix.
        let codes = check_text(
            &(PRELUDE.to_string()
                + "function bump(p: P): void { p.v = 1; }\n\
                   function main(): void {\n\
                       let p = P(0, 0);\n\
                       let write x = p;\n\
                       bump(p);\n\
                       x.v = 2;\n\
                   }\n"),
        );
        assert!(
            codes.iter().any(|c| c == "E1102"),
            "expected E1102, got {codes:?}"
        );
        assert!(
            !codes.iter().any(|c| c == "E4506"),
            "no storage row should fire, got {codes:?}"
        );
    }

    #[test]
    fn deep_record_still_carries_a_borrowed_slice() {
        let mut source = String::from("struct Layer0 { data: Slice<u8> }\n");
        let mut value = "Layer0(view)".to_owned();
        for i in 1..=12 {
            source.push_str(&format!("struct Layer{i} {{ child: Layer{} }}\n", i - 1));
            value = format!("Layer{i}({value})");
        }
        source.push_str(&format!(
            "function bad(): Layer12 {{
                let owner: [u8] = [1, 2];
                let read view: Slice<u8> = owner;
                return {value};
            }}
            function main(): void {{}}"
        ));
        let codes = check_text(&source);
        assert!(codes.iter().any(|c| c == "E5410"), "{codes:?}");
    }

    #[test]
    fn a_copy_of_an_owned_view_is_a_move() {
        // Phase 54 rev 17 (54-B1): the view is move-only in this slice, so a bare
        // `let c = buffer` moves it and the later write is a use-after-move
        // (E0801). The `Copyable` view model (E1102 via a derived copy) is
        // G12-G14.
        let codes = check_text(
            "function main(): void {\n\
                 let owner: [u8] = [1, 2];\n\
                 let write buffer: Slice<u8> = owner;\n\
                 let c = buffer;\n\
                 buffer[0] = 1;\n\
                 print(c[0]);\n\
             }\n",
        );
        assert!(
            codes.iter().any(|c| c == "E0801" || c == "E1101"),
            "expected the moved view to be rejected, got {codes:?}"
        );
    }

    #[test]
    fn read_copies_of_an_owned_view_are_clean() {
        // The legitimate side of condition 3: read copies coexist; an owned copy that
        // is only read is not a write access either, so no conflict may fire.
        let codes = check_text(
            "function main(): void {\n\
                 let src_owner: [u8] = [1, 2]; let read src: Slice<u8> = src_owner;\n\
                 let read a = src;\n\
                 let read b = src;\n\
                 let owned_owner: [u8] = [3, 4]; let owned: Slice<u8> = owned_owner;\n\
                 let read copy = owned;\n\
                 print(a[0] + a[1]);\n\
                 print(owned[0] + copy[1]);\n\
             }\n",
        );
        assert!(codes.is_empty(), "unexpected diagnostics, got {codes:?}");
    }
    #[test]
    fn task_output_summaries_preserve_disjoint_accessor_paths_and_scalar_copies() {
        for source in [
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../tests/layers/place_two_fields_disjoint.tn"
            )),
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../tests/layers/query_two_columns.tn"
            )),
        ] {
            let codes = check_async_text(source);
            assert!(codes.is_empty(), "{codes:?}");
        }
    }
    #[test]
    fn recursive_json_owns_its_input_copy() {
        let codes = check_async_text("import std.json; import alloc.array; import core.result; function parse_local(): Result<json.JsonValue,json.JsonError> { let b=array.Array<u8>.new(); b.push(49); return json.parse_bytes(b); } function main():void { let result=parse_local(); }");
        assert!(codes.is_empty(), "{codes:?}");
    }

    #[test]
    fn array_element_loans() {
        let bad = include_str!("../../../docs/ledger/probes/A41-15.tn");
        let valid = bad.replace("let b=a; println(b[0]);", "");
        let codes = check_async_text(&valid);
        assert!(codes.is_empty(), "{codes:?}");
        let codes = check_async_text(bad);
        assert!(
            codes.iter().any(|c| c == "E1103" || c == "E1101"),
            "{codes:?}"
        );
        let codes = check_async_text(
            &valid
                .replace("read a: [i64]", "")
                .replace("let v=array", "let a:[i64]=[7]; let v=array")
                .replace("pack(a)", "pack()"),
        );
        assert!(codes.iter().any(|c| c == "E5410"), "{codes:?}");
        let after = valid.replace(
            "println(s[0]); }",
            "println(s[0]); } let b=a; println(b[0]);",
        );
        let codes = check_async_text(&after);
        assert!(codes.is_empty(), "{codes:?}");
    }

    #[test]
    fn task_output_proofs_preserve_valid_library_pointer_view_results() {
        let codes = check_async_text("import alloc.array; function main():void { let owner:[u8]=[42]; let vectors=array.Array<Slice<u8>>.new(); vectors.push(owner[..]); if(let s=vectors.get(0)) { println(s[0]); } }");
        assert!(codes.is_empty(), "{codes:?}");
    }
}

#[cfg(test)]
#[test]
fn phase_delta_distinguishes_rewrites_and_rejects_other_mutations() {
    let mut raw = mir::test_support::sample_body();
    raw.blocks[0].stmts = vec![Stmt::Nop, Stmt::ScopeEnd(0)];
    let unchanged = PhaseDelta::between(&raw, &raw).unwrap();
    assert!(unchanged.locals.is_empty() && unchanged.blocks.is_empty());
    let mut phase = raw.clone();
    phase.blocks[0].stmts.insert(1, Stmt::Nop);
    let inserted = PhaseDelta::between(&raw, &phase).unwrap();
    assert_eq!(inserted.blocks[0].inserted.len(), 1);
    assert!(inserted.matches(&raw, &phase));
    assert!(!unchanged.matches(&raw, &phase));
    phase.blocks[0].stmts.pop();
    let removed = PhaseDelta::between(&raw, &phase).unwrap();
    assert!(removed != inserted && removed != unchanged);
    assert!(removed.matches(&raw, &phase));
    assert!(!inserted.matches(&raw, &phase));
    phase.locals.push(raw.locals[0].clone());
    assert!(PhaseDelta::between(&raw, &phase).unwrap() != removed);
    phase.entry += 1;
    assert!(PhaseDelta::between(&raw, &phase).is_none());
}
