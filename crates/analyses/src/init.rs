//! Definite-initialization over MIR (Phase 45 increment 4, **E4505**) and the
//! shared dataflow engine of the `mir_init` family.
//!
//! A forward "definitely initialized" dataflow over each body: the state at a
//! control-flow join is the **intersection** of the incoming states, so an
//! `if` without `else` leaves the join maybe-uninitialized. Assignments,
//! program-storage stores, and `StorageLive`/`let` initializers add to the
//! set; an initializer or re-assignment of `undefined` removes it; parameters
//! count as initialized (their access is checked elsewhere). Loop backedges
//! participate in the same fixpoint, so a loop-carried assignment alone never
//! establishes initialization after the loop.
//!
//! This is a **new analysis** rather than an extension of `mir_liveness`:
//! liveness is a backward kill/gen analysis whose sets are orthogonal to
//! initialization, and definite initialization needs its own entry state
//! (params only) and intersection joins. It runs on MIR — the primary
//! analysis IR — before drop elaboration.
//!
//! Scope discipline: ordinary initialized locals are never reported —
//! participants are a `let`/`static let`/global with an `undefined` or
//! missing initializer (reported by `ty` through
//! [`ty::TypeTables::uninit_let_spans`] / folded `ConstVal::Undef`), one
//! re-assigned from `undefined`, or program storage that can be `Moved`
//! (all globals/statics participate in move-state; statically-live storage
//! starts `Live` at entry, so only a move or an `undefined` re-assignment
//! makes it unavailable). Outside the facts a declared contract carries,
//! tracking stays intraprocedural: cross-function setup/read/move
//! obligations belong to the resource-state contracts (E4507).
//!
//! The contract ([`crate::contracts`]) and lifecycle ([`crate::lifecycle`])
//! passes reuse the solver here ([`solve_body`]) and the per-statement
//! transfer ([`apply_stmt`]); each pass reports only its own error family.
//! [`check_init`] reports reads of bindings that are not definitely
//! initialized on every path reaching them (**E4505**). Reads the lifecycle
//! pass flags as unavailable (**E4509**) are skipped here so the combined
//! [`crate::mir_init::check`] reports each access exactly once.

use std::collections::{HashMap, HashSet};

use ast::LifecycleState;
use diag::Diagnostic;
use hir::Const;
use mir::{BlockId, Mir, MirBody, Operand, ReadTarget, Rvalue, Stmt, Terminator};
use resolve::{DefId, DefTable};
use span::Span;
use ty::{ConstVal, FunctionContract, TypeTables};

use crate::cfg;

use super::contracts::{apply_ensures, apply_predicate, pred_target};
use super::lifecycle::{call_summaries, lifecycle_error, CallSummaries, LIFE_STATES};

/// The forward abstract state of one body: storage that is *definitely*
/// initialized, storage that is *definitely* uninitialized, and program
/// storage that is *definitely* in a non-`Live` lifecycle state
/// (`Moved`/`Initializing`/`Dropped` — `Live` is the `init` set, and all
/// joins are intersections (Phase 45 increments 4–6)).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct FlowState {
    pub(crate) init: HashSet<ReadTarget>,
    pub(crate) uninit: HashSet<ReadTarget>,
    pub(crate) life: HashSet<(ReadTarget, LifecycleState)>,
}

/// The solved dataflow of one body: the tracked participants, the reachable
/// blocks with their predecessor map, and the stabilized fixpoint states.
/// The per-family report passes each walk this once.
#[derive(Clone, Debug, Default)]
pub(crate) struct Solved {
    pub(crate) tracked: HashSet<ReadTarget>,
    pub(crate) reachable: Vec<BlockId>,
    pub(crate) preds: HashMap<BlockId, Vec<BlockId>>,
    pub(crate) in_sets: HashMap<BlockId, FlowState>,
    pub(crate) out_sets: HashMap<BlockId, FlowState>,
}

/// Reports reads of bindings that are not definitely initialized on every
/// path reaching them (**E4505**).
pub fn check_init(mir: &Mir, tables: &TypeTables, defs: &DefTable) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    let entry_owner = mir.entry_body(defs).map(|body| body.owner);
    let calls = call_summaries(mir);
    for body in &mir.bodies {
        diag::cancel::checkpoint();
        check_init_body(body, tables, defs, entry_owner, &calls, &mut errors);
    }
    errors
}

fn check_init_body(
    body: &MirBody,
    tables: &TypeTables,
    defs: &DefTable,
    entry_owner: Option<DefId>,
    calls: &CallSummaries,
    errors: &mut Vec<Diagnostic>,
) {
    let solved = solve_body(body, tables, defs, entry_owner, calls);
    check_init_solved(body, tables, defs, &solved, calls, errors);
}

/// The E4505 reporting pass over an already-solved body. `mir_init::check`
/// solves each body once and shares the result with the contract and lifecycle
/// passes (CR-analyses-09).
pub(crate) fn check_init_solved(
    body: &MirBody,
    tables: &TypeTables,
    defs: &DefTable,
    solved: &Solved,
    calls: &CallSummaries,
    errors: &mut Vec<Diagnostic>,
) {
    let mut reported: HashSet<(ReadTarget, u32, u32)> = HashSet::new();
    for &b in &solved.reachable {
        let block = &body.blocks[b as usize];
        let mut state = solved.in_sets.get(&b).cloned().unwrap_or_default();
        for (i, stmt) in block.stmts.iter().enumerate() {
            diag::cancel::checkpoint();
            for (target, by_move) in stmt_accesses(stmt) {
                if solved.tracked.contains(&target) {
                    check_init_access(
                        body,
                        defs,
                        &state,
                        target,
                        by_move,
                        (b, i as u32),
                        b,
                        solved,
                        &mut reported,
                        errors,
                    );
                }
            }
            apply_stmt(&mut state, stmt, tables, defs, &solved.tracked, calls);
        }
        let point = (b, block.stmts.len() as u32);
        for target in term_uses(&block.term) {
            if solved.tracked.contains(&target) {
                check_init_access(
                    body,
                    defs,
                    &state,
                    target,
                    false,
                    point,
                    b,
                    solved,
                    &mut reported,
                    errors,
                );
            }
        }
    }
}

/// Runs the forward must-dataflow to its greatest fixpoint and returns the
/// stabilized per-block states.
pub(crate) fn solve_body(
    body: &MirBody,
    tables: &TypeTables,
    defs: &DefTable,
    entry_owner: Option<DefId>,
    calls: &CallSummaries,
) -> Solved {
    let tracked = tracked_storage(body, tables);
    let contract = tables.contracts.get(&body.owner);
    let program: HashSet<ReadTarget> = tracked.iter().copied().filter(|t| is_program(*t)).collect();
    let entry = entry_state(body, tables, defs, contract, &tracked, entry_owner);

    let reachable = reachable_blocks(body);
    let preds = predecessor_blocks(body, &reachable);

    // Forward must-dataflow: `in[b]` starts at the lattice top (all tracked
    // storage) except at the entry, and shrinks monotonically to the
    // greatest fixpoint. The entry block starts from the contract-seeded
    // entry state instead.
    let top = || FlowState {
        init: tracked.clone(),
        uninit: program.clone(),
        life: program
            .iter()
            .flat_map(|&t| LIFE_STATES.map(|word| (t, word)))
            .collect(),
    };
    let mut in_sets: HashMap<BlockId, FlowState> = reachable
        .iter()
        .map(|&b| {
            let start = if b == body.entry {
                entry.clone()
            } else {
                top()
            };
            (b, start)
        })
        .collect();
    let mut out_sets: HashMap<BlockId, FlowState> = reachable.iter().map(|&b| (b, top())).collect();
    loop {
        diag::cancel::checkpoint();
        let mut changed = false;
        for &b in &reachable {
            diag::cancel::checkpoint();
            let inn = if b == body.entry {
                entry.clone()
            } else {
                let mut inn = top();
                for &p in preds.get(&b).into_iter().flatten() {
                    let Some(out) = out_sets.get(&p) else {
                        continue;
                    };
                    inn.init.retain(|k| out.init.contains(k));
                    inn.uninit.retain(|k| out.uninit.contains(k));
                    inn.life.retain(|k| out.life.contains(k));
                }
                inn
            };
            let out = transfer(body, b, &inn, tables, defs, &tracked, calls);
            if in_sets.get(&b) != Some(&inn) {
                in_sets.insert(b, inn);
                changed = true;
            }
            if out_sets.get(&b) != Some(&out) {
                out_sets.insert(b, out);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    Solved {
        tracked,
        reachable,
        preds,
        in_sets,
        out_sets,
    }
}

/// The contract-seeded entry state of a body: program storage with a real
/// declared initializer starts `Live`, `requires X is live`/`X is
/// uninitialized` predicates are assumed (the caller proves them), and — at
/// `main` only — program storage declared `undefined` starts
/// `Uninitialized` (phase §5 step 5; no hidden runtime execution).
fn entry_state(
    body: &MirBody,
    tables: &TypeTables,
    defs: &DefTable,
    contract: Option<&FunctionContract>,
    tracked: &HashSet<ReadTarget>,
    entry_owner: Option<DefId>,
) -> FlowState {
    let mut state = FlowState {
        init: tracked
            .iter()
            .copied()
            .filter(|t| is_program(*t) && statically_live(tables, *t))
            .collect(),
        uninit: HashSet::new(),
        life: HashSet::new(),
    };
    if Some(body.owner) == entry_owner {
        state.uninit.extend(
            tracked
                .iter()
                .copied()
                .filter(|t| is_program(*t) && !statically_live(tables, *t)),
        );
    }
    if let Some(contract) = contract {
        // The entry function's `requires` cannot be proven by a caller, and
        // applying it would override the program-start axiom (unsoundly proving
        // `Live` at startup). Its reads rely on the axiom/state instead.
        if Some(body.owner) != entry_owner {
            for pred in &contract.requires {
                apply_predicate(&mut state, pred_target(pred, defs), pred.state, tracked);
            }
        }
    }
    state
}

pub(crate) fn is_program(target: ReadTarget) -> bool {
    matches!(target, ReadTarget::Global(_) | ReadTarget::Static(_))
}

/// True when program storage is `Live` by construction: its declared
/// initializer is a real value (never `undefined`), so it needs no dataflow
/// facts to be readable from program start onward.
pub(crate) fn statically_live(tables: &TypeTables, target: ReadTarget) -> bool {
    let value = match target {
        ReadTarget::Global(def) => tables.global_values.get(&def),
        ReadTarget::Static(def) => tables.local_static_values.get(&def),
        ReadTarget::Local(_) => None,
    };
    !matches!(value, Some(ConstVal::Undef))
}

/// The set of storage that can actually be uninitialized or moved in this
/// body: all program storage participates in move-state, so a `move` out of
/// statically-`Live` storage is tracked too (Phase 45 increment 6).
fn tracked_storage(body: &MirBody, tables: &TypeTables) -> HashSet<ReadTarget> {
    let mut tracked: HashSet<ReadTarget> = HashSet::new();
    for local in &body.locals {
        if tables.uninit_let_spans.contains(&local.span) {
            tracked.insert(ReadTarget::Local(local.id));
        }
    }
    for def in tables.global_values.keys() {
        tracked.insert(ReadTarget::Global(*def));
    }
    for def in tables.local_static_values.keys() {
        tracked.insert(ReadTarget::Static(*def));
    }
    // A re-assignment from `undefined` also makes a normally-initialized
    // binding a participant of this body.
    for block in &body.blocks {
        diag::cancel::checkpoint();
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            match stmt {
                Stmt::Assign(local, Rvalue::Use(op)) if is_undef(op) => {
                    tracked.insert(ReadTarget::Local(*local));
                }
                Stmt::GlobalStore { def, value } if is_undef(value) => {
                    tracked.insert(ReadTarget::Global(*def));
                }
                Stmt::StaticStore { id, value } if is_undef(value) => {
                    tracked.insert(ReadTarget::Static(id.def));
                }
                _ => {}
            }
        }
    }
    tracked
}

fn is_undef(op: &Operand) -> bool {
    matches!(op, Operand::Const(Const::Undef, _))
}

/// Blocks reachable from the entry; unreachable blocks are excluded from the
/// dataflow so a dead branch cannot poison a live join.
fn reachable_blocks(body: &MirBody) -> Vec<BlockId> {
    let mut seen: HashSet<BlockId> = HashSet::new();
    let mut work = vec![body.entry];
    let mut out = Vec::new();
    while let Some(b) = work.pop() {
        diag::cancel::checkpoint();
        if b as usize >= body.blocks.len() || !seen.insert(b) {
            continue;
        }
        out.push(b);
        work.extend(cfg::successors(&body.blocks[b as usize]));
    }
    out.sort_unstable();
    out
}

fn predecessor_blocks(body: &MirBody, reachable: &[BlockId]) -> HashMap<BlockId, Vec<BlockId>> {
    let reachable: HashSet<BlockId> = reachable.iter().copied().collect();
    let mut preds: HashMap<BlockId, Vec<BlockId>> = HashMap::new();
    for &b in reachable.iter() {
        for s in cfg::successors(&body.blocks[b as usize]) {
            diag::cancel::checkpoint();
            if reachable.contains(&s) {
                preds.entry(s).or_default().push(b);
            }
        }
    }
    preds
}

fn operand_target(op: &Operand) -> Option<ReadTarget> {
    match op {
        Operand::Copy(local) | Operand::Move(local) => Some(ReadTarget::Local(*local)),
        Operand::Const(_, _) => None,
    }
}

pub(crate) fn rvalue_uses(rvalue: &Rvalue, out: &mut Vec<ReadTarget>) {
    // Program-storage loads name their storage directly; every operand the
    // canonical walker reports is a frame local.
    match rvalue {
        Rvalue::GlobalLoad { def, .. } => out.push(ReadTarget::Global(*def)),
        Rvalue::StaticLoad { id, .. } => out.push(ReadTarget::Static(id.def)),
        // `address_of(storage)` is a storage read (Phase 45 increment 9):
        // it names the target directly, so E4505/E4509 gate it like any
        // other access to program storage.
        Rvalue::StorageAddr { target } => out.push(match target {
            mir::StorageRef::Global(g) => ReadTarget::Global(g.decl),
            mir::StorageRef::Static(id) => ReadTarget::Static(id.def),
        }),
        // Phase 45 rev 22: `address_of(local)` neither reads the local nor needs it to be
        // initialized; it hands out the storage, and `apply_defs` counts it as the
        // initialization of an `undefined` local (the out-parameter pattern).
        Rvalue::AddressOf(_) => {}
        _ => {
            for op in mir::walk::rvalue_operands(rvalue) {
                out.extend(operand_target(op));
            }
        }
    }
}

fn stmt_uses(stmt: &Stmt) -> Vec<ReadTarget> {
    let mut out = Vec::new();
    match stmt {
        Stmt::Assign(_, rvalue) => rvalue_uses(rvalue, &mut out),
        Stmt::StoreField { base, value, .. } | Stmt::StoreTupleField { base, value, .. } => {
            out.push(ReadTarget::Local(*base));
            out.extend(operand_target(value));
        }
        Stmt::StoreEnv { value, .. } | Stmt::GlobalStore { value, .. } => {
            out.extend(operand_target(value));
        }
        Stmt::StaticStore { value, .. } | Stmt::AsyncScopeExit(value) | Stmt::AsyncSpawn(value) => {
            out.extend(operand_target(value))
        }
        Stmt::Drop(local)
        | Stmt::DropOld(local)
        | Stmt::ReadAccess(local, _)
        | Stmt::WriteAccess(local, _) => {
            out.push(ReadTarget::Local(*local));
        }
        Stmt::DropIfFlag { local, flag, .. } => {
            out.push(ReadTarget::Local(*local));
            out.push(ReadTarget::Local(*flag));
        }
        Stmt::StorageLive(_)
        | Stmt::StorageDead(_)
        | Stmt::EndAccess(_)
        | Stmt::Alloc { .. }
        | Stmt::ResolveStorage(_, _)
        | Stmt::RegionEnter
        | Stmt::RegionExit
        | Stmt::ParallelEnter { .. }
        | Stmt::ParallelExit
        | Stmt::ScopeEnd(_)
        | Stmt::ParallelNode { .. }
        | Stmt::ParallelPhase
        | Stmt::Spawn { .. }
        | Stmt::CancelCheck
        | Stmt::Loc(..)
        | Stmt::BeginLoan(_)
        | Stmt::Nop => {}
    }
    out
}

pub(crate) fn term_uses(term: &Terminator) -> Vec<ReadTarget> {
    match term {
        Terminator::Branch { cond, .. } => operand_target(cond).into_iter().collect(),
        Terminator::Return(Some(op)) => operand_target(op).into_iter().collect(),
        _ => Vec::new(),
    }
}

/// The accesses of one statement as `(target, by_move)` pairs: a `move` out
/// of program storage (a load with `by_move`) is an E4509-relevant access
/// distinct from an ordinary read (Phase 45 increment 6).
pub(crate) fn stmt_accesses(stmt: &Stmt) -> Vec<(ReadTarget, bool)> {
    match stmt {
        Stmt::Assign(
            _,
            Rvalue::GlobalLoad {
                def, by_move: true, ..
            },
        ) => {
            vec![(ReadTarget::Global(*def), true)]
        }
        Stmt::Assign(
            _,
            Rvalue::StaticLoad {
                id, by_move: true, ..
            },
        ) => {
            vec![(ReadTarget::Static(id.def), true)]
        }
        _ => stmt_uses(stmt).into_iter().map(|t| (t, false)).collect(),
    }
}

fn apply_defs(state: &mut FlowState, stmt: &Stmt, tracked: &HashSet<ReadTarget>) {
    // A `move` out of program storage transitions it to `Moved` (Phase 45
    // increment 6); the load's temporary is defined like any assignment.
    let moved = match stmt {
        Stmt::Assign(
            _,
            Rvalue::GlobalLoad {
                def, by_move: true, ..
            },
        ) => Some(ReadTarget::Global(*def)),
        Stmt::Assign(
            _,
            Rvalue::StaticLoad {
                id, by_move: true, ..
            },
        ) => Some(ReadTarget::Static(id.def)),
        _ => None,
    };
    if let Some(target) = moved {
        if tracked.contains(&target) {
            state.init.remove(&target);
            state.uninit.remove(&target);
            state.life.retain(|(t, _)| *t != target);
            state.life.insert((target, LifecycleState::Moved));
        }
    }
    let def = match stmt {
        // An `undefined` value (or a fresh `StorageLive`) leaves the binding
        // uninitialized; any other assignment establishes it.
        Stmt::Assign(local, Rvalue::Use(op)) if is_undef(op) => {
            Some((ReadTarget::Local(*local), false))
        }
        Stmt::Assign(local, _) => Some((ReadTarget::Local(*local), true)),
        Stmt::GlobalStore { def, value } => Some((ReadTarget::Global(*def), !is_undef(value))),
        Stmt::StaticStore { id, value } => Some((ReadTarget::Static(id.def), !is_undef(value))),
        Stmt::StorageLive(local) | Stmt::StorageDead(local) => {
            Some((ReadTarget::Local(*local), false))
        }
        _ => None,
    };
    // Phase 45 rev 22: taking the address of a local establishes it as initialized, because the
    // pointer is how the callee fills it in. Only a binding that was `undefined` is tracked, so
    // an ordinary local is unaffected.
    if let Stmt::Assign(_, Rvalue::AddressOf(Operand::Copy(local) | Operand::Move(local))) = stmt {
        let target = ReadTarget::Local(*local);
        if tracked.contains(&target) {
            state.init.insert(target);
            state.uninit.remove(&target);
            state.life.retain(|(t, _)| *t != target);
        }
    }
    if let Some((target, gen)) = def {
        if tracked.contains(&target) {
            if gen {
                state.init.insert(target);
                state.uninit.remove(&target);
                state.life.retain(|(t, _)| *t != target);
            } else {
                state.init.remove(&target);
                state.life.retain(|(t, _)| *t != target);
                // A store of `undefined` establishes `Uninitialized`; only
                // program storage carries that state (locals are governed by
                // the initialized set alone).
                if is_program(target) {
                    state.uninit.insert(target);
                }
            }
        }
    }
}

/// Applies one statement's transfer function: definitions, then the callee
/// `ensures` a call establishes. The report passes replay this to advance
/// their per-point states exactly as the solver did.
pub(crate) fn apply_stmt(
    state: &mut FlowState,
    stmt: &Stmt,
    tables: &TypeTables,
    defs: &DefTable,
    tracked: &HashSet<ReadTarget>,
    calls: &CallSummaries,
) {
    apply_defs(state, stmt, tracked);
    if let Stmt::Assign(_, Rvalue::Call { def, .. }) = stmt {
        // Phase 45 rev 16: a callee that may move program storage leaves it `Moved` in
        // the caller; `ensures` below may still establish a later state.
        if let Some(summary) = calls.get(def) {
            for target in summary.moves.iter().filter(|t| tracked.contains(*t)) {
                state.init.remove(target);
                state.uninit.remove(target);
                state.life.retain(|(t, _)| t != target);
                state.life.insert((*target, LifecycleState::Moved));
            }
        }
        apply_ensures(state, tables, defs, *def, tracked);
    }
}

/// Applies one block's statement transfer function (definitions, then the
/// callee `ensures` a call establishes; uses are validated by the report
/// pass).
fn transfer(
    body: &MirBody,
    block: BlockId,
    inn: &FlowState,
    tables: &TypeTables,
    defs: &DefTable,
    tracked: &HashSet<ReadTarget>,
    calls: &CallSummaries,
) -> FlowState {
    let mut state = inn.clone();
    for stmt in &body.blocks[block as usize].stmts {
        diag::cancel::checkpoint();
        apply_stmt(&mut state, stmt, tables, defs, tracked, calls);
    }
    state
}

/// Checks one access to tracked storage at `point` and reports **E4505**
/// when it may be undefined. Accesses the lifecycle pass flags as
/// unavailable (**E4509**) are skipped — the lifecycle pass reports those.
#[allow(clippy::too_many_arguments)]
fn check_init_access(
    body: &MirBody,
    defs: &DefTable,
    state: &FlowState,
    target: ReadTarget,
    by_move: bool,
    point: (u32, u32),
    block: BlockId,
    solved: &Solved,
    reported: &mut HashSet<(ReadTarget, u32, u32)>,
    errors: &mut Vec<Diagnostic>,
) {
    if !reported.insert((target, point.0, point.1)) {
        return;
    }
    if lifecycle_error(
        body,
        defs,
        state,
        target,
        by_move,
        point,
        block,
        &solved.preds,
        &solved.out_sets,
    )
    .is_some()
    {
        return;
    }
    let (name, decl_span) = binding(body, defs, target);
    let access_span = access_span(body, target, point, decl_span);
    if state.init.contains(&target) {
        return;
    }
    // The conditional-path note is cheap when some but not all incoming
    // paths initialized the binding (e.g. an `if` without `else`).
    let initialized_on_some_path = solved
        .preds
        .get(&block)
        .into_iter()
        .flatten()
        .filter_map(|p| solved.out_sets.get(p))
        .any(|out| out.init.contains(&target));
    let mut diagnostic = Diagnostic::error("E4505", format!("`{name}` may be undefined here"))
        .with_primary(access_span, "this read may observe an undefined value");
    if decl_span != access_span {
        let note = if initialized_on_some_path {
            format!("`{name}` is not initialized on every path reaching this read")
        } else {
            format!("`{name}` has no definite initializer reaching this read")
        };
        diagnostic =
            diagnostic.with_note(Diagnostic::note(note).with_primary(decl_span, "declared here"));
    }
    errors.push(diagnostic);
}

/// The span of the access at `point` for `target`, falling back to the
/// declaration span when no read span was recorded.
pub(crate) fn access_span(
    body: &MirBody,
    target: ReadTarget,
    point: (u32, u32),
    decl_span: Span,
) -> Span {
    body.read_spans
        .get(&point)
        .and_then(|entries| {
            entries
                .iter()
                .find(|(entry, _)| *entry == target)
                .map(|(_, span)| *span)
        })
        .filter(|span| span.lo < span.hi)
        .unwrap_or(decl_span)
}

/// The display name and declaration span of tracked storage.
pub(crate) fn binding(body: &MirBody, defs: &DefTable, target: ReadTarget) -> (String, Span) {
    match target {
        ReadTarget::Local(id) => body
            .locals
            .iter()
            .find(|l| l.id == id)
            .map(|l| (l.name.to_string(), l.span))
            .unwrap_or_else(|| (format!("%{id}"), sentinel())),
        ReadTarget::Global(def) | ReadTarget::Static(def) => {
            let decl = defs.get(def);
            (decl.name.to_string(), decl.span)
        }
    }
}

fn sentinel() -> Span {
    Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0))
}
