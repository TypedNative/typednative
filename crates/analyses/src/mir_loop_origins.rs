//! Restricted fresh numeric-buffer origins; aliases still come from view_roots.
use super::*;

#[derive(Clone, Debug)]
pub(super) struct Origin {
    pub allocation: LocalId,
    pub offset: u64,
    pub length: u64,
    pub element: ty::TyId,
}

pub(super) fn element(kind: &ty::TyKind) -> Option<ty::TyId> {
    match kind {
        ty::TyKind::Array(e, _) | ty::TyKind::OwnedSlice(e) | ty::TyKind::Slice(e) => Some(*e),
        _ => None,
    }
}

pub(super) fn trace(
    body: &MirBody,
    cx: &ty::TyCtx,
    local: LocalId,
    lp: &LoopInfo,
    dom: &[HashSet<BlockId>],
    depth: u32,
) -> Option<Origin> {
    if depth > 16 || (local as usize) < body.arg_count {
        return None;
    }
    let kind = cx.kind(cx.resolve(body.locals.iter().find(|d| d.id == local)?.ty));
    let elem = element(kind)?;
    numeric_bytes(cx.kind(cx.resolve(elem)), cx)?;
    let defs = definitions(body, local);
    let [(block, rv)] = defs.as_slice() else {
        return None;
    };
    if lp.body.contains(block) || !dom[lp.preheader? as usize].contains(block) {
        return None;
    }
    let origin = match rv {
        Rvalue::ArrayCtor { elems, .. } if !matches!(kind, ty::TyKind::Slice(_)) => Origin {
            allocation: local,
            offset: 0,
            length: elems.len() as u64,
            element: elem,
        },
        Rvalue::ArrayRepeat { count, .. } if array_len(kind) == Some(*count) => Origin {
            allocation: local,
            offset: 0,
            length: *count,
            element: elem,
        },
        Rvalue::Use(op) => trace(body, cx, operand_local(op)?, lp, dom, depth + 1)?,
        Rvalue::AccessRef { base, path, .. } if path.is_empty() => {
            trace(body, cx, operand_local(base)?, lp, dom, depth + 1)?
        }
        Rvalue::SliceRange {
            base, start, end, ..
        } => {
            let parent = trace(body, cx, operand_local(base)?, lp, dom, depth + 1)?;
            let low = match start {
                Some(s) => constant(body, cx, s, lp, dom, depth + 1)?,
                None => 0,
            };
            let high = match end {
                Some(e) => constant(body, cx, e, lp, dom, depth + 1)?,
                None => parent.length,
            };
            if low > high || high > parent.length {
                return None;
            }
            Origin {
                offset: parent.offset.checked_add(low)?,
                length: high - low,
                ..parent
            }
        }
        Rvalue::SliceTail { base, start, .. } => {
            let parent = trace(body, cx, operand_local(base)?, lp, dom, depth + 1)?;
            let low = constant(body, cx, start, lp, dom, depth + 1)?;
            if low > parent.length {
                return None;
            }
            Origin {
                offset: parent.offset.checked_add(low)?,
                length: parent.length - low,
                ..parent
            }
        }
        _ => return None,
    };
    if cx.resolve(origin.element) != cx.resolve(elem) {
        return None;
    }
    if let Some(n) = array_len(kind) {
        if n != origin.length {
            return None;
        }
    }
    Some(origin)
}

pub(super) fn constant(
    body: &MirBody,
    cx: &ty::TyCtx,
    op: &Operand,
    lp: &LoopInfo,
    dom: &[HashSet<BlockId>],
    depth: u32,
) -> Option<u64> {
    if depth > 16 {
        return None;
    }
    match op {
        Operand::Const(hir::Const::Int(n), _) => u64::try_from(*n).ok(),
        Operand::Copy(l) | Operand::Move(l) => {
            if exposed_scalar(body, *l) {
                return None;
            }
            let defs = definitions(body, *l);
            let [(_, rv)] = defs.as_slice() else {
                return None;
            };
            match rv {
                Rvalue::Len(base, _)
                | Rvalue::TupleField {
                    value: base,
                    index: 1,
                    ..
                } => Some(trace(body, cx, operand_local(base)?, lp, dom, depth + 1)?.length),
                Rvalue::Use(value) => constant(body, cx, value, lp, dom, depth + 1),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Maximum exclusive trip bound on a dominating safe edge; no new guard or
/// eager trap is inserted. A numeric parameter alone establishes no range.
pub(super) fn upper_bound(
    body: &MirBody,
    cx: &ty::TyCtx,
    op: &Operand,
    lp: &LoopInfo,
    dom: &[HashSet<BlockId>],
) -> Option<u64> {
    if let Some(n) = constant(body, cx, op, lp, dom, 0) {
        return Some(n);
    }
    let local = operand_local(op)?;
    if exposed_scalar(body, local) {
        return None;
    }
    let defs = definitions(body, local);
    if (local as usize) < body.arg_count {
        if !defs.is_empty() {
            return None;
        }
    } else {
        let [(birth, value)] = defs.as_slice() else {
            return None;
        };
        // A single definition need not be a value snapshot: place/ref/env
        // destinations may reload through aliases after the dominating guard.
        if !matches!(
            value,
            Rvalue::Use(_)
                | Rvalue::Binary(..)
                | Rvalue::Unary(..)
                | Rvalue::Len(..)
                | Rvalue::TupleField { .. }
                | Rvalue::Call { .. }
        ) {
            return None;
        }
        if lp.body.contains(birth) || !dom[lp.preheader? as usize].contains(birth) {
            return None;
        }
    }
    let mut bounds = Vec::new();
    for (b, block) in body.blocks.iter().enumerate() {
        if lp.body.contains(&(b as BlockId))
            || !dom[lp.preheader? as usize].contains(&(b as BlockId))
        {
            continue;
        }
        let mir::Terminator::Branch {
            cond: Operand::Copy(cond),
            then_block,
            else_block,
        } = &block.term
        else {
            continue;
        };
        let cond_defs = definitions(body, *cond);
        let [(test_block, Rvalue::Binary(operator, lhs, rhs))] = cond_defs.as_slice() else {
            continue;
        };
        if *test_block != b as BlockId {
            continue;
        }
        let (operator, limit) = if operand_local(lhs) == Some(local) {
            (*operator, rhs)
        } else if operand_local(rhs) == Some(local) {
            let reversed = match operator {
                ast::BinOp::Lt => ast::BinOp::Gt,
                ast::BinOp::Le => ast::BinOp::Ge,
                ast::BinOp::Gt => ast::BinOp::Lt,
                ast::BinOp::Ge => ast::BinOp::Le,
                _ => continue,
            };
            (reversed, lhs)
        } else {
            continue;
        };
        let safe = match operator {
            ast::BinOp::Le | ast::BinOp::Lt => then_block,
            ast::BinOp::Gt | ast::BinOp::Ge => else_block,
            _ => continue,
        };
        let unsafe_edge = if safe == then_block {
            else_block
        } else {
            then_block
        };
        if !dom[lp.preheader? as usize].contains(safe)
            || dom[lp.preheader? as usize].contains(unsafe_edge)
        {
            continue;
        }
        let Some(mut n) = constant(body, cx, limit, lp, dom, 0) else {
            continue;
        };
        if matches!(operator, ast::BinOp::Lt | ast::BinOp::Ge) {
            let Some(previous) = n.checked_sub(1) else {
                continue;
            };
            n = previous;
        }
        bounds.push(n);
    }
    bounds.into_iter().min()
}

pub(super) fn exposed_scalar(body: &MirBody, local: LocalId) -> bool {
    if (local as usize) < body.arg_count
        && body
            .locals
            .iter()
            .find(|d| d.id == local)
            .is_none_or(|d| d.access == hir::HirAccess::Write)
    {
        return true;
    }
    body.blocks.iter().flat_map(|b| &b.stmts).any(|s| {
        let Stmt::Assign(_, rv) = s else {
            return false;
        };
        matches!(
            rv,
            Rvalue::Call { .. }
                | Rvalue::VirtualCall { .. }
                | Rvalue::InterfaceCall { .. }
                | Rvalue::CallClosure { .. }
                | Rvalue::ClosureCtor { .. }
                | Rvalue::AccessRef { .. }
                | Rvalue::AccessIndexRef { .. }
                | Rvalue::AddressOf(_)
                | Rvalue::PlaceAddr { .. }
                | Rvalue::StorageAddr { .. }
                | Rvalue::IndexAddr { .. }
                | Rvalue::Pin { .. }
        ) && mir::walk::rvalue_operands(rv)
            .iter()
            .any(|o| operand_local(o) == Some(local))
    })
}
