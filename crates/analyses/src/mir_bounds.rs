//! Must-available successful index checks on the final, immutable MIR.
//! No check is hoisted: a surviving earlier check proves the same header/index.
use crate::{alias::EffectMap, cfg};
use mir::{BlockId, BodyKey, LocalId, Mir, MirBody, Operand, Rvalue, Stmt};
use std::collections::{HashMap, HashSet};

type Fact = (LocalId, LocalId);
pub type ProvenChecks = HashSet<(BodyKey, BlockId, usize)>;

pub fn analyze(mir: &Mir, cx: &ty::TyCtx, tables: &ty::TypeTables) -> ProvenChecks {
    if !mir.bodies.iter().any(|b| {
        b.blocks
            .iter()
            .flat_map(|bb| &bb.stmts)
            .filter(|s| {
                matches!(
                    s,
                    Stmt::Assign(
                        _,
                        Rvalue::Index(..)
                            | Rvalue::IndexSet {
                                unchecked: false,
                                ..
                            }
                    )
                )
            })
            .take(2)
            .count()
            == 2
    }) {
        return HashSet::new();
    }
    let escape = crate::mir_escape::analyze(mir);
    let globals = tables.extern_globals.keys().copied().collect();
    let mut effects = crate::alias::compute_effect_map(mir, &escape, &globals, cx, tables);
    // Effects are necessary, not sufficient: the first consumer accepts only
    // closed numeric/view call graphs, never raw/resource aliases or write formals.
    let callees = read_only_callees(mir, cx, &effects);
    effects.map.retain(|owner, _| callees.contains(owner));
    mir.bodies
        .iter()
        .flat_map(|b| body_checks(b, cx, &effects))
        .collect()
}

fn read_only_callees(mir: &Mir, cx: &ty::TyCtx, effects: &EffectMap) -> HashSet<resolve::DefId> {
    let scalar = |ty| {
        matches!(
            cx.kind(cx.resolve(ty)),
            ty::TyKind::Int(_)
                | ty::TyKind::Uint(_)
                | ty::TyKind::Float(_)
                | ty::TyKind::Bool
                | ty::TyKind::Char
                | ty::TyKind::Unit
        )
    };
    let scalar_view = |ty| match cx.kind(cx.resolve(ty)) {
        ty::TyKind::Slice(elem) => scalar(*elem),
        _ => scalar(ty),
    };
    let mut groups: HashMap<_, Vec<_>> = HashMap::new();
    for body in &mir.bodies {
        groups.entry(body.owner).or_default().push(body);
    }
    let mut proven = HashSet::new();
    loop {
        let before = proven.len();
        for (owner, bodies) in &groups {
            if proven.contains(owner)
                || !effects
                    .map
                    .get(owner)
                    .is_some_and(crate::alias::FnEffects::preserves_index_bounds)
            {
                continue;
            }
            let safe = bodies.iter().all(|body| {
                !body.has_env
                    && body.closure.is_none()
                    && body.access.is_empty()
                    && scalar(body.ret)
                    && body
                        .locals
                        .iter()
                        .all(|l| scalar_view(l.ty) && l.access != hir::HirAccess::Write)
                    && body.blocks.iter().flat_map(|b| &b.stmts).all(|s| match s {
                        Stmt::Assign(
                            _,
                            Rvalue::Use(_)
                            | Rvalue::Binary(..)
                            | Rvalue::Unary(..)
                            | Rvalue::Index(..)
                            | Rvalue::Len(..)
                            | Rvalue::GlobalLoad { by_move: false, .. }
                            | Rvalue::StaticLoad { by_move: false, .. },
                        ) => true,
                        Stmt::Assign(_, Rvalue::Call { def, name, .. }) => {
                            proven.contains(def)
                                && mir
                                    .bodies
                                    .iter()
                                    .any(|b| b.owner == *def && b.name == *name)
                        }
                        Stmt::Loc(..)
                        | Stmt::Nop
                        | Stmt::ScopeEnd(_)
                        | Stmt::ResolveStorage(_, mir::StorageKind::StackLocal) => true,
                        _ => false,
                    })
            });
            if safe {
                proven.insert(*owner);
            }
        }
        if before == proven.len() {
            break;
        }
    }
    proven
}

fn local(op: &Operand) -> Option<LocalId> {
    match op {
        Operand::Copy(l) | Operand::Move(l) => Some(*l),
        _ => None,
    }
}

// These locals can denote indirect storage or have addresses retained elsewhere.
// Keep the whole-body exclusion even when an alias is created after a check.
fn exposed(body: &MirBody) -> HashSet<LocalId> {
    let mut out: HashSet<_> = body
        .locals
        .iter()
        .take(body.arg_count)
        .filter(|d| d.access == hir::HirAccess::Write)
        .map(|d| d.id)
        .collect();
    out.extend(body.access.iter().filter(|a| !a.loan_only).map(|a| a.local));
    for stmt in body.blocks.iter().flat_map(|b| &b.stmts) {
        if let Stmt::Assign(dst, rv) = stmt {
            if matches!(
                rv,
                Rvalue::AccessRef { .. }
                    | Rvalue::AccessIndexRef { .. }
                    | Rvalue::AddressOf(_)
                    | Rvalue::PlaceAddr { .. }
                    | Rvalue::StorageAddr { .. }
                    | Rvalue::IndexAddr { .. }
                    | Rvalue::ClosureCtor { .. }
                    | Rvalue::Pin { .. }
                    | Rvalue::EnvLoad { .. }
                    | Rvalue::EnvAddr { .. }
                    | Rvalue::GlobalAddr { .. }
                    | Rvalue::PlaceFromPtr { .. }
            ) {
                out.insert(*dst);
                out.extend(
                    mir::walk::rvalue_operands(rv)
                        .iter()
                        .filter_map(|o| local(o)),
                );
            }
        }
    }
    // A copy of an indirect binding must not become a new, apparently safe root.
    loop {
        let before = out.len();
        for stmt in body.blocks.iter().flat_map(|b| &b.stmts) {
            if let Stmt::Assign(dst, Rvalue::Use(op)) = stmt {
                if local(op).is_some_and(|l| out.contains(&l)) {
                    out.insert(*dst);
                }
            }
        }
        if out.len() == before {
            break;
        }
    }
    out
}

fn body_checks(body: &MirBody, cx: &ty::TyCtx, effects: &EffectMap) -> ProvenChecks {
    let exposed = exposed(body);
    let reachable = cfg::reachable(body);
    let predecessors: Vec<_> = (0..body.blocks.len())
        .map(|b| {
            cfg::predecessors(body, b as BlockId)
                .into_iter()
                .filter(|p| reachable.contains(p))
                .collect::<Vec<_>>()
        })
        .collect();
    let mut ends = vec![HashSet::new(); body.blocks.len()];
    loop {
        let mut changed = false;
        for &b in &reachable {
            let mut facts = incoming(body, b, &predecessors, &ends);
            transfer(body, b, cx, effects, &exposed, &mut facts, None);
            if ends[b as usize] != facts {
                ends[b as usize] = facts;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let mut result = HashSet::new();
    for b in reachable {
        let mut facts = incoming(body, b, &predecessors, &ends);
        transfer(
            body,
            b,
            cx,
            effects,
            &exposed,
            &mut facts,
            Some(&mut result),
        );
    }
    result
}

fn incoming(
    body: &MirBody,
    b: BlockId,
    preds: &[Vec<BlockId>],
    ends: &[HashSet<Fact>],
) -> HashSet<Fact> {
    if b == body.entry {
        return HashSet::new();
    }
    let mut iter = preds[b as usize].iter();
    let Some(first) = iter.next() else {
        return HashSet::new();
    };
    let mut facts = ends[*first as usize].clone();
    for p in iter {
        facts.retain(|f| ends[*p as usize].contains(f));
    }
    facts
}

fn transfer(
    body: &MirBody,
    b: BlockId,
    cx: &ty::TyCtx,
    effects: &EffectMap,
    exposed: &HashSet<LocalId>,
    facts: &mut HashSet<Fact>,
    mut result: Option<&mut ProvenChecks>,
) {
    let kind = |l| {
        body.locals
            .iter()
            .find(|d| d.id == l)
            .map(|d| cx.kind(cx.resolve(d.ty)))
    };
    for (position, stmt) in body.blocks[b as usize].stmts.iter().enumerate() {
        let Stmt::Assign(dst, rv) = stmt else {
            if !matches!(stmt, Stmt::Loc(..) | Stmt::Nop) {
                facts.clear();
            }
            continue;
        };
        let operands = match rv {
            Rvalue::Index(base, index, _)
            | Rvalue::IndexSet {
                base,
                index,
                unchecked: false,
                ..
            } => Some((base, index)),
            _ => None,
        };
        let check = if let Some((base, index)) = operands {
            local(base).zip(local(index)).filter(|(a, i)| {
                !exposed.contains(a)
                    && !exposed.contains(i)
                    && matches!(
                        kind(*a),
                        Some(
                            ty::TyKind::Array(..)
                                | ty::TyKind::OwnedSlice(_)
                                | ty::TyKind::Slice(_)
                        )
                    )
                    && matches!(kind(*i), Some(ty::TyKind::Int(_) | ty::TyKind::Uint(_)))
            })
        } else {
            None
        };
        if check.is_some_and(|f| facts.contains(&f)) {
            if let Some(out) = result.as_deref_mut() {
                out.insert((body.key.clone(), b, position));
            }
        }
        let preserves = match rv {
            Rvalue::Use(_)
            | Rvalue::Binary(..)
            | Rvalue::Unary(..)
            | Rvalue::Len(..)
            | Rvalue::Index(..) => true,
            Rvalue::Call { def, .. } => effects
                .map
                .get(def)
                .is_some_and(crate::alias::FnEffects::preserves_index_bounds),
            _ => false,
        };
        if !preserves || exposed.contains(dst) {
            facts.clear();
        }
        facts.retain(|(a, i)| a != dst && i != dst);
        // A move may consume/neutralize a header even when its destination differs.
        for op in mir::walk::rvalue_operands(rv) {
            if let Operand::Move(l) = op {
                facts.retain(|(a, i)| a != l && i != l);
            }
        }
        if let Some((a, i)) = check {
            // An element store can overlap its own header/index through raw views.
            // Consume a pre-store read proof, but never publish one after the write.
            if matches!(rv, Rvalue::Index(..))
                && !exposed.contains(dst)
                && a != *dst
                && i != *dst
                && !matches!(
                    rv,
                    Rvalue::Index(Operand::Move(_), _, _) | Rvalue::Index(_, Operand::Move(_), _)
                )
            {
                facts.insert((a, i));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mir::{BasicBlock, Terminator};

    #[test]
    fn all_diamond_histories_agree_with_forward_path_execution() {
        let mut cx = ty::TyCtx::new();
        let word = cx.mk(ty::TyKind::Uint(ty::UintTy::Usize));
        let buffer = cx.mk(ty::TyKind::OwnedSlice(word));
        let boolean = cx.mk(ty::TyKind::Bool);
        for initial in [false, true] {
            for mut bits in 0..256 {
                let mut body = mir::test_support::sample_body();
                let prototype = body.locals[0].clone();
                body.locals = [buffer, word, word, boolean]
                    .into_iter()
                    .enumerate()
                    .map(|(i, ty)| {
                        let mut d = prototype.clone();
                        d.id = i as u32;
                        d.ty = ty;
                        d.access = hir::HirAccess::Read;
                        d
                    })
                    .collect();
                body.arg_count = 4;
                let instruction = |code| match code {
                    0 => Stmt::Assign(2, Rvalue::Index(Operand::Copy(0), Operand::Copy(1), word)),
                    1 => Stmt::Assign(1, Rvalue::Use(Operand::Const(hir::Const::Int(0), word))),
                    2 => Stmt::Assign(
                        2,
                        Rvalue::Call {
                            output_access: None,
                            def: resolve::DefId(77),
                            name: "unknown".into(),
                            args: vec![],
                            ty: word,
                            span: prototype.span,
                        },
                    ),
                    _ => Stmt::Nop,
                };
                let entry = if initial {
                    vec![instruction(0)]
                } else {
                    vec![]
                };
                let mut histories = Vec::new();
                for _ in 0..2 {
                    let a = bits % 4;
                    bits /= 4;
                    let b = bits % 4;
                    bits /= 4;
                    histories.push([a, b]);
                }
                body.blocks = vec![
                    BasicBlock {
                        stmts: entry,
                        term: Terminator::Branch {
                            cond: Operand::Copy(3),
                            then_block: 1,
                            else_block: 2,
                        },
                    },
                    BasicBlock {
                        stmts: histories[0].map(instruction).into(),
                        term: Terminator::Goto(3),
                    },
                    BasicBlock {
                        stmts: histories[1].map(instruction).into(),
                        term: Terminator::Goto(3),
                    },
                    BasicBlock {
                        stmts: vec![instruction(0)],
                        term: Terminator::Return(None),
                    },
                ];
                let mut visits: HashMap<(BlockId, usize), Vec<bool>> = HashMap::new();
                for (branch, codes) in histories.iter().enumerate() {
                    let mut checked = initial;
                    if initial {
                        visits.entry((0, 0)).or_default().push(false);
                    }
                    for (position, code) in codes.iter().enumerate() {
                        match code {
                            0 => {
                                visits
                                    .entry((branch as u32 + 1, position))
                                    .or_default()
                                    .push(checked);
                                checked = true;
                            }
                            1 | 2 => checked = false,
                            _ => {}
                        }
                    }
                    visits.entry((3, 0)).or_default().push(checked);
                }
                let expected: ProvenChecks = visits
                    .into_iter()
                    .filter(|(_, v)| v.iter().all(|b| *b))
                    .map(|((b, p), _)| (body.key.clone(), b, p))
                    .collect();
                assert_eq!(
                    body_checks(&body, &cx, &EffectMap::default()),
                    expected,
                    "{initial} {histories:?}"
                );
            }
        }
    }
}
