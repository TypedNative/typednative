//! Derived nontrapping value-call contracts, not a producer of alias effects.
use super::*;

struct Signature {
    params: Vec<ty::TyId>,
    result: ty::TyId,
    depth: u8,
}
#[derive(Default)]
pub(super) struct Pointwise {
    signatures: HashMap<(resolve::DefId, String), Signature>,
}
impl Pointwise {
    pub(super) fn accepts(&self, caller: &MirBody, rv: &Rvalue, cx: &ty::TyCtx) -> bool {
        let Rvalue::Call {
            def,
            name,
            args,
            ty,
            ..
        } = rv
        else {
            return false;
        };
        let Some(Signature { params, result, .. }) = self.signatures.get(&(*def, name.clone()))
        else {
            return false;
        };
        params.len() == args.len()
            && cx.resolve(*result) == cx.resolve(*ty)
            && args.iter().zip(params).all(|(op, param)| {
                let t = match op {
                    Operand::Const(_, t) => Some(*t),
                    Operand::Copy(l) | Operand::Move(l) => {
                        caller.locals.get(*l as usize).map(|d| d.ty)
                    }
                };
                t.is_some_and(|t| cx.resolve(t) == cx.resolve(*param))
            })
    }
}

pub(super) fn analyze(mir: &Mir, cx: &ty::TyCtx) -> Pointwise {
    // Only called float results can benefit; ordinary scalar/integer programs
    // must not trigger a whole-program alias analysis or a second effect model.
    let requested: HashSet<_> = mir
        .bodies
        .iter()
        .flat_map(|b| &b.blocks)
        .flat_map(|b| &b.stmts)
        .filter_map(|s| match s {
            Stmt::Assign(_, Rvalue::Call { def, name, ty, .. })
                if matches!(cx.kind(cx.resolve(*ty)), ty::TyKind::Float(_)) =>
            {
                Some((*def, name.clone()))
            }
            _ => None,
        })
        .collect();
    if requested.is_empty() {
        return Pointwise::default();
    }
    let float = |t| matches!(cx.kind(cx.resolve(t)), ty::TyKind::Float(_));
    let candidates: Vec<_> = mir
        .bodies
        .iter()
        .filter(|b| {
            requested.contains(&(b.owner, b.name.clone()))
                && !b.has_env
                && b.closure.is_none()
                && float(b.ret)
                && b.locals.len() <= 32
                && b.blocks.len() <= 4
                && b.blocks.iter().map(|b| b.stmts.len()).sum::<usize>() <= 64
                && b.access.is_empty()
                && b.locals
                    .iter()
                    .take(b.arg_count)
                    .all(|l| l.access == hir::HirAccess::Read && float(l.ty))
                && b.locals.iter().all(|l| {
                    l.storage.is_none()
                        && (float(l.ty) || matches!(cx.kind(cx.resolve(l.ty)), ty::TyKind::Unit))
                })
                && b.blocks.iter().enumerate().all(|(i, bb)| match bb.term {
                    mir::Terminator::Return(_) | mir::Terminator::Unreachable => true,
                    mir::Terminator::Goto(t) => (t as usize) > i,
                    _ => false,
                })
        })
        .collect();
    let mut proven = Pointwise::default();
    loop {
        let before = proven.signatures.len();
        for body in &candidates {
            let key = (body.owner, body.name.clone());
            if proven.signatures.contains_key(&key) {
                continue;
            }
            let float_operand = |op: &Operand| match op {
                Operand::Const(_, t) => float(*t),
                Operand::Copy(l) | Operand::Move(l) => {
                    body.locals.get(*l as usize).is_some_and(|l| float(l.ty))
                }
            };
            let allowed = body.blocks.iter().flat_map(|b| &b.stmts).all(|s| match s {
                Stmt::Assign(_, Rvalue::Use(_)) => true,
                Stmt::Assign(
                    _,
                    Rvalue::Binary(ast::BinOp::Add | ast::BinOp::Sub | ast::BinOp::Mul, a, b),
                ) => float_operand(a) && float_operand(b),
                Stmt::Assign(_, rv @ Rvalue::Call { .. }) => proven.accepts(body, rv, cx),
                Stmt::Loc(..)
                | Stmt::Nop
                | Stmt::ScopeEnd(_)
                | Stmt::ResolveStorage(_, mir::StorageKind::StackLocal) => true,
                _ => false,
            });
            if allowed {
                let depth = 1 + body
                    .blocks
                    .iter()
                    .flat_map(|b| &b.stmts)
                    .filter_map(|s| match s {
                        Stmt::Assign(_, Rvalue::Call { def, name, .. }) => proven
                            .signatures
                            .get(&(*def, name.clone()))
                            .map(|s| s.depth),
                        _ => None,
                    })
                    .max()
                    .unwrap_or(0);
                // Bounded proof work even for a reverse-ordered helper chain.
                if depth > 8 {
                    continue;
                }
                proven.signatures.insert(
                    key,
                    Signature {
                        params: body
                            .locals
                            .iter()
                            .take(body.arg_count)
                            .map(|l| l.ty)
                            .collect(),
                        result: body.ret,
                        depth,
                    },
                );
            }
        }
        if before == proven.signatures.len() {
            break;
        }
    }
    proven
}
