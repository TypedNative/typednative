//! Resource-state contracts over MIR (Phase 45 increment 5, **E4507**).
//!
//! Alongside the definitely-initialized set the solver ([`crate::init`])
//! keeps the dual **definitely-uninitialized** set over program storage —
//! the `(Init, Uninit)` pair is the resource state `requires`/`ensures`
//! contracts reason about. A call must prove every callee `requires`
//! predicate from the caller's state (`X is live` ⇔ `X` ∈ Init, or `X` has
//! a real initializer this body never mutates; `X is uninitialized` ⇔ `X` ∈
//! Uninit); a successful call applies the callee `ensures`; `main`'s entry
//! axiomatizes program-start `Uninitialized` storage (no hidden runtime
//! execution — `main` is the only entry); and each body is checked against
//! its own `ensures` at every normal exit. `requires X is live` also seeds
//! the callee's entry state, so a read whose establishing store lives in
//! another function is discharged by the contract the caller proved (E4505
//! becomes context-sensitive where a `requires` proves it). Contracts are
//! *declared*, so cyclic call graphs terminate compositionally: each
//! declared contract is assumed while the per-body proof iterates a
//! monotone fixpoint over the finite `(Init, Uninit)` subset-lattice with
//! intersection joins — no iteration over the call graph is needed.
//!
//! All five contract states are decidable against the solver state:
//! `requires`/`ensures` predicates in `initializing`/`moved`/`dropped`
//! prove when the state holds and report E4507 when it does not
//! (`Initializing`/`Dropped` are established only by declared contracts —
//! no statement produces them yet).
//!
//! [`check_contracts`] reports an unmet resource-state contract (**E4507**):
//! a `requires` predicate the caller cannot prove at a call, or an
//! `ensures` predicate the callee's body does not establish at some exit.

use std::collections::HashSet;

use ast::LifecycleState;
use diag::Diagnostic;
use mir::{BlockId, Mir, MirBody, ReadTarget, Rvalue, Stmt, Terminator};
use resolve::{DefId, DefKind, DefTable};
use span::Span;
use ty::{ContractPredicate, FunctionContract, TypeTables};

use super::init::{apply_stmt, is_program, solve_body, statically_live, FlowState, Solved};
use super::lifecycle::{call_summaries, definite_state, CallSummaries};

pub(crate) fn pred_target(pred: &ContractPredicate, defs: &DefTable) -> ReadTarget {
    if defs.get(pred.storage).kind == DefKind::Static {
        ReadTarget::Static(pred.storage)
    } else {
        ReadTarget::Global(pred.storage)
    }
}

/// Applies one lifecycle-state predicate to the state: `Live`/
/// `Uninitialized` land in the `(Init, Uninit)` pair, the other program
/// states in the `life` set — all five are decidable against the same state
/// (Phase 45 increment 6).
pub(crate) fn apply_predicate(
    state: &mut FlowState,
    target: ReadTarget,
    word: LifecycleState,
    tracked: &HashSet<ReadTarget>,
) {
    if !tracked.contains(&target) {
        return;
    }
    match word {
        LifecycleState::Live => {
            state.init.insert(target);
            state.uninit.remove(&target);
            state.life.retain(|(t, _)| *t != target);
        }
        LifecycleState::Uninitialized if is_program(target) => {
            state.uninit.insert(target);
            state.init.remove(&target);
            state.life.retain(|(t, _)| *t != target);
        }
        LifecycleState::Initializing | LifecycleState::Moved | LifecycleState::Dropped
            if is_program(target) =>
        {
            state.life.retain(|(t, _)| *t != target);
            state.life.insert((target, word));
            state.init.remove(&target);
            state.uninit.remove(&target);
        }
        _ => {}
    }
}

/// Establishes the callee's `ensures` predicates in the caller's state after
/// a successful call.
pub(crate) fn apply_ensures(
    state: &mut FlowState,
    tables: &TypeTables,
    defs: &DefTable,
    callee: DefId,
    tracked: &HashSet<ReadTarget>,
) {
    let Some(contract) = tables.contracts.get(&callee) else {
        return;
    };
    for pred in &contract.ensures {
        apply_predicate(state, pred_target(pred, defs), pred.state, tracked);
    }
}

/// True when the predicate holds in `state` at a program point.
fn proved(
    word: LifecycleState,
    target: ReadTarget,
    state: &FlowState,
    tracked: &HashSet<ReadTarget>,
    tables: &TypeTables,
) -> bool {
    match word {
        LifecycleState::Live => {
            state.init.contains(&target)
                || (!tracked.contains(&target) && statically_live(tables, target))
        }
        LifecycleState::Uninitialized => state.uninit.contains(&target),
        LifecycleState::Initializing | LifecycleState::Moved | LifecycleState::Dropped => {
            definite_state(state, target) == Some(word)
        }
    }
}

/// Reports unmet resource-state contracts (**E4507**): a `requires`
/// predicate the caller cannot prove at a call, or an `ensures` predicate
/// the callee's body does not establish at some exit.
pub fn check_contracts(mir: &Mir, tables: &TypeTables, defs: &DefTable) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    let entry_owner = mir.entry_body(defs).map(|body| body.owner);
    let calls = call_summaries(mir);
    for body in &mir.bodies {
        diag::cancel::checkpoint();
        check_contracts_body(body, tables, defs, entry_owner, &calls, &mut errors);
    }
    errors
}

fn check_contracts_body(
    body: &MirBody,
    tables: &TypeTables,
    defs: &DefTable,
    entry_owner: Option<DefId>,
    calls: &CallSummaries,
    errors: &mut Vec<Diagnostic>,
) {
    let solved = solve_body(body, tables, defs, entry_owner, calls);
    check_contracts_solved(body, tables, defs, entry_owner, &solved, calls, errors);
}

/// The E4507 body pass over an already-solved body (CR-analyses-09).
pub(crate) fn check_contracts_solved(
    body: &MirBody,
    tables: &TypeTables,
    defs: &DefTable,
    entry_owner: Option<DefId>,
    solved: &Solved,
    calls: &CallSummaries,
    errors: &mut Vec<Diagnostic>,
) {
    let contract = tables.contracts.get(&body.owner);
    if Some(body.owner) == entry_owner {
        if let (Some(contract), Some(start)) = (contract, solved.in_sets.get(&body.entry)) {
            for pred in &contract.requires {
                let target = pred_target(pred, defs);
                if proved(pred.state, target, start, &solved.tracked, tables) {
                    continue;
                }
                let name = &defs.get(pred.storage).name;
                let actual = if start.init.contains(&target) {
                    "live"
                } else if start.uninit.contains(&target) {
                    "uninitialized"
                } else {
                    "not established"
                };
                errors.push(
                    Diagnostic::error(
                        "E4507",
                        format!(
                            "entry precondition `{name} is {}` is not established at program start",
                            pred.state.as_str()
                        ),
                    )
                    .with_primary(pred.span, "unmet entry `requires` predicate")
                    .with_note(Diagnostic::note(format!(
                        "`{name}` is {actual} at program start"
                    ))),
                );
            }
        }
    }
    let mut reported_requires: HashSet<(DefId, usize, u32, u32)> = HashSet::new();
    let mut reported_ensures: HashSet<(DefId, usize)> = HashSet::new();
    for &b in &solved.reachable {
        let block = &body.blocks[b as usize];
        let mut state = solved.in_sets.get(&b).cloned().unwrap_or_default();
        for (i, stmt) in block.stmts.iter().enumerate() {
            diag::cancel::checkpoint();
            let call = match stmt {
                Stmt::Assign(_, Rvalue::Call { def, span, .. }) => Some((*def, *span)),
                _ => None,
            };
            // The precondition is proved *before* the call executes; its
            // postconditions hold *after* it.
            if let Some((callee, span)) = call {
                report_requires(
                    tables,
                    defs,
                    callee,
                    span,
                    (b, i as u32),
                    &state,
                    &solved.tracked,
                    &mut reported_requires,
                    errors,
                );
            }
            apply_stmt(&mut state, stmt, tables, defs, &solved.tracked, calls);
        }
        // Every normal exit must establish the body's own postconditions.
        if matches!(block.term, Terminator::Return(_)) {
            if let Some(contract) = contract {
                report_ensures(
                    body,
                    defs,
                    contract,
                    &state,
                    &solved.tracked,
                    tables,
                    &mut reported_ensures,
                    errors,
                );
            }
        }
    }
}

/// **E4507**: a `requires` predicate of `callee` that the caller's state
/// cannot prove at this call.
#[allow(clippy::too_many_arguments)]
fn report_requires(
    tables: &TypeTables,
    defs: &DefTable,
    callee: DefId,
    call_span: Span,
    point: (u32, u32),
    state: &FlowState,
    tracked: &HashSet<ReadTarget>,
    reported: &mut HashSet<(DefId, usize, u32, u32)>,
    errors: &mut Vec<Diagnostic>,
) {
    let Some(contract) = tables.contracts.get(&callee) else {
        return;
    };
    let callee_name = &defs.get(callee).name;
    for (i, pred) in contract.requires.iter().enumerate() {
        if proved(pred.state, pred_target(pred, defs), state, tracked, tables) {
            continue;
        }
        if !reported.insert((callee, i, point.0, point.1)) {
            continue;
        }
        let name = &defs.get(pred.storage).name;
        let word = pred.state.as_str();
        let call_span = if call_span.lo < call_span.hi {
            call_span
        } else {
            defs.get(callee).span
        };
        let mut diagnostic = Diagnostic::error(
            "E4507",
            format!(
                "precondition `{name} is {word}` of `{callee_name}` is not established \
                 at this call"
            ),
        )
        .with_primary(call_span, "unmet `requires` predicate");
        diagnostic = diagnostic.with_note(
            Diagnostic::note(format!(
                "`{name} is {word}` is declared by `{callee_name}` here"
            ))
            .with_primary(pred.span, "in this contract clause"),
        );
        errors.push(diagnostic);
    }
}

/// **E4507**: an `ensures` predicate the body does not establish on every
/// normal exit (design §24.2 step 1).
#[allow(clippy::too_many_arguments)]
fn report_ensures(
    body: &MirBody,
    defs: &DefTable,
    contract: &FunctionContract,
    state: &FlowState,
    tracked: &HashSet<ReadTarget>,
    tables: &TypeTables,
    reported: &mut HashSet<(DefId, usize)>,
    errors: &mut Vec<Diagnostic>,
) {
    for (i, pred) in contract.ensures.iter().enumerate() {
        if proved(pred.state, pred_target(pred, defs), state, tracked, tables) {
            continue;
        }
        if !reported.insert((body.owner, i)) {
            continue;
        }
        let name = &defs.get(pred.storage).name;
        let word = pred.state.as_str();
        let fname = &defs.get(body.owner).name;
        errors.push(
            Diagnostic::error(
                "E4507",
                format!("postcondition `{name} is {word}` of `{fname}` is not established"),
            )
            .with_primary(pred.span, "this postcondition must hold at every exit")
            .with_note(Diagnostic::note(format!(
                "`{name} is {word}` does not hold on every normal exit of `{fname}`"
            ))),
        );
    }
}

/// The **E4508** violation of one `NeedsDrop` global at one normal exit:
/// `Some("live" | "initializing" | "maybe")` when the state is not provably
/// in `{Uninitialized, Moved, Dropped}` — definitely so when the state says
/// so, "maybe" when some reaching path may leave it `live` (proof-based,
/// matching §6 invariant 6's discipline). `None` when the obligation is
/// discharged (`uninitialized`, `moved`, or `dropped`).
fn exit_violation(state: &FlowState, target: ReadTarget) -> Option<&'static str> {
    if state.uninit.contains(&target) {
        return None;
    }
    match definite_state(state, target) {
        Some(LifecycleState::Moved) | Some(LifecycleState::Dropped) => None,
        Some(LifecycleState::Initializing) => Some("initializing"),
        None if state.init.contains(&target) => Some("live"),
        None => Some("maybe"),
        // `Live` and `Uninitialized` never occupy the `life` set.
        Some(_) => None,
    }
}

/// The synthetic normal-program-exit postcondition (**E4508**, frozen
/// decision 9 / phase §5 step 6, design §24.4): at every normal exit of
/// the entry body — the first MIR body named `main` (increment 7's
/// selection; no `main` means no program-exit boundary) — each `NeedsDrop`
/// global must be provably `uninitialized`, `moved`, or `dropped`. One
/// report per storage, anchored at the first violating exit in
/// deterministic block order; unreachable exits never count. Local
/// `static let` storage cannot participate: the frozen §7 E4510 gate keeps
/// `NeedsDrop` types out of local statics, so only globals are checked
/// (recorded rather than pretending statics exist here). The states are
/// read from the same solved flow the E4507 `ensures` check reads.
pub fn check_program_exit(
    mir: &Mir,
    tables: &TypeTables,
    defs: &DefTable,
    cx: &ty::TyCtx,
    struct_instances: &[ty::StructInstance],
) -> Vec<Diagnostic> {
    let Some(entry) = mir.entry_body(defs) else {
        return Vec::new();
    };
    let calls = call_summaries(mir);
    let solved = solve_body(entry, tables, defs, Some(entry.owner), &calls);
    check_program_exit_solved(entry, tables, defs, cx, struct_instances, &solved, &calls)
}

/// The E4508 exit pass over an already-solved entry body (CR-analyses-09).
#[allow(clippy::too_many_arguments)]
pub(crate) fn check_program_exit_solved(
    entry: &MirBody,
    tables: &TypeTables,
    defs: &DefTable,
    cx: &ty::TyCtx,
    struct_instances: &[ty::StructInstance],
    solved: &Solved,
    calls: &CallSummaries,
) -> Vec<Diagnostic> {
    // Replay each reachable block to its normal exits (mirroring the
    // `ensures` pass above).
    let mut exits: Vec<(BlockId, FlowState)> = Vec::new();
    for &b in &solved.reachable {
        let block = &entry.blocks[b as usize];
        let mut state = solved.in_sets.get(&b).cloned().unwrap_or_default();
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            apply_stmt(&mut state, stmt, tables, defs, &solved.tracked, calls);
        }
        if matches!(block.term, Terminator::Return(_)) {
            exits.push((b, state));
        }
    }
    let mut errors = Vec::new();
    let mut globals: Vec<DefId> = tables.global_tys.keys().copied().collect();
    globals.sort_by_key(|d| d.0);
    for def in globals {
        let Some(ty) = tables.global_tys.get(&def).copied() else {
            continue;
        };
        if !ty::needs_drop_of(cx, tables, struct_instances, ty) {
            continue;
        }
        let target = ReadTarget::Global(def);
        if !solved.tracked.contains(&target) {
            // The declaration failed to fold (an E4502 already reported);
            // there is no storage obligation to prove.
            continue;
        }
        for (_, state) in &exits {
            let Some(word) = exit_violation(state, target) else {
                continue;
            };
            errors.push(exit_diagnostic(defs, cx, ty, def, word));
            break; // one report per storage (first violating exit)
        }
    }
    errors
}

/// The **E4508** diagnostic for one offending storage at its declaration
/// (the exit itself has no span; the declaration anchors the obligation).
fn exit_diagnostic(
    defs: &DefTable,
    cx: &ty::TyCtx,
    ty: ty::TyId,
    def: DefId,
    word: &'static str,
) -> Diagnostic {
    let decl = defs.get(def);
    let name = &decl.name;
    let type_name = cx.display(cx.resolve(ty));
    let (message, label) = match word {
        "live" => (
            format!("program storage `{name}` is left `live` at normal program exit"),
            "`NeedsDrop` program storage must not be `live` at program exit",
        ),
        "initializing" => (
            format!("program storage `{name}` is left `initializing` at normal program exit"),
            "`NeedsDrop` program storage must not be `initializing` at program exit",
        ),
        _ => (
            format!("program storage `{name}` may be left `live` at normal program exit"),
            "exit state not provably `uninitialized`, `moved`, or `dropped` on every path",
        ),
    };
    Diagnostic::error("E4508", message)
        .with_primary(decl.span, label)
        .with_note(Diagnostic::note(format!(
            "`{type_name}` is `NeedsDrop`: normal program exit carries no implicit \
             destruction order — `move` the value to another owner (design §20) or \
             establish an `ensures` contract state before the entry function returns"
        )))
}
