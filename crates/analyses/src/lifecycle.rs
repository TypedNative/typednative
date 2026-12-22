//! Program-storage lifecycle over MIR (Phase 45 increment 6, **E4509**).
//!
//! Program storage additionally carries the lifecycle's
//! **definitely-`Moved`/`Initializing`/`Dropped`** states as a third set in
//! the solver state ([`crate::init::FlowState`]): an explicit `move` out of
//! a global/static (MIR: a load with `by_move`) transitions it to `Moved`, a
//! re-assignment or a callee `ensures` restores `Live`, and reads/moves of
//! unavailable storage are E4509 at the access with the state in the
//! message.
//!
//! [`check_lifecycle`] reports reads/moves of program storage whose
//! lifecycle state makes them unavailable (**E4509**). The E4509 decision
//! ([`lifecycle_error`]) is shared with the definite-init pass
//! ([`crate::init`]), which skips E4505 wherever an access is unavailable,
//! so the combined [`crate::mir_init::check`] reports each access exactly
//! once.

use std::collections::{HashMap, HashSet};

use ast::LifecycleState;
use diag::Diagnostic;
use mir::{BlockId, Mir, MirBody, ReadTarget, Rvalue, Stmt};
use resolve::{DefId, DefTable};
use span::Span;
use ty::TypeTables;

use super::init::{
    access_span, apply_stmt, binding, is_program, solve_body, stmt_accesses, term_uses, FlowState,
    Solved,
};

/// What a body may do to program storage, directly or through its calls (Phase 45
/// rev 16, §5 step 8). `touches` lists the storage it reads, writes or moves; `moves`
/// the storage it moves out (flow-insensitive: a move the body re-assigns before it
/// returns is still listed); `unknown` marks a closure, virtual or interface call,
/// which may access every program storage and is taken to move none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct CallSummary {
    pub(crate) touches: HashSet<ReadTarget>,
    pub(crate) moves: HashSet<ReadTarget>,
    pub(crate) unknown: bool,
}

/// The call summaries of a program, keyed by the body owner (generic instances of
/// one owner are merged).
pub(crate) type CallSummaries = HashMap<DefId, CallSummary>;

/// The call summaries of `mir`: direct accesses of each body, closed over the direct
/// call edges (`Rvalue::Call`) to a fixed point. A callee without a body (an
/// intrinsic or an extern function) contributes nothing.
pub(crate) fn call_summaries(mir: &Mir) -> CallSummaries {
    let mut summaries: CallSummaries = HashMap::new();
    let mut edges: Vec<(DefId, DefId)> = Vec::new();
    for body in &mir.bodies {
        diag::cancel::checkpoint();
        let summary = summaries.entry(body.owner).or_default();
        for block in &body.blocks {
            diag::cancel::checkpoint();
            for stmt in &block.stmts {
                diag::cancel::checkpoint();
                match stmt {
                    Stmt::GlobalStore { def, .. } => {
                        summary.touches.insert(ReadTarget::Global(*def));
                    }
                    Stmt::StaticStore { id, .. } => {
                        summary.touches.insert(ReadTarget::Static(id.def));
                    }
                    Stmt::Assign(_, Rvalue::GlobalLoad { def, by_move, .. }) => {
                        summary.touches.insert(ReadTarget::Global(*def));
                        if *by_move {
                            summary.moves.insert(ReadTarget::Global(*def));
                        }
                    }
                    Stmt::Assign(_, Rvalue::StaticLoad { id, by_move }) => {
                        summary.touches.insert(ReadTarget::Static(id.def));
                        if *by_move {
                            summary.moves.insert(ReadTarget::Static(id.def));
                        }
                    }
                    Stmt::Assign(_, Rvalue::Call { def, .. }) => edges.push((body.owner, *def)),
                    Stmt::Assign(
                        _,
                        Rvalue::CallClosure { .. }
                        | Rvalue::VirtualCall { .. }
                        | Rvalue::InterfaceCall { .. },
                    ) => summary.unknown = true,
                    _ => {}
                }
            }
        }
    }
    loop {
        diag::cancel::checkpoint();
        let mut changed = false;
        for &(caller, callee) in &edges {
            let Some(callee_summary) = summaries.get(&callee).cloned() else {
                continue;
            };
            let caller_summary = summaries.entry(caller).or_default();
            let before = caller_summary.clone();
            caller_summary.touches.extend(callee_summary.touches);
            caller_summary.moves.extend(callee_summary.moves);
            caller_summary.unknown |= callee_summary.unknown;
            changed |= *caller_summary != before;
        }
        if !changed {
            return summaries;
        }
    }
}

/// The non-`Live`/`Uninitialized` lifecycle states tracked in
/// [`FlowState::life`].
pub(crate) const LIFE_STATES: [LifecycleState; 3] = [
    LifecycleState::Moved,
    LifecycleState::Initializing,
    LifecycleState::Dropped,
];

/// The definite lifecycle state of program storage in `state`, if it is in a
/// non-`Live`/`Uninitialized` state on every reaching path.
pub(crate) fn definite_state(state: &FlowState, target: ReadTarget) -> Option<LifecycleState> {
    state
        .life
        .iter()
        .find(|(t, _)| *t == target)
        .map(|(_, word)| *word)
}

/// Reports reads/moves of program storage whose lifecycle state makes them
/// unavailable (**E4509**).
pub fn check_lifecycle(mir: &Mir, tables: &TypeTables, defs: &DefTable) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    let entry_owner = mir.entry_body(defs).map(|body| body.owner);
    let calls = call_summaries(mir);
    for body in &mir.bodies {
        diag::cancel::checkpoint();
        check_lifecycle_body(body, tables, defs, entry_owner, &calls, &mut errors);
    }
    errors
}

/// **E4509** (Phase 45 rev 16, §5 step 8b): a direct call whose callee may access
/// program storage that is definitely `Moved` in the caller at that call. The state
/// is the one before the call; a closure, virtual or interface call may access every
/// program storage.
fn moved_callee_errors(
    body: &MirBody,
    defs: &DefTable,
    state: &FlowState,
    solved: &Solved,
    block: BlockId,
    call: (DefId, Span),
    calls: &CallSummaries,
) -> Vec<Diagnostic> {
    let (def, span) = call;
    let Some(summary) = calls.get(&def) else {
        return Vec::new();
    };
    let callee = defs.get(def).name.to_string();
    let mut targets: Vec<(String, Span)> = solved
        .tracked
        .iter()
        .copied()
        .filter(|t| is_program(*t) && (summary.unknown || summary.touches.contains(t)))
        .filter(|t| {
            let word = definite_state(state, *t)
                .or_else(|| life_on_some_path(&solved.preds, &solved.out_sets, block, *t));
            matches!(word, Some(LifecycleState::Moved))
        })
        .map(|t| {
            let (name, decl_span) = binding(body, defs, t);
            (name, decl_span)
        })
        .collect();
    targets.sort_by(|a, b| a.0.cmp(&b.0));
    targets
        .into_iter()
        .map(|(name, decl_span)| {
            let mut diagnostic = Diagnostic::error(
                "E4509",
                format!("cannot call `{callee}`: it may access `{name}`, which is moved out here"),
            )
            .with_primary(
                span,
                format!("`{callee}` may read, write or move `{name}`, which is moved out here"),
            );
            if decl_span != span {
                diagnostic = diagnostic.with_note(
                    Diagnostic::note(format!("`{name}` is program storage declared here"))
                        .with_primary(decl_span, "declared here"),
                );
            }
            diagnostic
        })
        .collect()
}

fn check_lifecycle_body(
    body: &MirBody,
    tables: &TypeTables,
    defs: &DefTable,
    entry_owner: Option<resolve::DefId>,
    calls: &CallSummaries,
    errors: &mut Vec<Diagnostic>,
) {
    let solved = solve_body(body, tables, defs, entry_owner, calls);
    check_lifecycle_solved(body, tables, defs, &solved, calls, errors);
}

/// The E4509 reporting pass over an already-solved body (CR-analyses-09).
pub(crate) fn check_lifecycle_solved(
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
            if let Stmt::Assign(_, Rvalue::Call { def, span, .. }) = stmt {
                errors.extend(moved_callee_errors(
                    body,
                    defs,
                    &state,
                    solved,
                    b,
                    (*def, *span),
                    calls,
                ));
            }
            for (target, by_move) in stmt_accesses(stmt) {
                if solved.tracked.contains(&target) && reported.insert((target, b, i as u32)) {
                    if let Some(diagnostic) = lifecycle_error(
                        body,
                        defs,
                        &state,
                        target,
                        by_move,
                        (b, i as u32),
                        b,
                        &solved.preds,
                        &solved.out_sets,
                    ) {
                        errors.push(diagnostic);
                    }
                }
            }
            apply_stmt(&mut state, stmt, tables, defs, &solved.tracked, calls);
        }
        let point = (b, block.stmts.len() as u32);
        for target in term_uses(&block.term) {
            if solved.tracked.contains(&target) && reported.insert((target, point.0, point.1)) {
                if let Some(diagnostic) = lifecycle_error(
                    body,
                    defs,
                    &state,
                    target,
                    false,
                    point,
                    b,
                    &solved.preds,
                    &solved.out_sets,
                ) {
                    errors.push(diagnostic);
                }
            }
        }
    }
}

/// The **E4509** decision for one access to tracked storage: `Some` with the
/// diagnostic when program storage is unavailable — a definite or
/// path-dependent `Moved`/`Initializing`/`Dropped` state, or a `move` from
/// `Uninitialized` storage — and `None` when lifecycle has nothing to
/// report (the definite-init pass then decides on **E4505**).
#[allow(clippy::too_many_arguments)]
pub(crate) fn lifecycle_error(
    body: &MirBody,
    defs: &DefTable,
    state: &FlowState,
    target: ReadTarget,
    by_move: bool,
    point: (u32, u32),
    block: BlockId,
    preds: &HashMap<BlockId, Vec<BlockId>>,
    out_sets: &HashMap<BlockId, FlowState>,
) -> Option<Diagnostic> {
    let (name, decl_span) = binding(body, defs, target);
    let access_span = access_span(body, target, point, decl_span);
    if let Some(word) = definite_state(state, target) {
        return Some(unavailable(
            &name,
            word,
            by_move,
            true,
            access_span,
            decl_span,
        ));
    }
    if by_move && state.uninit.contains(&target) {
        return Some(unavailable(
            &name,
            LifecycleState::Uninitialized,
            by_move,
            true,
            access_span,
            decl_span,
        ));
    }
    if state.init.contains(&target) {
        return None;
    }
    // Some — but not all — reaching paths leave the storage in a non-live
    // lifecycle state (e.g. an `if` without `else` moved it); when no path
    // did, the binding may be undefined (E4505, decided by the init pass).
    if !state.uninit.contains(&target) {
        if let Some(word) = life_on_some_path(preds, out_sets, block, target) {
            return Some(unavailable(
                &name,
                word,
                by_move,
                false,
                access_span,
                decl_span,
            ));
        }
    }
    None
}

/// The lifecycle state some — but not all — incoming paths leave `target` in
/// (`None` when no path does). Definite states are caught by [`definite_state`]
/// on the joined state before this runs.
///
/// The walk follows predecessors transitively (A45-05): the join keeps only the
/// states that hold on **every** path, so a loop body's `Moved` at the back edge
/// never reaches the header's joined state. A read in the loop must still be
/// reported as "may be moved", and the evidence sits on the reachable
/// predecessor chain, not only on the immediate predecessors. The states found
/// are ordered so the report is deterministic (P00.6.5).
fn life_on_some_path(
    preds: &HashMap<BlockId, Vec<BlockId>>,
    out_sets: &HashMap<BlockId, FlowState>,
    block: BlockId,
    target: ReadTarget,
) -> Option<LifecycleState> {
    let mut seen: HashSet<BlockId> = HashSet::new();
    let mut stack: Vec<BlockId> = preds.get(&block).cloned().unwrap_or_default();
    let mut words: Vec<LifecycleState> = Vec::new();
    while let Some(p) = stack.pop() {
        diag::cancel::checkpoint();
        if !seen.insert(p) {
            continue;
        }
        if let Some(out) = out_sets.get(&p) {
            words.extend(
                out.life
                    .iter()
                    .filter(|(t, _)| *t == target)
                    .map(|(_, word)| *word),
            );
        }
        stack.extend(preds.get(&p).cloned().unwrap_or_default());
    }
    words.sort_by_key(|word| word.as_str());
    words.first().copied()
}

/// **E4509**: an access to program storage that is unavailable — `word` is
/// the lifecycle state at the access, definite or holding on some reaching
/// path.
fn unavailable(
    name: &str,
    word: LifecycleState,
    by_move: bool,
    definite: bool,
    access_span: Span,
    decl_span: Span,
) -> Diagnostic {
    let word = word.as_str();
    let (message, label) = match (by_move, definite) {
        (true, true) => (
            format!("cannot move out of `{name}`: it is {word}"),
            format!("this move reads {word} program storage"),
        ),
        (true, false) => (
            format!("cannot move out of `{name}`: it may be {word}"),
            format!("program storage may be {word} on some path reaching this move"),
        ),
        (false, true) => (
            format!("cannot read `{name}`: it is {word}"),
            format!("this read observes {word} program storage"),
        ),
        (false, false) => (
            format!("cannot read `{name}`: it may be {word}"),
            format!("program storage may be {word} on some path reaching this read"),
        ),
    };
    let mut diagnostic = Diagnostic::error("E4509", message).with_primary(access_span, label);
    if decl_span != access_span {
        diagnostic = diagnostic.with_note(
            Diagnostic::note(format!("`{name}` is program storage declared here"))
                .with_primary(decl_span, "declared here"),
        );
    }
    diagnostic
}

/// Removes the replaced-value read of a whole-global store whose storage is
/// definitely `Moved` or `Uninitialized` at the store (Phase 45 rev 16, §5 step 8a):
/// such a store drops nothing, so the lowering's read and `DropOld` before it go. A
/// store over a possibly `Live` value keeps the pair, so the drop runs, and the read is
/// checked like any other access (E4505 or E4509 with the state).
pub fn strip_dead_global_replacements(mir: &mut Mir, tables: &TypeTables, defs: &DefTable) {
    mir.touch();
    let calls = call_summaries(mir);
    let entry_owner = mir.entry_body(defs).map(|body| body.owner);
    for index in 0..mir.bodies.len() {
        diag::cancel::checkpoint();
        let dead = dead_global_replacements(&mir.bodies[index], tables, defs, entry_owner, &calls);
        if dead.is_empty() {
            continue;
        }
        for (b, block) in mir.bodies[index].blocks.iter_mut().enumerate() {
            diag::cancel::checkpoint();
            let stmts = std::mem::take(&mut block.stmts);
            block.stmts = stmts
                .into_iter()
                .enumerate()
                .filter(|(i, _)| !dead.contains(&(b as BlockId, *i)))
                .map(|(_, stmt)| stmt)
                .collect();
        }
    }
}

fn dead_global_replacements(
    body: &MirBody,
    tables: &TypeTables,
    defs: &DefTable,
    entry_owner: Option<DefId>,
    calls: &CallSummaries,
) -> HashSet<(BlockId, usize)> {
    let solved = solve_body(body, tables, defs, entry_owner, calls);
    let mut dead = HashSet::new();
    for &b in &solved.reachable {
        let block = &body.blocks[b as usize];
        let mut state = solved.in_sets.get(&b).cloned().unwrap_or_default();
        for (i, stmt) in block.stmts.iter().enumerate() {
            diag::cancel::checkpoint();
            if let Some(target) = replaced_global_read(&block.stmts, i) {
                let moved = matches!(definite_state(&state, target), Some(LifecycleState::Moved));
                if moved || state.uninit.contains(&target) {
                    dead.insert((b, i));
                    dead.insert((b, i + 1));
                }
            }
            apply_stmt(&mut state, stmt, tables, defs, &solved.tracked, calls);
        }
    }
    dead
}

/// The replaced-value pair of a whole-global store at statement `i`: a copy of the
/// global into a temporary, its `DropOld`, then the `GlobalStore` of that global.
fn replaced_global_read(stmts: &[Stmt], i: usize) -> Option<ReadTarget> {
    let (
        Some(Stmt::Assign(
            temp,
            Rvalue::GlobalLoad {
                def,
                by_move: false,
                ..
            },
        )),
        Some(Stmt::DropOld(old)),
        Some(Stmt::GlobalStore { def: stored, .. }),
    ) = (stmts.get(i), stmts.get(i + 1), stmts.get(i + 2))
    else {
        return None;
    };
    (temp == old && def == stored).then_some(ReadTarget::Global(*def))
}
