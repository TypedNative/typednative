//! Canonical declaration contracts for concrete suspension/I/O inference.
pub(crate) mod concurrent_map;

use crate::mir_effects::{
    Boundary, CallableEffects, Contracts, DynamicContract, Effects, Site, ValueFacts,
};
use mir::{Mir, Operand, Rvalue, Stmt};
use resolve::DefId;
use std::collections::{HashMap, HashSet};
use ty::{CheckResult, EffectCeiling, EffectSet};

fn effects(value: EffectSet) -> Effects {
    Effects {
        may_suspend: value.may_suspend,
        opaque_io: value.opaque_io,
    }
}
fn callable(value: EffectCeiling) -> CallableEffects {
    CallableEffects {
        call: effects(value.call),
        latent: effects(value.latent),
    }
}
fn intersect(a: CallableEffects, b: CallableEffects) -> CallableEffects {
    let both = |a: Effects, b: Effects| Effects {
        may_suspend: a.may_suspend && b.may_suspend,
        opaque_io: a.opaque_io && b.opaque_io,
    };
    CallableEffects {
        call: both(a.call, b.call),
        latent: both(a.latent, b.latent),
    }
}
fn operand_ty(body: &mir::MirBody, op: &Operand) -> ty::TyId {
    match op {
        Operand::Copy(l) | Operand::Move(l) => body.locals[*l as usize].ty,
        Operand::Const(_, ty) => *ty,
    }
}
fn add_ceiling(
    ceilings: &mut HashMap<mir::BodyKey, CallableEffects>,
    body: &mir::MirBody,
    ceiling: CallableEffects,
) {
    ceilings
        .entry(body.key.clone())
        .and_modify(|old| *old = intersect(*old, ceiling))
        .or_insert(ceiling);
}

/// Build after the final ownership/drop rewrite: Site indices refer to this MIR.
pub fn build(mir: &Mir, checked: &CheckResult) -> Contracts {
    build_inner(mir, checked, None)
}

/// Only the alias graph depends solely on unchanged post-drop MIR. Recheck
/// task types and declaration ceilings against this revision's type tables.
pub fn build_cached(
    mir: &Mir,
    checked: &CheckResult,
    valid: &HashSet<String>,
    cache: &crate::mir_effects::EffectCache,
) -> Contracts {
    build_inner(mir, checked, Some((valid, cache)))
}

type Previous<'a> = Option<(&'a HashSet<String>, &'a crate::mir_effects::EffectCache)>;
fn build_inner(mir: &Mir, checked: &CheckResult, previous: Previous<'_>) -> Contracts {
    let tables = &checked.tables;
    let cx = &checked.cx;
    let mut contracts = Contracts::default();
    let mut map_types = HashMap::new();
    let declarations: HashMap<DefId, CallableEffects> = tables
        .effect_ceilings
        .iter()
        .map(|(def, value)| (*def, callable(*value)))
        .collect();
    for body in &mir.bodies {
        if let Some(ceiling) = declarations.get(&body.owner) {
            add_ceiling(&mut contracts.ceilings, body, *ceiling);
        }
        for (block, bb) in body.blocks.iter().enumerate() {
            for (statement, stmt) in bb.stmts.iter().enumerate() {
                let Stmt::Assign(_, rv) = stmt else {
                    continue;
                };
                if let Rvalue::Call {
                    def, name, args, ..
                } = rv
                {
                    if let (Some(&has_callback), Some(recv)) =
                        (tables.concurrent_map_ops.get(def), args.first())
                    {
                        let recv = cx.resolve(operand_ty(body, recv));
                        let hooks = map_types.entry(recv).or_insert_with(|| {
                            concurrent_map::resolve(mir, checked, recv, &mut contracts)
                        });
                        if let Some(mut hooks) = hooks.clone() {
                            hooks.has_callback = has_callback;
                            contracts.map_calls.insert(
                                Site {
                                    body: body.key.clone(),
                                    block: block as u32,
                                    statement: statement as u32,
                                },
                                hooks,
                            );
                        }
                    }
                    if let Some(ceiling) = declarations.get(def) {
                        contracts.external.insert(name.clone(), *ceiling);
                    }
                }
                let (recv, slot, interface) = match rv {
                    Rvalue::InterfaceCall { recv, slot, .. } => (recv, *slot, true),
                    Rvalue::VirtualCall { recv, slot, .. } => (recv, *slot, false),
                    _ => continue,
                };
                let recv_ty = operand_ty(body, recv);
                let Some(decl) =
                    ty::tables::dynamic_method_def(cx, tables, recv_ty, slot, interface)
                else {
                    continue;
                };
                let ceiling = declarations.get(&decl).copied().or_else(|| {
                    if interface {
                        return None;
                    }
                    let ty::TyKind::Class(class, _) = cx.kind(cx.resolve(recv_ty)) else {
                        return None;
                    };
                    let mut parent = tables.class_base.get(class).copied();
                    while let Some(base) = parent {
                        if let Some(ceiling) = tables
                            .vtable_entries
                            .get(&(base, slot))
                            .and_then(|def| declarations.get(def))
                        {
                            return Some(*ceiling);
                        }
                        parent = tables.class_base.get(&base).copied();
                    }
                    None
                });
                let Some(ceiling) = ceiling else {
                    continue;
                };
                let targets = crate::alias::dynamic_targets(cx, tables, recv_ty, slot, interface);
                let implementations = targets
                    .into_iter()
                    .flatten()
                    .flat_map(|def| mir.bodies.iter().filter(move |b| b.owner == def))
                    .map(|b| b.key.clone())
                    .collect();
                contracts.dynamic.insert(
                    Site {
                        body: body.key.clone(),
                        block: block as u32,
                        statement: statement as u32,
                    },
                    DynamicContract {
                        ceiling,
                        implementations,
                    },
                );
            }
        }
    }
    // A slot bounds every concrete implementation, including one never reached by
    // a dynamic call in this compilation. No DefId-wide inferred union is formed.
    for (&implementer, interfaces) in &tables.impls {
        for (interface, _) in interfaces {
            for iface in ty::interface_closure(tables, *interface) {
                let Some(info) = tables.interfaces.get(&iface) else {
                    continue;
                };
                for method in &info.methods {
                    let Some(ceiling) = declarations.get(&method.def).copied() else {
                        continue;
                    };
                    let target = ty::find_concrete_method_in(tables, implementer, &method.name)
                        .or_else(|| {
                            ty::tables::find_interface_default_in(tables, iface, &method.name)
                        });
                    if let Some(target) = target {
                        for body in mir.bodies.iter().filter(|b| b.owner == target) {
                            add_ceiling(&mut contracts.ceilings, body, ceiling);
                        }
                    }
                }
            }
        }
    }
    for (&(class, slot), &target) in &tables.vtable_entries {
        let mut parent = tables.class_base.get(&class).copied();
        while let Some(base) = parent {
            if let Some(ceiling) = tables
                .vtable_entries
                .get(&(base, slot))
                .and_then(|def| declarations.get(def))
            {
                for body in mir.bodies.iter().filter(|b| b.owner == target) {
                    add_ceiling(&mut contracts.ceilings, body, *ceiling);
                }
            }
            parent = tables.class_base.get(&base).copied();
        }
    }
    fill_boundaries(mir, checked, &mut contracts, previous);
    contracts
}

fn contains_task(checked: &CheckResult, ty: ty::TyId, seen: &mut HashSet<ty::TyId>) -> bool {
    let ty = checked.cx.resolve(ty);
    if ty::task_output(&checked.cx, &checked.tables, ty).is_some() {
        return true;
    }
    if !seen.insert(ty) {
        return true;
    }
    let yes = match checked.cx.kind(ty) {
        ty::TyKind::Struct(..) | ty::TyKind::Class(..) => {
            ty::type_fields_of(&checked.cx, &checked.tables, &checked.struct_instances, ty)
                .iter()
                .any(|(_, t)| contains_task(checked, *t, seen))
        }
        ty::TyKind::Enum(def, args) => {
            ty::enum_payload_tys(&checked.tables, &checked.cx, *def, &args)
                .iter()
                .flatten()
                .any(|t| contains_task(checked, *t, seen))
        }
        ty::TyKind::Tuple(ts) => ts.iter().any(|t| contains_task(checked, *t, seen)),
        ty::TyKind::Array(t, _)
        | ty::TyKind::Slice(t)
        | ty::TyKind::OwnedSlice(t)
        | ty::TyKind::Optional(t)
        | ty::TyKind::Pinned(t)
        | ty::TyKind::Ptr(t) => contains_task(checked, *t, seen),
        ty::TyKind::Result(a, b) => {
            contains_task(checked, *a, seen) || contains_task(checked, *b, seen)
        }
        ty::TyKind::Func(sig) => sig.abi == ty::FunctionAbi::Internal,
        ty::TyKind::Interface(..)
        | ty::TyKind::Param(_)
        | ty::TyKind::Awaited(_)
        | ty::TyKind::Infer(_)
        | ty::TyKind::Unknown
        | ty::TyKind::Error => true,
        _ => false,
    };
    seen.remove(&ty);
    yes
}

fn cleanup_type(
    mir: &Mir,
    checked: &CheckResult,
    ty: ty::TyId,
    seen: &mut HashSet<ty::TyId>,
    boundary: &mut Boundary,
) {
    let ty = checked.cx.resolve(ty);
    if !ty::needs_drop_of(&checked.cx, &checked.tables, &checked.struct_instances, ty) {
        return;
    }
    if !seen.insert(ty) {
        boundary.effects = boundary.effects.union(Effects::UNKNOWN);
        return;
    }
    if let Some(name) = mir.destructor_glue.get(&ty) {
        if let Some(body) = mir.bodies.iter().find(|b| &b.name == name) {
            boundary.callees.push(body.key.clone());
        } else {
            boundary.effects = boundary.effects.union(Effects::UNKNOWN);
        }
    }
    let mut nested = Vec::new();
    match checked.cx.kind(ty) {
        ty::TyKind::Struct(..) => nested.extend(
            ty::type_fields_of(&checked.cx, &checked.tables, &checked.struct_instances, ty)
                .into_iter()
                .map(|(_, t)| t),
        ),
        ty::TyKind::Enum(def, args) => nested.extend(
            ty::enum_payload_tys(&checked.tables, &checked.cx, *def, &args)
                .into_iter()
                .flatten(),
        ),
        ty::TyKind::Tuple(ts) => nested.extend(ts),
        ty::TyKind::Array(t, _)
        | ty::TyKind::OwnedSlice(t)
        | ty::TyKind::Optional(t)
        | ty::TyKind::Pinned(t) => nested.push(*t),
        ty::TyKind::Result(a, b) => nested.extend([*a, *b]),
        ty::TyKind::Func(sig) if sig.abi == ty::FunctionAbi::Internal => {
            boundary.effects = boundary.effects.union(Effects::UNKNOWN)
        }
        _ => {}
    }
    for ty in nested {
        cleanup_type(mir, checked, ty, seen, boundary);
    }
    seen.remove(&ty);
}
fn local(op: &Operand) -> Option<u32> {
    match op {
        Operand::Copy(l) | Operand::Move(l) => Some(*l),
        _ => None,
    }
}

// The arguments captured at a visible task-producing call. Unknown provenance
// keeps write havoc conservative; no dynamic target is guessed from its name.
fn task_arguments(body: &mir::MirBody, op: &Operand, seen: &mut HashSet<u32>) -> Option<Vec<u32>> {
    let Some(id) = local(op) else {
        return Some(Vec::new());
    };
    if !seen.insert(id) {
        return None;
    }
    let mut result = Vec::new();
    let mut found = false;
    for stmt in body.blocks.iter().flat_map(|b| &b.stmts) {
        let Stmt::Assign(dst, rv) = stmt else {
            continue;
        };
        if *dst != id {
            continue;
        }
        found = true;
        match rv {
            Rvalue::Use(op) => result.extend(task_arguments(body, op, seen)?),
            Rvalue::Call { args, .. } => result.extend(args.iter().filter_map(local)),
            Rvalue::CallClosure { callee, args, .. } => {
                result.extend(args.iter().filter_map(local));
                for target in crate::queries::closure_call_targets(body, callee)? {
                    result.extend(target.captures.into_iter().flatten());
                }
            }
            _ => return None,
        }
    }
    seen.remove(&id);
    found.then_some(result)
}

fn fill_boundaries(
    mir: &Mir,
    checked: &CheckResult,
    contracts: &mut Contracts,
    previous: Previous<'_>,
) {
    // Cache only complete, top-level answers. Recursive subqueries depend
    // on which types are already being visited.
    let mut tasks = HashMap::new();
    let mut has_task = |t| {
        *tasks
            .entry(t)
            .or_insert_with(|| contains_task(checked, t, &mut HashSet::new()))
    };
    let mut cleanups = HashMap::new();
    let mut add_cleanup = |t, b: &mut Boundary| {
        let facts = cleanups.entry(t).or_insert_with(|| {
            let mut result = Boundary::default();
            cleanup_type(mir, checked, t, &mut HashSet::new(), &mut result);
            result
        });
        b.effects = b.effects.union(facts.effects);
        b.callees.extend_from_slice(&facts.callees);
    };
    for body in &mir.bodies {
        diag::cancel::checkpoint();
        let cached = previous.and_then(|(valid, cache)| cache.aliases(body, valid));
        let mut aliases = cached
            .cloned()
            .unwrap_or_else(|| crate::mir_access::place_aliases(body));
        let mut transported = HashSet::new();
        for stmt in body.blocks.iter().flat_map(|b| &b.stmts) {
            if let Stmt::Assign(dst, Rvalue::AddressOf(op)) = stmt {
                if let Some(src) = local(op).filter(|_| cached.is_none()) {
                    aliases.entry(*dst).or_default().push(src);
                    aliases.entry(src).or_default().push(*dst);
                }
            }
            if let Stmt::Assign(dst, Rvalue::Call { name, .. }) = stmt {
                if contracts
                    .external
                    .get(name)
                    .is_some_and(|e| !e.latent.is_empty())
                {
                    transported.insert(*dst);
                }
            }
        }
        while !transported.is_empty() {
            let before = transported.len();
            for stmt in body.blocks.iter().flat_map(|b| &b.stmts) {
                if let Stmt::Assign(dst, rv) = stmt {
                    if mir::walk::rvalue_operands(rv)
                        .into_iter()
                        .filter_map(local)
                        .any(|l| transported.contains(&l))
                    {
                        transported.insert(*dst);
                    }
                }
            }
            if before == transported.len() {
                break;
            }
        }
        // A known synchronous closure with only task-free captures cannot
        // own an async frame. Its ordinary drop boundary below still includes
        // the destructors of every captured value. Keep unknown uses opaque.
        let task_free_callback = |local: u32| {
            matches!(
                checked
                    .cx
                    .kind(checked.cx.resolve(body.locals[local as usize].ty)),
                ty::TyKind::Func(_)
            ) && crate::queries::closure_call_targets(body, &Operand::Copy(local)).is_some_and(
                |targets| {
                    !targets.is_empty()
                        && targets.iter().all(|target| {
                            target.captures.iter().flatten().all(|id| {
                                !transported.contains(id)
                                    && !contains_task(
                                        checked,
                                        body.locals[*id as usize].ty,
                                        &mut HashSet::new(),
                                    )
                            })
                        })
                },
            )
        };
        contracts.values.insert(
            body.key.clone(),
            ValueFacts {
                non_task_locals: body
                    .locals
                    .iter()
                    .filter(|l| !transported.contains(&l.id) && !has_task(l.ty))
                    .map(|l| l.id)
                    .collect(),
                task_locals: body
                    .locals
                    .iter()
                    .filter(|l| {
                        transported.contains(&l.id) || (has_task(l.ty) && !task_free_callback(l.id))
                    })
                    .map(|l| l.id)
                    .collect(),
                non_task_return: !has_task(body.ret),
                aliases,
            },
        );
        if body.async_task.is_some() {
            let mut cleanup = Boundary {
                task_writes: Some(Vec::new()),
                ..Boundary::default()
            };
            let borrowed = body
                .async_task
                .and_then(|task| ty::task_output_info(&checked.cx, &checked.tables, task))
                .is_some_and(|output| {
                    matches!(output.access, Some(ast::Access::Read | ast::Access::Write))
                });
            if !borrowed {
                add_cleanup(body.ret, &mut cleanup);
            }
            contracts.task_cleanup.insert(body.key.clone(), cleanup);
        }
        let mut scope_writes = Some(Vec::new());
        for (block, bb) in body.blocks.iter().enumerate() {
            for (statement, stmt) in bb.stmts.iter().enumerate() {
                if let Stmt::DropIfFlag { flag, .. } = stmt {
                    let known_false = bb.stmts[..statement]
                        .iter()
                        .rev()
                        .find_map(|s| match s {
                            Stmt::Assign(dst, rv) if dst == flag => Some(matches!(
                                rv,
                                Rvalue::Use(Operand::Const(hir::Const::Bool(false), _))
                            )),
                            _ => None,
                        })
                        .unwrap_or(false);
                    if known_false {
                        contracts.inactive_drops.insert(Site {
                            body: body.key.clone(),
                            block: block as u32,
                            statement: statement as u32,
                        });
                    }
                }
                let mut boundary = Boundary {
                    task_writes: Some(Vec::new()),
                    ..Boundary::default()
                };
                match stmt {
                    Stmt::Assign(_, Rvalue::Call { def, args, .. }) => {
                        if !checked.tables.async_outputs.contains_key(def) {
                            boundary.task_writes = Some(args.iter().filter_map(local).collect());
                        }
                    }
                    Stmt::Assign(_, Rvalue::CallClosure { callee, args, .. }) => {
                        boundary.task_writes = crate::queries::closure_call_targets(body, callee)
                            .map(|targets| {
                                targets
                                    .into_iter()
                                    .flat_map(|t| t.captures.into_iter().flatten())
                                    .chain(args.iter().filter_map(local))
                                    .collect()
                            });
                    }
                    Stmt::Assign(
                        _,
                        Rvalue::InterfaceCall { recv, args, .. }
                        | Rvalue::VirtualCall { recv, args, .. },
                    ) => {
                        boundary.task_writes = Some(
                            std::iter::once(recv)
                                .chain(args)
                                .filter_map(local)
                                .collect(),
                        )
                    }
                    Stmt::Assign(
                        _,
                        Rvalue::AsyncRun { task, .. }
                        | Rvalue::AsyncTake { task, .. }
                        | Rvalue::AsyncPoll { task },
                    )
                    | Stmt::AsyncSpawn(task) => {
                        boundary.task_writes = task_arguments(body, task, &mut HashSet::new());
                        if matches!(stmt, Stmt::AsyncSpawn(_)) {
                            match (&mut scope_writes, &boundary.task_writes) {
                                (Some(all), Some(writes)) => all.extend(writes),
                                _ => scope_writes = None,
                            }
                        }
                    }
                    Stmt::Assign(_, Rvalue::IndexSet { base, .. }) => {
                        boundary.task_writes = Some(local(base).into_iter().collect())
                    }
                    Stmt::Assign(_, Rvalue::PtrWrite { value, .. }) => {
                        boundary.task_writes = Some(local(value).into_iter().collect())
                    }
                    Stmt::Assign(_, Rvalue::RawWrite { addr, .. }) => {
                        boundary.task_writes = Some(local(addr).into_iter().collect())
                    }
                    Stmt::AsyncScopeExit(_) => boundary.task_writes = scope_writes.clone(),
                    Stmt::Drop(l) | Stmt::DropOld(l) | Stmt::DropIfFlag { local: l, .. } => {
                        let ty = body.locals[*l as usize].ty;
                        if ty::task_output(&checked.cx, &checked.tables, ty).is_none() {
                            if let ty::TyKind::Func(_) = checked.cx.kind(checked.cx.resolve(ty)) {
                                if let Some(targets) =
                                    crate::queries::closure_call_targets(body, &Operand::Copy(*l))
                                {
                                    for target in targets {
                                        if let Some(closure) =
                                            mir.bodies.iter().find(|b| b.closure == Some(target.id))
                                        {
                                            for &capture in &closure.capture_tys {
                                                add_cleanup(capture, &mut boundary);
                                            }
                                        }
                                    }
                                } else {
                                    boundary.effects = Effects::UNKNOWN;
                                }
                            } else {
                                add_cleanup(ty, &mut boundary);
                            }
                        }
                    }
                    _ => {}
                }
                // A pure non-executing statement cannot trigger cleanup or
                // unknown writes. Preserve explicit proofs at every call and drop.
                if previous.is_some()
                    && !crate::mir_effects::needs_boundary(stmt)
                    && boundary.task_writes.as_ref().is_some_and(Vec::is_empty)
                    && boundary.effects.is_empty()
                    && boundary.callees.is_empty()
                {
                    continue;
                }
                contracts.boundaries.insert(
                    Site {
                        body: body.key.clone(),
                        block: block as u32,
                        statement: statement as u32,
                    },
                    boundary,
                );
            }
            if previous.is_some() {
                continue;
            }
            contracts.boundaries.insert(
                Site {
                    body: body.key.clone(),
                    block: block as u32,
                    statement: bb.stmts.len() as u32,
                },
                Boundary {
                    task_writes: Some(Vec::new()),
                    ..Boundary::default()
                },
            );
        }
    }
    for name in contracts.external.keys() {
        contracts.external_cleanup.insert(
            name.clone(),
            Boundary {
                task_writes: Some(Vec::new()),
                ..Boundary::default()
            },
        );
    }
}
