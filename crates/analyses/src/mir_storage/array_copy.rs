//! P15.5.1h rev 11: bounded fixed-array/native owned-value return placement.
use ast::Access;
use mir::{MirBody, Operand, Rvalue, Stmt};
use std::collections::{HashMap, HashSet};
use ty::{CheckResult, TyId, TyKind};

pub(super) fn eligible_type(check: &CheckResult, ty: TyId) -> bool {
    // The old plain-Copy rule stays independent of the new address fence.
    if super::is_plain_copy(check, ty, false) || !super::is_plain_copy(check, ty, true) {
        return false;
    }
    let props = ty::type_properties_of(&check.cx, &check.tables, &check.struct_instances, ty);
    props.movable
        && !props.needs_drop
        && !props.fixed_address
        && !props.fixed_after_pin
        && ty::meta::pointer_free_of(&check.cx, &check.tables, &check.struct_instances, ty)
}

/// Session-local exact leaf instances, not alias effects or LLVM purity.
pub(super) struct NativeCalls<'a>(HashMap<(resolve::DefId, &'a str), &'a MirBody>);

impl<'a> NativeCalls<'a> {
    pub(super) fn analyze(mir: &'a mir::Mir, check: &CheckResult) -> Self {
        let mut requested = HashSet::new();
        let mut eligible_types = HashMap::new();
        for body in &mir.bodies {
            diag::cancel::checkpoint();
            for stmt in body.blocks.iter().flat_map(|b| {
                diag::cancel::checkpoint();
                &b.stmts
            }) {
                diag::cancel::checkpoint();
                let Stmt::Assign(
                    _,
                    Rvalue::Call {
                        def, name, args, ..
                    },
                ) = stmt
                else {
                    continue;
                };
                // Most programs never pass a native value: avoid deriving
                // return properties for every unrelated stdlib body.
                if args
                    .iter()
                    .any(|a| operand_ty(body, a).is_some_and(|t| native_kind(check, t)))
                    && *eligible_types
                        .entry(check.cx.resolve(body.ret))
                        .or_insert_with(|| eligible_type(check, body.ret))
                {
                    requested.insert((*def, name.as_str()));
                }
            }
        }
        if requested.is_empty() {
            return Self(HashMap::new());
        }
        let mut candidates = HashMap::new();
        for body in &mir.bodies {
            diag::cancel::checkpoint();
            let key = (body.owner, body.name.as_str());
            if requested.contains(&key) {
                candidates
                    .entry(key)
                    .and_modify(|b| *b = None)
                    .or_insert(Some(body));
            }
        }
        let mut native_types = HashSet::new();
        for body in candidates.values() {
            diag::cancel::checkpoint();
            let Some(body) = body else { continue };
            if !bounded(body) {
                continue;
            }
            for ty in body
                .locals
                .iter()
                .map(|l| l.ty)
                .chain(std::iter::once(body.ret))
            {
                if native_kind(check, ty) {
                    native_types.insert(check.cx.resolve(ty));
                }
            }
            for stmt in body.blocks.iter().flat_map(|b| &b.stmts) {
                if let Stmt::Assign(_, value) = stmt {
                    for operand in mir::walk::rvalue_operands(value) {
                        if let Some(ty) =
                            operand_ty(body, operand).filter(|t| native_kind(check, *t))
                        {
                            native_types.insert(check.cx.resolve(ty));
                        }
                    }
                }
            }
        }
        native_types.retain(|t| {
            diag::cancel::checkpoint();
            *eligible_types
                .entry(*t)
                .or_insert_with(|| eligible_type(check, *t))
        });
        Self(
            candidates
                .into_iter()
                .filter_map(|(key, body)| {
                    diag::cancel::checkpoint();
                    let body = body?;
                    leaf(body, check, &native_types).then_some((key, body))
                })
                .collect(),
        )
    }

    fn allows(&self, caller: &MirBody, value: &Rvalue, check: &CheckResult) -> bool {
        let Rvalue::Call {
            def,
            name,
            args,
            ty,
            ..
        } = value
        else {
            return false;
        };
        let Some(body) = self.0.get(&(*def, name.as_str())) else {
            return false;
        };
        args.len() == body.arg_count
            && check.cx.resolve(*ty) == check.cx.resolve(body.ret)
            && args.iter().zip(&body.locals).all(|(a, p)| {
                operand_ty(caller, a).is_some_and(|t| check.cx.resolve(t) == check.cx.resolve(p.ty))
            })
    }
}

fn operand_ty(body: &MirBody, operand: &Operand) -> Option<TyId> {
    match operand {
        Operand::Copy(l) | Operand::Move(l) => body.locals.get(*l as usize).map(|l| l.ty),
        Operand::Const(_, ty) => Some(*ty),
    }
}

fn native_kind(check: &CheckResult, ty: TyId) -> bool {
    matches!(
        check.cx.kind(check.cx.resolve(ty)),
        TyKind::Vector(..) | TyKind::Matrix(..) | TyKind::Simd(..) | TyKind::Mask(..)
    )
}

fn scalar(check: &CheckResult, ty: TyId) -> bool {
    matches!(
        check.cx.kind(check.cx.resolve(ty)),
        TyKind::Int(_)
            | TyKind::Uint(_)
            | TyKind::Float(_)
            | TyKind::Bool
            | TyKind::Char
            | TyKind::Unit
    )
}

fn bounded(body: &MirBody) -> bool {
    body.locals.len() <= 128
        && body.blocks.len() <= 8
        && body.blocks.iter().map(|b| b.stmts.len()).sum::<usize>() <= 256
}

fn leaf(body: &MirBody, check: &CheckResult, native_types: &HashSet<TyId>) -> bool {
    let value_type = |t| scalar(check, t) || native_types.contains(&check.cx.resolve(t));
    !body.has_env
        && body.closure.is_none()
        && body.access.is_empty()
        && bounded(body)
        && check
            .tables
            .fn_sigs
            .get(&body.owner)
            .is_some_and(|s| s.abi == ty::FunctionAbi::Internal)
        && !matches!(
            check.tables.fn_ret_access.get(&body.owner),
            Some(Access::Read | Access::Write)
        )
        && value_type(body.ret)
        && body.locals.iter().all(|l| {
            l.storage.is_none()
                && l.parallel.is_none()
                && l.access != hir::HirAccess::Write
                && value_type(l.ty)
        })
        && body.blocks.iter().enumerate().all(|(i, block)| {
            let forward = |b| (b as usize) > i;
            let term = match block.term {
                mir::Terminator::AsyncSuspend { .. } | mir::Terminator::AsyncDestroy => false,
                mir::Terminator::Return(_) | mir::Terminator::Unreachable => true,
                mir::Terminator::Goto(b) => forward(b),
                mir::Terminator::Branch {
                    then_block,
                    else_block,
                    ..
                } => forward(then_block) && forward(else_block),
            };
            term && block.stmts.iter().all(|s| match s {
                Stmt::Assign(
                    _,
                    rv @ (Rvalue::Use(_)
                    | Rvalue::Binary(..)
                    | Rvalue::Unary(..)
                    | Rvalue::VectorCtor { .. }
                    | Rvalue::VectorSwizzle { .. }
                    | Rvalue::VectorBinOp { .. }
                    | Rvalue::VectorReduceAdd { .. }
                    | Rvalue::FloatSqrt { .. }
                    | Rvalue::MatrixCtor { .. }
                    | Rvalue::MatrixColumn { .. }
                    | Rvalue::SimdCompare { .. }
                    | Rvalue::SimdSelect { .. }
                    | Rvalue::SimdReduce { .. }
                    | Rvalue::MaskTest { .. }),
                ) => mir::walk::rvalue_operands(rv)
                    .iter()
                    .all(|op| operand_ty(body, op).is_some_and(value_type)),
                Stmt::Nop
                | Stmt::Loc(..)
                | Stmt::ScopeEnd(_)
                | Stmt::ResolveStorage(_, mir::StorageKind::StackLocal) => true,
                _ => false,
            })
        })
}

pub(super) fn eligible_body(body: &MirBody, check: &CheckResult, calls: &NativeCalls<'_>) -> bool {
    if body.has_env
        || matches!(
            check.tables.fn_ret_access.get(&body.owner),
            Some(Access::Read | Access::Write)
        )
        || !eligible_type(check, body.ret)
    {
        return false;
    }
    // Body-wide rather than a second, incomplete pointer-origin analysis.
    body.blocks.iter().all(|block| {
        block.stmts.iter().all(|stmt| {
            let Stmt::Assign(_, value) = stmt else {
                return true;
            };
            match value {
                Rvalue::AddressOf(_)
                | Rvalue::PlaceAddr { .. }
                | Rvalue::StorageAddr { .. }
                | Rvalue::IndexAddr { .. }
                | Rvalue::Pin { .. }
                | Rvalue::AccessRef { .. }
                | Rvalue::AccessIndexRef { .. }
                | Rvalue::PlaceFromPtr { .. }
                | Rvalue::SliceRange { .. }
                | Rvalue::SliceTail { .. }
                | Rvalue::ClosureCtor { .. }
                | Rvalue::CallClosure { .. }
                | Rvalue::VirtualCall { .. }
                | Rvalue::InterfaceCall { .. }
                | Rvalue::CriticalSection { .. }
                | Rvalue::ParallelFor { .. } => false,
                call @ Rvalue::Call { def, args, .. } => {
                    check.tables.fn_sigs.get(def).is_some_and(|sig| {
                        !sig.param_access.contains(&Access::Write)
                            && (args.iter().all(|arg| scalar_argument(body, check, arg))
                                || calls.allows(body, call, check))
                    })
                }
                _ => true,
            }
        })
    })
}

fn scalar_argument(body: &MirBody, check: &CheckResult, operand: &Operand) -> bool {
    operand_ty(body, operand).is_some_and(|t| scalar(check, t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_call_collection_cancels_inside_large_bodies() {
        let mut sources = span::SourceMap::new();
        let source = sources.add("native-cancel.tn", "function f(): void {}");
        let parsed = parser::parse(&sources, source);
        let resolved = resolve::resolve(&parsed.ast, source);
        let checked = ty::check(&parsed.ast, &resolved.defs, &resolved.res);
        assert!(parsed.errors.is_empty());
        assert!(resolved.errors.is_empty());
        assert!(checked.errors.is_empty());
        for empty_blocks in [false, true] {
            let mut body = mir::test_support::sample_body();
            if empty_blocks {
                body.blocks = vec![body.blocks[0].clone(); 8192];
            } else {
                body.blocks[0].stmts = vec![Stmt::Nop; 8192];
            }
            let mir = mir::Mir {
                bodies: vec![body],
                destructor_glue: Default::default(),
                generation: 0,
                instance_names: Default::default(),
            };
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                diag::cancel::with_test_cancel_after(512, || NativeCalls::analyze(&mir, &checked))
            }));
            match result {
                Err(payload) => assert!(payload.is::<diag::cancel::Cancelled>()),
                Ok(_) => panic!("native-call collection did not poll; empty_blocks={empty_blocks}"),
            }
            assert!(!diag::cancel::is_cancelled());
            assert!(NativeCalls::analyze(&mir, &checked).0.is_empty());
            assert_eq!(
                mir.bodies[0].blocks.len(),
                if empty_blocks { 8192 } else { 1 }
            );
        }
    }
}
