//! Must-proven zero/one calls; never a vector-width or profitability threshold.
use super::*;

#[derive(Clone, Debug)]
pub struct CallPoint {
    pub caller: mir::BodyKey,
    pub block: BlockId,
    pub statement: usize,
}

fn bounded_kernel(body: &MirBody, cx: &ty::TyCtx, helpers: &helpers::Pointwise) -> bool {
    body.locals.len() <= 32
        && body.blocks.len() <= 16
        && body.blocks.iter().map(|b| b.stmts.len()).sum::<usize>() <= 128
        && matches!(cx.kind(cx.resolve(body.ret)), ty::TyKind::Unit)
        && analyze_body(body).len() == 1
        && body.locals.iter().all(|l| {
            l.storage.is_none()
                && matches!(
                    cx.kind(cx.resolve(l.ty)),
                    ty::TyKind::Float(_)
                        | ty::TyKind::Uint(ty::UintTy::Usize)
                        | ty::TyKind::Bool
                        | ty::TyKind::Unit
                        | ty::TyKind::Slice(_)
                )
        })
        && body.blocks.iter().flat_map(|b| &b.stmts).all(|s| {
            if let Stmt::Assign(_, rv @ Rvalue::Call { .. }) = s {
                return helpers.accepts(body, rv, cx);
            }

            matches!(
                s,
                Stmt::Assign(
                    _,
                    Rvalue::Use(_)
                        | Rvalue::Binary(..)
                        | Rvalue::Index(..)
                        | Rvalue::IndexSet { .. }
                ) | Stmt::Loc(..)
                    | Stmt::Nop
                    | Stmt::ReadAccess(..)
                    | Stmt::WriteAccess(..)
                    | Stmt::EndAccess(_)
                    | Stmt::ScopeEnd(_)
                    | Stmt::ResolveStorage(_, mir::StorageKind::StackLocal)
            )
        })
}

type Functions<'a> = HashMap<(resolve::DefId, &'a str), &'a MirBody>;

fn direct_scalars(callees: &Functions<'_>, body: &MirBody, cx: &ty::TyCtx) -> HashSet<LocalId> {
    let mut excluded: HashSet<_> = body
        .access
        .iter()
        .filter(|a| !a.loan_only)
        .map(|a| a.local)
        .collect();
    for stmt in body.blocks.iter().flat_map(|b| &b.stmts) {
        match stmt {
            Stmt::Assign(
                _,
                Rvalue::Call {
                    def, name, args, ..
                },
            ) => {
                let callee = callees.get(&(*def, name.as_str())).copied();
                for (i, op) in args.iter().enumerate() {
                    if callee
                        .and_then(|b| b.locals.get(i))
                        .is_none_or(|l| l.access == hir::HirAccess::Write)
                    {
                        if let Operand::Copy(l) | Operand::Move(l) = op {
                            excluded.insert(*l);
                        }
                    }
                }
            }
            Stmt::ResolveStorage(l, kind) if *kind != mir::StorageKind::StackLocal => {
                excluded.insert(*l);
            }
            Stmt::Assign(dst, rv)
                if matches!(
                    rv,
                    Rvalue::CallClosure { .. }
                        | Rvalue::VirtualCall { .. }
                        | Rvalue::InterfaceCall { .. }
                        | Rvalue::PlaceFromPtr { .. }
                        | Rvalue::AccessRef { .. }
                        | Rvalue::AccessIndexRef { .. }
                        | Rvalue::EnvLoad { .. }
                        | Rvalue::EnvAddr { .. }
                        | Rvalue::GlobalAddr { .. }
                        | Rvalue::AddressOf(_)
                        | Rvalue::PlaceAddr { .. }
                        | Rvalue::StorageAddr { .. }
                        | Rvalue::IndexAddr { .. }
                        | Rvalue::Pin { .. }
                        | Rvalue::ClosureCtor { .. }
                ) =>
            {
                excluded.insert(*dst);
                for o in mir::walk::rvalue_operands(rv) {
                    if let Operand::Copy(l) | Operand::Move(l) = o {
                        excluded.insert(*l);
                    }
                }
            }
            _ => {}
        }
    }
    body.locals
        .iter()
        .filter(|l| {
            !excluded.contains(&l.id)
                && l.storage.is_none()
                && !((l.id as usize) < body.arg_count && l.access == hir::HirAccess::Write)
                && matches!(
                    cx.kind(cx.resolve(l.ty)),
                    ty::TyKind::Uint(ty::UintTy::Usize) | ty::TyKind::Bool
                )
        })
        .map(|l| l.id)
        .collect()
}

fn number(op: &Operand, cx: &ty::TyCtx) -> Option<i64> {
    match op {
        Operand::Const(hir::Const::Int(n), t)
            if matches!(cx.kind(cx.resolve(*t)), ty::TyKind::Uint(ty::UintTy::Usize)) =>
        {
            Some(*n)
        }
        _ => None,
    }
}

fn small(op: &Operand, facts: &HashSet<LocalId>, cx: &ty::TyCtx) -> bool {
    match op {
        Operand::Copy(l) | Operand::Move(l) => facts.contains(l),
        _ => number(op, cx).is_some_and(|n| (0..=1).contains(&n)),
    }
}

fn step(stmt: &Stmt, facts: &mut HashSet<LocalId>, allowed: &HashSet<LocalId>, cx: &ty::TyCtx) {
    match stmt {
        Stmt::Assign(
            _,
            Rvalue::Call { .. }
            | Rvalue::CallClosure { .. }
            | Rvalue::VirtualCall { .. }
            | Rvalue::InterfaceCall { .. },
        ) => facts.clear(),
        Stmt::Assign(dst, rv) => {
            let known = matches!(rv, Rvalue::Use(op) if small(op, facts, cx));
            facts.remove(dst);
            if allowed.contains(dst) && known {
                facts.insert(*dst);
            }
        }
        Stmt::ScopeEnd(l) => {
            facts.remove(l);
        }
        _ => {}
    }
}

// Only a comparison still current at the terminator may refine its outgoing edge.
fn refinement(
    body: &MirBody,
    block: usize,
    allowed: &HashSet<LocalId>,
    direct: &HashSet<LocalId>,
    definitions: &HashMap<LocalId, usize>,
    cx: &ty::TyCtx,
) -> Option<(LocalId, BlockId)> {
    let mir::Terminator::Branch {
        cond: Operand::Copy(cond),
        then_block,
        else_block,
    } = &body.blocks[block].term
    else {
        return None;
    };
    if !direct.contains(cond) || definitions.get(cond) != Some(&1) || then_block == else_block {
        return None;
    }
    let stmts = &body.blocks[block].stmts;
    let (at, rv) = stmts.iter().enumerate().rev().find_map(|(i, s)| match s {
        Stmt::Assign(dst, rv) if dst == cond => Some((i, rv)),
        _ => None,
    })?;
    let Rvalue::Binary(op, Operand::Copy(l), limit) = rv else {
        return None;
    };
    if !allowed.contains(l) {
        return None;
    }
    let edge = match (op, number(limit, cx)?) {
        (ast::BinOp::Le, 1) | (ast::BinOp::Lt, 2) => *then_block,
        (ast::BinOp::Gt, 1) | (ast::BinOp::Ge, 2) => *else_block,
        _ => return None,
    };
    if stmts[at + 1..].iter().any(|s| match s {
        Stmt::Assign(dst, rv) => {
            dst == l
                || matches!(
                    rv,
                    Rvalue::Call { .. }
                        | Rvalue::CallClosure { .. }
                        | Rvalue::VirtualCall { .. }
                        | Rvalue::InterfaceCall { .. }
                )
        }
        Stmt::ScopeEnd(dst) => dst == l,
        _ => false,
    }) {
        return None;
    }
    Some((*l, edge))
}

pub(super) fn classify(
    mir: &Mir,
    cx: &ty::TyCtx,
    plans: &mut [GuardedLoop<'_>],
    helpers: &helpers::Pointwise,
) {
    if plans.is_empty() {
        return;
    }
    let callees: Functions<'_> = mir
        .bodies
        .iter()
        .map(|b| ((b.owner, b.name.as_str()), b))
        .collect();
    let bodies: HashMap<_, _> = mir.bodies.iter().map(|b| (&b.key, b)).collect();
    let targets: HashMap<_, _> = plans
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            let body = *bodies.get(&p.body)?;
            if !bounded_kernel(body, cx, helpers) {
                return None;
            }
            let arg = body
                .locals
                .iter()
                .take(body.arg_count)
                .position(|l| l.id == p.bound)?;
            Some(((body.owner, body.name.as_str()), (i, arg, body.arg_count)))
        })
        .collect();
    if targets.is_empty() {
        return;
    }
    for body in &mir.bodies {
        let reachable: HashSet<_> = cfg::reachable(body).into_iter().collect();
        if !body.blocks.iter().flat_map(|b| &b.stmts).any(|s| matches!(s,Stmt::Assign(_,Rvalue::Call {def,name,..}) if targets.contains_key(&(*def,name.as_str())))) { continue; }
        let direct = direct_scalars(&callees, body, cx);
        let allowed: HashSet<_> = body
            .locals
            .iter()
            .filter(|l| {
                direct.contains(&l.id)
                    && matches!(
                        cx.kind(cx.resolve(l.ty)),
                        ty::TyKind::Uint(ty::UintTy::Usize)
                    )
            })
            .map(|l| l.id)
            .collect();
        let mut definitions = HashMap::new();
        for s in body.blocks.iter().flat_map(|b| &b.stmts) {
            if let Stmt::Assign(l, _) = s {
                *definitions.entry(*l).or_insert(0) += 1;
            }
        }
        let mut input = vec![allowed.clone(); body.blocks.len()];
        let mut output = input.clone();
        let refinements: Vec<_> = (0..body.blocks.len())
            .map(|b| refinement(body, b, &allowed, &direct, &definitions, cx))
            .collect();
        let mut predecessors = vec![Vec::new(); body.blocks.len()];
        for &b in &reachable {
            for next in cfg::successors(&body.blocks[b as usize]) {
                predecessors[next as usize].push(b);
            }
        }
        loop {
            let mut changed = false;
            for &b in &reachable {
                let mut facts = if b == body.entry {
                    HashSet::new()
                } else {
                    allowed.clone()
                };
                if b != body.entry {
                    for &p in predecessors[b as usize]
                        .iter()
                        .filter(|p| reachable.contains(p))
                    {
                        let mut edge = output[p as usize].clone();
                        if let Some((l, target)) = refinements[p as usize] {
                            // Coincident successor edges do not establish either predicate.
                            if target == b
                                && cfg::successors(&body.blocks[p as usize])
                                    .iter()
                                    .any(|s| *s != target)
                            {
                                edge.insert(l);
                            }
                        }
                        facts.retain(|l| edge.contains(l));
                    }
                }
                input[b as usize] = facts.clone();
                for stmt in &body.blocks[b as usize].stmts {
                    step(stmt, &mut facts, &allowed, cx);
                }
                if output[b as usize] != facts {
                    output[b as usize] = facts;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        for &b in &reachable {
            let mut facts = input[b as usize].clone();
            for (statement, stmt) in body.blocks[b as usize].stmts.iter().enumerate() {
                if let Stmt::Assign(
                    _,
                    Rvalue::Call {
                        def, name, args, ..
                    },
                ) = stmt
                {
                    if let Some(&(index, arg, arity)) = targets.get(&(*def, name.as_str())) {
                        if args.len() == arity && small(&args[arg], &facts, cx) {
                            plans[index].scalar_calls.push(CallPoint {
                                caller: body.key.clone(),
                                block: b,
                                statement,
                            });
                        }
                    }
                }
                step(stmt, &mut facts, &allowed, cx);
            }
        }
    }
}
