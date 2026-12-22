//! Whole-program alias queries over the MIR.
//!
//! (CR-analyses-10: the unused `call_graph`/`affected_bodies` incremental
//! invalidation helpers were removed; the incremental core keys on the
//! build-graph layer, Phase 44.)
//!
//! Phase 23 (G08/G04 precision) adds two whole-program alias facts over the
//! same MIR: [`closure_call_targets`] resolves the statically-known closure
//! ids flowing to an indirect call site, and [`return_alias_params`]
//! computes, per callee, which formal parameters may flow back to the caller
//! through the return value.

use std::collections::{BTreeSet, HashMap, HashSet};

use mir::{LocalId, Mir, MirBody, Operand, Rvalue, Terminator};
use resolve::DefId;

mod retention;
pub use retention::{retention_params, RetentionMap};

fn operand_local(op: &Operand) -> Option<LocalId> {
    match op {
        Operand::Copy(local) | Operand::Move(local) => Some(*local),
        Operand::Const(_, _) => None,
    }
}

/// One statically-known closure value reaching an indirect call site: the
/// lifted closure id plus the construction site's capture operands as locals
/// (`None` for constant captures).
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct ClosureTarget {
    pub id: u32,
    pub captures: Vec<Option<LocalId>>,
}

/// Resolves the statically-known closure targets of an indirect call's callee
/// operand (Phase 23 closure-target union, §5.3/§5.6).
///
/// Follows the callee local backwards through `Use` copies to the
/// `ClosureCtor` definitions that may have produced it. Returns `None`
/// (conservative: the caller keeps the `Unknown` fallback) when the callee
/// is a parameter, is defined by anything other than a closure construction
/// or a copy, or has no visible definition. Reassignment unions every
/// construction found, which is the sound may-target set. The output is
/// sorted by `(id, captures)` so it never depends on statement order.
pub fn closure_call_targets(body: &MirBody, callee: &Operand) -> Option<Vec<ClosureTarget>> {
    let root = operand_local(callee)?;
    let mut targets: Vec<ClosureTarget> = Vec::new();
    let mut visited: HashSet<LocalId> = HashSet::new();
    let mut work: Vec<LocalId> = vec![root];
    let mut unknown = false;
    while let Some(local) = work.pop() {
        diag::cancel::checkpoint();
        if !visited.insert(local) {
            continue;
        }
        let mut defined = false;
        for block in &body.blocks {
            diag::cancel::checkpoint();
            for stmt in &block.stmts {
                diag::cancel::checkpoint();
                let mir::Stmt::Assign(dst, rvalue) = stmt else {
                    continue;
                };
                if *dst != local {
                    continue;
                }
                defined = true;
                match rvalue {
                    Rvalue::ClosureCtor { id, captures, .. } => targets.push(ClosureTarget {
                        id: *id,
                        captures: captures.iter().map(operand_local).collect(),
                    }),
                    Rvalue::Use(op) => {
                        if let Some(next) = operand_local(op) {
                            work.push(next);
                        }
                    }
                    _ => unknown = true,
                }
            }
        }
        if !defined {
            // A parameter (or otherwise undefined local): any closure value
            // may flow in from the caller.
            unknown = true;
        }
    }
    if unknown || targets.is_empty() {
        return None;
    }
    targets.sort();
    targets.dedup();
    Some(targets)
}

/// The lifted closure ids whose bodies may touch their environment by
/// reference (Phase 23 closure-target union).
///
/// A by-reference capture is the enclosing frame local's address, so a
/// by-reference `StoreEnv`/`EnvLoad` (or any `EnvAddr`, which exposes the
/// address a capture holds) reads or writes caller memory at call time.
/// Calls resolving only to such targets keep the `Unknown` fallback;
/// by-value environment traffic is a private copy and needs no caller
/// effect.
pub fn closure_borrows_env(mir: &Mir) -> BTreeSet<u32> {
    mir.bodies
        .iter()
        .filter_map(|body| {
            let id = body.closure?;
            if body.blocks.iter().any(|block| {
                block.stmts.iter().any(|stmt| match stmt {
                    mir::Stmt::StoreEnv { by_ref: true, .. } => true,
                    mir::Stmt::Assign(_, rvalue) => matches!(
                        rvalue,
                        Rvalue::EnvLoad { by_ref: true, .. } | Rvalue::EnvAddr { .. }
                    ),
                    _ => false,
                })
            }) {
                Some(id)
            } else {
                None
            }
        })
        .collect()
}

/// What a lifted closure may return to its caller (Phase 23 call-return
/// alias, §5.2): the explicit parameter indices that may flow to the return
/// value, plus whether a captured value may flow back (a capture is a
/// caller-body local, not an argument index, so it is a flag rather than a
/// set).
#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct ClosureRet {
    pub params: BTreeSet<usize>,
    pub returns_capture: bool,
}

/// Per-callee return-alias facts (Phase 23 call-return alias, §5.2): which
/// formal parameters may flow back to the caller through the return value.
///
/// Every set is a conservative superset of the true flowing parameters.
/// `for_def` returns `None` for a callee with no MIR body (unknown callee:
/// the consumer assumes every argument aliases the result); a present but
/// empty set means the callee provably returns no parameter (a fresh
/// allocation or a value that never was a parameter). Sets only shrink the
/// historical coarse rule, never widen it.
#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct ReturnAliasMap {
    fns: HashMap<DefId, BTreeSet<usize>>,
    instances: HashMap<String, BTreeSet<usize>>,
    closures: HashMap<u32, ClosureRet>,
    aggregate_loans: bool,
    constructor_loans: bool,
}

impl ReturnAliasMap {
    /// The parameter indices of `def` that may flow to its return value, or
    /// `None` when `def` has no MIR body.
    pub fn for_def(&self, def: DefId) -> Option<&BTreeSet<usize>> {
        self.fns.get(&def)
    }

    pub fn for_call(&self, name: &str, def: DefId) -> Option<&BTreeSet<usize>> {
        self.instances.get(name).or_else(|| self.for_def(def))
    }

    /// What closure `id` may return, or `None` when no body carries the id.
    pub fn closure_ret(&self, id: u32) -> Option<&ClosureRet> {
        self.closures.get(&id)
    }
}

/// Computes [`ReturnAliasMap`] with a monotone whole-program fixpoint.
///
/// Direct returns, copies, field/element projections, and sub-views recurse
/// to their source; fresh constructors and pure computations contribute
/// nothing; direct calls forward through the callee's current set; closure
/// calls forward through the resolved targets' sets plus their captures when
/// a capture may flow back. Anything else (memory loads, unknown callees and
/// targets, opaque runtime nodes) falls back to every parameter, matching
/// the historical coarse rule. Sets grow monotonically, so iteration
/// terminates; all sets are ordered, so the result is deterministic.
pub fn return_alias_params(mir: &Mir) -> ReturnAliasMap {
    return_aliases(mir, false, &HashMap::new(), &HashSet::new())
}

/// Loans carried inside aggregates are distinct from identity of the returned
/// handle: `C(existing)` constructs a new object but may carry existing loans.
pub fn return_loan_params(mir: &Mir) -> ReturnAliasMap {
    return_aliases(mir, true, &HashMap::new(), &HashSet::new())
}

/// Constructor loans are a different query from logical return identity. Async
/// callables use type-aware capture seeds; ordinary factories propagate them.
pub fn return_loan_params_seeded(
    mir: &Mir,
    captures: &HashMap<mir::BodyKey, BTreeSet<usize>>,
) -> ReturnAliasMap {
    return_aliases(mir, true, captures, &HashSet::new())
}

pub(crate) fn return_container_loans(mir: &Mir, pushes: &HashSet<String>) -> ReturnAliasMap {
    return_aliases(mir, true, &HashMap::new(), pushes)
}

fn return_aliases(
    mir: &Mir,
    aggregate_loans: bool,
    captures: &HashMap<mir::BodyKey, BTreeSet<usize>>,
    pushes: &HashSet<String>,
) -> ReturnAliasMap {
    let mut fns: HashMap<DefId, BTreeSet<usize>> = HashMap::new();
    let mut instances: HashMap<String, BTreeSet<usize>> = HashMap::new();
    let mut closures: HashMap<u32, ClosureRet> = HashMap::new();
    // Every queried callee must resolve even before its first contribution,
    // so `None` reliably means "no MIR body".
    for body in &mir.bodies {
        diag::cancel::checkpoint();
        fns.entry(body.owner).or_default();
        instances.entry(body.name.clone()).or_default();
        if let Some(id) = body.closure {
            closures.entry(id).or_default();
        }
    }
    let initial = ReturnAliasMap {
        fns,
        instances,
        closures,
        aggregate_loans,
        constructor_loans: !captures.is_empty(),
    };
    let verify = cfg!(test) || std::env::var_os("TN_VERIFY_SEMANTIC_CACHE").is_some();
    let reference = verify.then(|| solve_returns(mir, captures, pushes, initial.clone(), true));
    let solved = solve_returns(mir, captures, pushes, initial, false);
    if let Some(expected) = reference {
        assert_eq!(solved, expected);
    }
    solved
}

// Return flow is monotone. A change can only affect a caller reading the
// changed summary. Ordinary queries read owner unions, while constructor
// loans prefer the exact instance and fall back to the owner for externs.
fn solve_returns(
    mir: &Mir,
    captures: &HashMap<mir::BodyKey, BTreeSet<usize>>,
    pushes: &HashSet<String>,
    mut facts: ReturnAliasMap,
    full: bool,
) -> ReturnAliasMap {
    let mut owners: HashMap<DefId, Vec<usize>> = HashMap::new();
    let mut instances: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut indirect = Vec::new();
    if !full {
        for (index, b) in mir.bodies.iter().enumerate() {
            diag::cancel::checkpoint();
            let mut closure_call = false;
            for stmt in b.blocks.iter().flat_map(|bb| &bb.stmts) {
                match stmt {
                    mir::Stmt::Assign(_, Rvalue::Call { def, name, .. }) => {
                        if facts.constructor_loans && facts.instances.contains_key(name) {
                            instances.entry(name).or_default().push(index);
                        } else {
                            owners.entry(*def).or_default().push(index);
                        }
                    }
                    mir::Stmt::Assign(_, Rvalue::CallClosure { .. }) => closure_call = true,
                    _ => {}
                }
            }
            if closure_call {
                indirect.push(index);
            }
        }
    }
    let mut pending = vec![true; mir.bodies.len()];
    let mut updates = Vec::new();
    loop {
        diag::cancel::checkpoint();
        // Read a consistent round without cloning all the maps and sets.
        for (index, active) in pending.iter_mut().enumerate() {
            if !std::mem::take(active) {
                continue;
            }
            diag::cancel::checkpoint();
            let body = &mir.bodies[index];
            let (params, ret) = if let Some(seed) = captures.get(&body.key) {
                (
                    seed.clone(),
                    ClosureRet {
                        params: seed.clone(),
                        returns_capture: true,
                    },
                )
            } else {
                body_return_alias(body, &facts, pushes)
            };
            updates.push((index, params, ret));
        }
        let mut changed = false;
        let mut closures_changed = false;
        for (index, params, ret) in updates.drain(..) {
            let body = &mir.bodies[index];
            if union_set(facts.instances.get_mut(&body.name).unwrap(), &params) {
                changed = true;
                for &i in instances.get(body.name.as_str()).into_iter().flatten() {
                    pending[i] = true;
                }
            }
            if union_set(facts.fns.get_mut(&body.owner).unwrap(), &params) {
                changed = true;
                for &i in owners.get(&body.owner).into_iter().flatten() {
                    pending[i] = true;
                }
            }
            if let Some(id) = body.closure {
                let entry = facts.closures.get_mut(&id).unwrap();
                closures_changed |= union_set(&mut entry.params, &ret.params);
                closures_changed |= !entry.returns_capture && ret.returns_capture;
                entry.returns_capture |= ret.returns_capture;
            }
        }
        if !(changed || closures_changed) {
            break;
        }
        if full {
            pending.fill(true);
        } else if closures_changed {
            // An indirect call can resolve to more than one lifted closure.
            for &i in &indirect {
                pending[i] = true;
            }
        }
    }
    facts
}

fn union_set(into: &mut BTreeSet<usize>, more: &BTreeSet<usize>) -> bool {
    let before = into.len();
    into.extend(more.iter().copied());
    into.len() != before
}

/// The return-alias facts of one body against the current snapshot: the
/// parameter indices that may reach a `Return`, plus whether the body's own
/// environment may flow back (only observable for closure bodies).
fn body_return_alias(
    body: &MirBody,
    snapshot: &ReturnAliasMap,
    pushes: &HashSet<String>,
) -> (BTreeSet<usize>, ClosureRet) {
    let mut defs: HashMap<LocalId, Vec<&Rvalue>> = HashMap::new();
    for block in &body.blocks {
        diag::cancel::checkpoint();
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            if let mir::Stmt::Assign(dst, rvalue) = stmt {
                defs.entry(*dst).or_default().push(rvalue);
            }
        }
    }
    // Field/element writes can replace the borrowed component of a wrapper
    // before it is returned; keep every possible source conservatively.
    let stored: Vec<(LocalId, Rvalue)> = body
        .blocks
        .iter()
        .flat_map(|b| &b.stmts)
        .filter_map(|stmt| match stmt {
            mir::Stmt::StoreField { base, value, .. }
            | mir::Stmt::StoreTupleField { base, value, .. } => {
                Some((*base, Rvalue::Use(value.clone())))
            }
            mir::Stmt::Assign(_, Rvalue::Call { name, args, .. }) if pushes.contains(name) => {
                Some((
                    operand_local(args.first()?)?,
                    Rvalue::Use(args.get(1)?.clone()),
                ))
            }
            mir::Stmt::Assign(_, Rvalue::IndexSet { base, value, .. }) => {
                operand_local(base).map(|b| (b, Rvalue::Use(value.clone())))
            }
            _ => None,
        })
        .collect();
    if snapshot.aggregate_loans {
        for (base, value) in &stored {
            defs.entry(*base).or_default().push(value);
        }
    }
    let all_params: BTreeSet<usize> = (0..body.arg_count).collect();
    let mut params = BTreeSet::new();
    let mut returns_capture = false;
    // Locals already on the resolution stack: re-entry is a self-justifying
    // cycle with no external source, so it contributes nothing (the least
    // fixpoint). The outer whole-program loop re-derives from grown seeds.
    let mut visiting: HashSet<LocalId> = HashSet::new();
    for block in &body.blocks {
        diag::cancel::checkpoint();
        if let Terminator::Return(Some(op)) = &block.term {
            if let Some(local) = operand_local(op) {
                let (mut found, env) =
                    local_alias(body, &defs, &all_params, snapshot, local, &mut visiting);
                params.append(&mut found);
                returns_capture |= env;
            }
        }
    }
    (
        params.clone(),
        ClosureRet {
            params,
            returns_capture,
        },
    )
}

/// The parameter indices whose value `local` may carry, plus whether the
/// closure environment may flow here (via `EnvLoad`/`EnvAddr`).
#[allow(clippy::too_many_arguments)]
fn local_alias(
    body: &MirBody,
    defs: &HashMap<LocalId, Vec<&Rvalue>>,
    all_params: &BTreeSet<usize>,
    snapshot: &ReturnAliasMap,
    local: LocalId,
    visiting: &mut HashSet<LocalId>,
) -> (BTreeSet<usize>, bool) {
    let mut out = if (local as usize) < body.arg_count {
        BTreeSet::from([local as usize])
    } else {
        BTreeSet::new()
    };
    if !visiting.insert(local) {
        return (out, false);
    }
    let mut env = false;
    let Some(rvalues) = defs.get(&local) else {
        visiting.remove(&local);
        return (out, env);
    };
    for rvalue in rvalues {
        let (mut found, flowed) = rvalue_alias(body, defs, all_params, snapshot, rvalue, visiting);
        out.append(&mut found);
        env |= flowed;
    }
    visiting.remove(&local);
    (out, env)
}

/// The return-alias transfer function for one defining rvalue: transparent
/// projections and copies recurse to their source, fresh constructors and
/// pure computations contribute nothing, calls forward through the callee,
/// and environment reads report environment flow. The catch-all is every
/// parameter, matching the historical coarse rule.
fn rvalue_alias(
    body: &MirBody,
    defs: &HashMap<LocalId, Vec<&Rvalue>>,
    all_params: &BTreeSet<usize>,
    snapshot: &ReturnAliasMap,
    rvalue: &Rvalue,
    visiting: &mut HashSet<LocalId>,
) -> (BTreeSet<usize>, bool) {
    let mut recurse_opt = |op: &Operand| match operand_local(op) {
        Some(local) => local_alias(body, defs, all_params, snapshot, local, visiting),
        None => (BTreeSet::new(), false),
    };
    match rvalue {
        // Transparent: the result is (part of) the source value.
        Rvalue::Use(op)
        | Rvalue::Field(op, _, _)
        | Rvalue::TupleField { value: op, .. }
        | Rvalue::Payload { value: op, .. }
        | Rvalue::ReadElement { value: op, .. }
        | Rvalue::AccessRef { base: op, .. }
        | Rvalue::InterfaceData { value: op, .. }
        | Rvalue::Relocate { value: op, .. } => recurse_opt(op),
        Rvalue::MoveField { base: op, .. }
        | Rvalue::MovePayload { base: op, .. }
        | Rvalue::AccessIndexRef { base: op, .. }
        | Rvalue::SliceTail { base: op, .. }
        | Rvalue::SliceRange { base: op, .. } => recurse_opt(op),
        Rvalue::Index(base, _, _) => recurse_opt(base),
        Rvalue::ColumnPush { base, .. } => recurse_opt(base),
        // A fresh wrapper can still carry a parameter's loan (A41-14).
        // Ownership-vs-view is decided by the consumers, not construction alone.
        Rvalue::StructCtor { .. }
        | Rvalue::InterfaceCtor { .. }
        | Rvalue::ArrayCtor { .. }
        | Rvalue::TupleCtor { .. }
        | Rvalue::EnumCtor { .. }
        | Rvalue::MaybeCtor { .. }
        | Rvalue::ResultCtor { .. }
        | Rvalue::ClosureCtor { .. } => {
            if !snapshot.aggregate_loans {
                return (BTreeSet::new(), false);
            }
            let mut out = BTreeSet::new();
            let mut env = false;
            for operand in mir::walk::rvalue_operands(rvalue) {
                let (found, captured) = recurse_opt(operand);
                out.extend(found);
                env |= captured;
            }
            (out, env)
        }
        // Pure computations do not carry a loan.
        Rvalue::VectorCtor { .. }
        | Rvalue::MatrixCtor { .. }
        | Rvalue::Format(..)
        | Rvalue::Range { .. }
        | Rvalue::Convert { .. }
        | Rvalue::IntWrap { .. }
        | Rvalue::FloatToInt { .. }
        | Rvalue::FloatResize { .. }
        | Rvalue::IntToFloat { .. }
        | Rvalue::Print(..)
        | Rvalue::Len(..)
        | Rvalue::Is { .. }
        | Rvalue::HasVariant { .. }
        | Rvalue::Binary(..)
        | Rvalue::Unary(..)
        | Rvalue::Saturating { .. }
        | Rvalue::Wrapping { .. }
        | Rvalue::MathUnary { .. }
        | Rvalue::MathBinary { .. }
        | Rvalue::SimdCompare { .. }
        | Rvalue::SimdSelect { .. }
        | Rvalue::SimdReduce { .. }
        | Rvalue::MaskTest { .. }
        | Rvalue::VectorBinOp { .. }
        | Rvalue::VectorSwizzle { .. }
        | Rvalue::VectorReduceAdd { .. }
        | Rvalue::FloatSqrt { .. }
        | Rvalue::TypeIdOf { .. }
        | Rvalue::TypeMeta { .. }
        | Rvalue::TypeInfo { .. }
        | Rvalue::Reflection { .. }
        | Rvalue::LayoutOf { .. }
        | Rvalue::ColumnAlloc { .. }
        | Rvalue::AddressOf(..)
        | Rvalue::PlaceAddr { .. }
        | Rvalue::StorageAddr { .. }
        | Rvalue::FnAddr { .. }
        | Rvalue::PtrToInt { .. }
        | Rvalue::IndexAddr { .. }
        | Rvalue::IndexSet { .. }
        | Rvalue::SimdStore { .. }
        | Rvalue::Scatter { .. }
        | Rvalue::PtrWrite { .. }
        | Rvalue::RawWrite { .. }
        | Rvalue::Atomic { .. }
        | Rvalue::Nop => (BTreeSet::new(), false),
        // Environment reads: the closure's own captures, not parameters.
        Rvalue::EnvLoad { .. } | Rvalue::EnvAddr { .. } | Rvalue::CaptureTake { .. } => {
            (BTreeSet::new(), true)
        }
        // Direct call: forward through the callee's flowing parameters. An
        // unknown callee may return any of its parameters, so every argument
        // source is live.
        Rvalue::Call {
            def, name, args, ..
        } => {
            let mut out = BTreeSet::new();
            let mut env = false;
            match if snapshot.constructor_loans {
                snapshot.for_call(name, *def)
            } else {
                snapshot.for_def(*def)
            } {
                Some(forwarded) => {
                    let forwarded: Vec<usize> = forwarded.iter().copied().collect();
                    for index in forwarded {
                        if let Some(arg) = args.get(index) {
                            let (mut found, flowed) = recurse_opt(arg);
                            out.append(&mut found);
                            env |= flowed;
                        }
                    }
                }
                None => {
                    for arg in args {
                        let (mut found, flowed) = recurse_opt(arg);
                        out.append(&mut found);
                        env |= flowed;
                    }
                }
            }
            (out, env)
        }
        // Indirect call: forward through the resolved targets' flowing
        // explicit parameters, plus their captures when a capture may flow
        // back. Unresolvable targets keep the coarse fallback.
        Rvalue::CallClosure { callee, args, .. } => match closure_call_targets(body, callee) {
            Some(targets) => {
                let mut out = BTreeSet::new();
                let mut env = false;
                for target in &targets {
                    match snapshot.closure_ret(target.id) {
                        Some(ret) => {
                            let forwarded: Vec<usize> = ret.params.iter().copied().collect();
                            for index in forwarded {
                                if let Some(arg) = args.get(index) {
                                    let (mut found, flowed) = recurse_opt(arg);
                                    out.append(&mut found);
                                    env |= flowed;
                                }
                            }
                            if ret.returns_capture {
                                for local in target.captures.iter().flatten() {
                                    let (mut found, flowed) = recurse_opt(&Operand::Copy(*local));
                                    out.append(&mut found);
                                    env |= flowed;
                                }
                            }
                        }
                        None => {
                            for arg in args {
                                let (mut found, flowed) = recurse_opt(arg);
                                out.append(&mut found);
                                env |= flowed;
                            }
                            for local in target.captures.iter().flatten() {
                                let (mut found, flowed) = recurse_opt(&Operand::Copy(*local));
                                out.append(&mut found);
                                env |= flowed;
                            }
                        }
                    }
                }
                (out, env)
            }
            None => (all_params.clone(), false),
        },
        // Every other side-effecting or opaque node (memory loads, dynamic
        // dispatch, raw-pointer derivations, parallel runtime nodes) keeps
        // the historical coarse answer: every parameter.
        _ => (all_params.clone(), false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Phase 23 closure-target union + call-return alias tests. Source-level
    // cases run the real frontend (mirroring `alias::tests::analyze_source`);
    // shape-level cases build minimal MIR directly for definition patterns
    // the surface syntax cannot spell (reassignment unions).

    fn analyze_text(text: &str) -> (mir::Mir, resolve::ResolveResult) {
        let mut sm = span::SourceMap::new();
        let src = sm.add("t.tn", text);
        let parsed = parser::parse(&sm, src);
        assert!(parsed.errors.is_empty(), "parse: {:?}", parsed.errors);
        let resolved = resolve::resolve(&parsed.ast, src);
        assert!(resolved.errors.is_empty(), "resolve: {:?}", resolved.errors);
        let mut checked = ty::check(&parsed.ast, &resolved.defs, &resolved.res);
        assert!(checked.errors.is_empty(), "typeck: {:?}", checked.errors);
        let hir = hir::lower(&parsed.ast, &checked, &resolved.defs, &resolved.res).into_hir();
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
            false,
        );
        assert!(mir.errors.is_empty(), "mir: {:?}", mir.errors);
        (mir.mir, resolved)
    }

    fn fn_def(defs: &resolve::DefTable, name: &str) -> resolve::DefId {
        defs.iter()
            .find(|d| d.name.as_ref() == name && matches!(d.kind, resolve::DefKind::Fn))
            .expect("function def")
            .id
    }

    fn lone_closure_id(mir: &mir::Mir) -> u32 {
        let mut ids: Vec<u32> = mir.bodies.iter().filter_map(|b| b.closure).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 1, "expected one closure, got {ids:?}");
        ids[0]
    }

    fn test_body(stmts: Vec<mir::Stmt>, arg_count: usize) -> mir::MirBody {
        mir::MirBody {
            return_access: None,
            async_task: None,
            owner: resolve::DefId(1),
            key: mir::BodyKey {
                path: "t.tn::f".to_string(),
                substs_fp: 0,
            },
            name: "tn_f1".to_string(),
            closure: None,
            capture_tys: Vec::new(),
            has_env: false,
            ret: ty::TyId(0),
            arg_count,
            locals: Vec::new(),
            access: Vec::new(),
            blocks: vec![mir::BasicBlock {
                stmts,
                term: mir::Terminator::Return(None),
            }],
            entry: 0,
            read_spans: Default::default(),
        }
    }

    fn ctor(id: u32) -> mir::Rvalue {
        mir::Rvalue::ClosureCtor {
            id,
            captures: Vec::new(),
            ty: ty::TyId(0),
        }
    }

    #[test]
    fn direct_construction_resolves_one_target() {
        let body = test_body(
            vec![
                mir::Stmt::Assign(1, ctor(7)),
                mir::Stmt::Assign(
                    2,
                    mir::Rvalue::CallClosure {
                        callee: mir::Operand::Copy(1),
                        args: Vec::new(),
                        ty: ty::TyId(0),
                    },
                ),
            ],
            0,
        );
        assert_eq!(
            closure_call_targets(&body, &mir::Operand::Copy(1)),
            Some(vec![ClosureTarget {
                id: 7,
                captures: Vec::new(),
            }])
        );
    }

    #[test]
    fn copy_chain_resolves_through() {
        let body = test_body(
            vec![
                mir::Stmt::Assign(1, ctor(3)),
                mir::Stmt::Assign(2, mir::Rvalue::Use(mir::Operand::Move(1))),
            ],
            0,
        );
        let targets = closure_call_targets(&body, &mir::Operand::Copy(2));
        assert!(targets.is_some_and(|t| t.iter().any(|c| c.id == 3)));
    }

    #[test]
    fn parameter_callee_is_unknown() {
        let body = test_body(Vec::new(), 1);
        assert_eq!(closure_call_targets(&body, &mir::Operand::Copy(0)), None);
    }

    #[test]
    fn non_closure_definition_is_unknown() {
        let zero = span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0));
        let body = test_body(
            vec![mir::Stmt::Assign(
                1,
                mir::Rvalue::Call {
                    output_access: None,
                    def: resolve::DefId(9),
                    name: "tn_f9".to_string(),
                    args: Vec::new(),
                    ty: ty::TyId(0),
                    span: zero,
                },
            )],
            0,
        );
        assert_eq!(closure_call_targets(&body, &mir::Operand::Copy(1)), None);
    }

    #[test]
    fn reassignment_unions_every_construction() {
        let body = test_body(
            vec![mir::Stmt::Assign(1, ctor(4)), mir::Stmt::Assign(1, ctor(9))],
            0,
        );
        let targets = closure_call_targets(&body, &mir::Operand::Copy(1)).expect("union");
        let ids: Vec<u32> = targets.iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![4, 9]);
    }

    #[test]
    fn by_ref_env_access_marks_the_closure() {
        let mut borrowing = test_body(
            vec![mir::Stmt::StoreEnv {
                index: 0,
                by_ref: true,
                value: mir::Operand::Copy(0),
            }],
            1,
        );
        borrowing.closure = Some(2);
        let clean = test_body(
            vec![mir::Stmt::StoreEnv {
                index: 0,
                by_ref: false,
                value: mir::Operand::Copy(0),
            }],
            1,
        );
        let mut clean = clean;
        clean.closure = Some(5);
        let mir = mir::Mir {
            bodies: vec![borrowing, clean],
            destructor_glue: Default::default(),
            generation: 0,
            instance_names: Default::default(),
        };
        assert_eq!(
            closure_borrows_env(&mir),
            BTreeSet::from([2]),
            "only the by-ref environment write bails out"
        );
    }

    #[test]
    fn return_dependencies_follow_instances_and_owner_fallback() {
        fn function(name: &str, owner: u32, result: LocalId) -> MirBody {
            let mut body = test_body(vec![], 2);
            body.name = name.into();
            body.key.path = name.into();
            body.owner = DefId(owner);
            body.blocks[0].term = Terminator::Return(Some(mir::Operand::Copy(result)));
            body
        }
        fn caller(name: &str, owner: u32, target: &str, def: u32) -> MirBody {
            let mut body = function(name, owner, 2);
            body.blocks[0].stmts.push(mir::Stmt::Assign(
                2,
                Rvalue::Call {
                    output_access: None,
                    def: DefId(def),
                    name: target.into(),
                    args: vec![mir::Operand::Copy(0), mir::Operand::Copy(1)],
                    ty: ty::TyId(0),
                    span: span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0)),
                },
            ));
            body
        }
        let first = function("first", 1, 0);
        let seeds = HashMap::from([(first.key.clone(), BTreeSet::from([0]))]);
        let mir = Mir {
            bodies: vec![
                caller("outer", 3, "inner", 2),
                caller("inner", 2, "first", 1),
                caller("fallback", 4, "unknown", 1),
                first,
                function("second", 1, 1),
            ],
            destructor_glue: Default::default(),
            generation: 0,
            instance_names: Default::default(),
        };
        let loans = return_loan_params_seeded(&mir, &seeds);
        assert_eq!(loans.for_def(DefId(3)), Some(&BTreeSet::from([0])));
        assert_eq!(loans.for_def(DefId(4)), Some(&BTreeSet::from([0, 1])));
        assert_eq!(
            return_alias_params(&mir).for_def(DefId(3)),
            Some(&BTreeSet::from([0, 1]))
        );
    }

    #[test]
    fn return_alias_unknown_def_is_none() {
        let (mir, _resolved) = analyze_text(
            "function first(a: i32, b: i32): i32 { return a; }\n\
             function mk(): i32 { return 1; }\n",
        );
        let map = return_alias_params(&mir);
        assert_eq!(
            map.for_def(resolve::DefId(9999)),
            None,
            "a def with no MIR body is unknown"
        );
    }

    #[test]
    fn return_alias_sets_are_selective() {
        let (mir, resolved) = analyze_text(
            "class C { n: i32, }\n\
             function id(c: C): C { return c; }\n\
             function first(a: C, b: C): C { return a; }\n\
             function fresh(): C { return C(0); }\n\
             function fwd(x: C): C { return id(x); }\n\
             function main(): void { }\n",
        );
        let map = return_alias_params(&mir);
        let set_of = |name: &str| map.for_def(fn_def(&resolved.defs, name)).cloned().unwrap();
        assert_eq!(set_of("id"), BTreeSet::from([0]));
        assert_eq!(set_of("first"), BTreeSet::from([0]));
        assert_eq!(set_of("fresh"), BTreeSet::new());
        assert_eq!(set_of("fwd"), BTreeSet::from([0]), "forwarding propagates");
        assert_eq!(
            map.for_def(resolve::DefId(9999)),
            None,
            "a def with no body is unknown"
        );
    }

    #[test]
    fn return_alias_terminates_on_recursion() {
        // The recursive call contributes nothing until the base case seeds
        // the set; the fixpoint then grows it to stability (and terminates).
        let (mir, resolved) = analyze_text(
            "function count(n: i32): i32 {\n\
                 if (n == 0) {\n\
                     return n;\n\
                 }\n\
                 return count(n);\n\
             }\n\
             function main(): void { }\n",
        );
        let map = return_alias_params(&mir);
        assert_eq!(
            map.for_def(fn_def(&resolved.defs, "count"))
                .cloned()
                .unwrap(),
            BTreeSet::from([0])
        );
    }

    #[test]
    fn closure_through_param_is_the_coarse_fallback() {
        let (mir, resolved) = analyze_text(
            "function wrap(f: function(i32) -> i32, x: i32): i32 { return f(x); }\n\
             function main(): void { }\n",
        );
        let map = return_alias_params(&mir);
        assert_eq!(
            map.for_def(fn_def(&resolved.defs, "wrap"))
                .cloned()
                .unwrap(),
            BTreeSet::from([0, 1]),
            "an unresolvable closure target keeps every parameter"
        );
    }

    #[test]
    fn closure_return_facts_cover_params_and_captures() {
        let (mir, _resolved) = analyze_text(
            "function main(): void {\n\
                 let k = 1;\n\
                 let a = (x: i32) => { return x; };\n\
                 print(a(k));\n\
             }\n",
        );
        let map = return_alias_params(&mir);
        let ret = map
            .closure_ret(lone_closure_id(&mir))
            .expect("closure facts");
        assert_eq!(ret.params, BTreeSet::from([0]));
        assert!(!ret.returns_capture);
    }
}
