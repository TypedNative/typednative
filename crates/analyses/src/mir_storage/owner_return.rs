//! P15.5.1i: remove only an unexposed owner record's frame-local heap backing.
use ast::Access;
use mir::{Mir, MirBody, Operand, Rvalue, Stmt};
use resolve::{DefId, DefTable};
use span::SourceMap;
use std::collections::HashSet;
use ty::{CheckResult, TyId, TyKind};

pub(super) struct Context<'a> {
    pub defs: &'a DefTable,
    pub sources: &'a SourceMap,
}

impl Context<'_> {
    // A scalar helper cannot receive an owner alias, but recursive call chains
    // still fall outside this bounded first family. Unknown callees contribute
    // no body to this traversal; the direct owner-facing call is checked below.
    fn acyclic(
        mir: &Mir,
        def: DefId,
        active: &mut HashSet<DefId>,
        done: &mut HashSet<DefId>,
    ) -> bool {
        diag::cancel::checkpoint();
        if done.contains(&def) {
            return true;
        }
        if !active.insert(def) {
            return false;
        }
        for body in &mir.bodies {
            diag::cancel::checkpoint();
            if body.owner != def {
                continue;
            }
            for block in &body.blocks {
                diag::cancel::checkpoint();
                for stmt in &block.stmts {
                    diag::cancel::checkpoint();
                    if let Stmt::Assign(_, Rvalue::Call { def: callee, .. }) = stmt {
                        if !Self::acyclic(mir, *callee, active, done) {
                            return false;
                        }
                    }
                }
            }
        }
        active.remove(&def);
        done.insert(def);
        true
    }

    fn defined(op: &Operand) -> bool {
        !matches!(op, Operand::Const(hir::Const::Undef, _))
    }
    fn in_array_module(&self, def: DefId) -> bool {
        self.defs.try_get(def).is_some_and(|d| {
            self.sources
                .try_file(d.span.src)
                .is_some_and(|file| file.name() == "<stdlib:alloc.array>")
        })
    }

    pub(super) fn array(&self, check: &CheckResult, ty: TyId) -> Option<TyId> {
        let TyKind::Struct(def, args) = check.cx.kind(check.cx.resolve(ty)) else {
            return None;
        };
        (self.in_array_module(*def)
            && self.defs.get(*def).name.as_ref() == "Array"
            && args.types().len() == 1)
            .then(|| args.types()[0])
    }

    /// Some(true) contains an owner; Some(false) is numeric inline POD.
    fn shape(&self, check: &CheckResult, ty: TyId, owners: bool, depth: u32) -> Option<bool> {
        if depth > 24 {
            return None;
        }
        let props = ty::type_properties_of(&check.cx, &check.tables, &check.struct_instances, ty);
        if !props.movable || props.fixed_address || props.fixed_after_pin {
            return None;
        }
        if let Some(element) = self.array(check, ty) {
            return (owners && self.shape(check, element, false, depth + 1) == Some(false))
                .then_some(true);
        }
        if props.needs_drop && !owners {
            return None;
        }
        let children = match check.cx.kind(check.cx.resolve(ty)) {
            TyKind::Int(_)
            | TyKind::Uint(_)
            | TyKind::Float(_)
            | TyKind::Bool
            | TyKind::Char
            | TyKind::Unit => return Some(false),
            TyKind::Array(elem, count) if ty::const_generic::as_value(count).is_some() => {
                // No arrays of owners in this first family.
                return self.shape(check, *elem, false, depth + 1);
            }
            TyKind::Vector(elem, n) | TyKind::Simd(elem, n) if *n > 0 => {
                return self.shape(check, *elem, false, depth + 1);
            }
            TyKind::Matrix(elem, r, c) if *r > 0 && *c > 0 => {
                return self.shape(check, *elem, false, depth + 1);
            }
            TyKind::Mask(n) if *n > 0 => return Some(false),
            TyKind::Tuple(fields) => fields.clone(),
            TyKind::Struct(def, _)
                if !check.tables.destructors.contains_key(def)
                    && !check.tables.struct_packed.contains(def)
                    && !check.tables.public_records.contains(def) =>
            {
                ty::type_fields_of(&check.cx, &check.tables, &check.struct_instances, ty)
                    .iter()
                    .map(|f| f.1)
                    .collect()
            }
            _ => return None,
        };
        let mut contains_owner = false;
        for field in children {
            contains_owner |= self.shape(check, field, owners, depth + 1)?;
        }
        Some(contains_owner)
    }

    pub fn eligible_type(&self, check: &CheckResult, ty: TyId) -> bool {
        self.shape(check, ty, true, 0) == Some(true)
            && ty::needs_drop_of(&check.cx, &check.tables, &check.struct_instances, ty)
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

    fn operand_ty(body: &MirBody, op: &Operand) -> TyId {
        match op {
            Operand::Copy(id) | Operand::Move(id) => body.locals[*id as usize].ty,
            Operand::Const(_, ty) => *ty,
        }
    }

    fn call(
        &self,
        mir: &Mir,
        body: &MirBody,
        check: &CheckResult,
        def: DefId,
        args: &[Operand],
        ret: TyId,
    ) -> bool {
        if check.tables.extern_fn_abis.contains_key(&def)
            || matches!(
                check.tables.fn_ret_access.get(&def),
                Some(Access::Read | Access::Write)
            )
        {
            return false;
        }
        let Some(sig) = check.tables.fn_sigs.get(&def) else {
            return false;
        };
        if self.in_array_module(def) {
            let name = self.defs.get(def).name.as_ref();
            if matches!(name, "new" | "with_capacity") {
                return self.array(check, ret).is_some()
                    && args
                        .iter()
                        .all(|a| Self::scalar(check, Self::operand_ty(body, a)));
            }
            if !matches!(
                name,
                "push" | "try_push" | "reserve" | "try_reserve" | "len" | "capacity" | "is_empty"
            ) {
                return false;
            }
            let Some(Operand::Copy(receiver) | Operand::Move(receiver)) = args.first() else {
                return false;
            };
            return (*receiver as usize) >= body.arg_count
                && self
                    .array(check, body.locals[*receiver as usize].ty)
                    .is_some()
                && args[1..].iter().all(|a| {
                    self.shape(check, Self::operand_ty(body, a), false, 0) == Some(false)
                });
        }
        def != body.owner
            && mir.bodies.iter().any(|b| b.owner == def && !b.has_env)
            && Self::acyclic(mir, def, &mut HashSet::new(), &mut HashSet::new())
            && !sig.param_access.contains(&Access::Write)
            && Self::scalar(check, ret)
            && args
                .iter()
                .all(|a| Self::scalar(check, Self::operand_ty(body, a)))
    }

    pub fn eligible_body(&self, mir: &Mir, body: &MirBody, check: &CheckResult) -> bool {
        let Some(declaration) = self.defs.try_get(body.owner) else {
            return false;
        };
        if body.has_env
            || self
                .sources
                .try_file(declaration.span.src)
                .is_none_or(|f| f.name().starts_with("<stdlib:"))
            || check.tables.extern_fn_abis.contains_key(&body.owner)
            || check.tables.public_members.contains_key(&body.owner)
            || matches!(
                check.tables.fn_ret_access.get(&body.owner),
                Some(Access::Read | Access::Write)
            )
            || !self.eligible_type(check, body.ret)
            || body
                .locals
                .iter()
                .take(body.arg_count)
                .any(|l| !Self::scalar(check, l.ty))
        {
            return false;
        }
        body.blocks.iter().all(|block| {
            block.stmts.iter().all(|s| match s {
                Stmt::Assign(dest, value) => match value {
                    Rvalue::Call { def, args, ty, .. } => {
                        self.call(mir, body, check, *def, args, *ty)
                    }
                    Rvalue::Use(op) => {
                        Self::defined(op)
                            && self
                                .shape(check, body.locals[*dest as usize].ty, true, 0)
                                .is_some()
                    }
                    Rvalue::TupleCtor { elems, .. } => {
                        elems.iter().all(Self::defined)
                            && self
                                .shape(check, body.locals[*dest as usize].ty, true, 0)
                                .is_some()
                    }
                    Rvalue::StructCtor { ty, args, .. } => {
                        args.iter().all(Self::defined)
                            && self.array(check, *ty).is_none()
                            && self.shape(check, *ty, true, 0).is_some()
                    }
                    Rvalue::Binary(..)
                    | Rvalue::Unary(..)
                    | Rvalue::Field(..)
                    | Rvalue::TupleField { .. }
                    | Rvalue::ArrayCtor { .. }
                    | Rvalue::ArrayRepeat { .. }
                    | Rvalue::LayoutOf { .. }
                    | Rvalue::IntWrap { .. }
                    | Rvalue::IntToFloat { .. }
                    | Rvalue::FloatToInt { .. }
                    | Rvalue::FloatResize { .. } => {
                        self.shape(check, body.locals[*dest as usize].ty, false, 0) == Some(false)
                    }
                    Rvalue::Print(op) | Rvalue::Println(op) => {
                        Self::scalar(check, Self::operand_ty(body, op))
                    }
                    _ => false,
                },
                Stmt::ScopeEnd(_) | Stmt::Loc(..) | Stmt::Nop => true,
                _ => false,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owner_acyclicity_cancels_inside_a_large_calling_body() {
        let mut root = mir::test_support::sample_body();
        let mut callee = mir::test_support::sample_body();
        callee.owner = DefId(1);
        callee.key.path = "test::callee".into();
        let call = Stmt::Assign(
            0,
            Rvalue::Call {
                output_access: None,
                def: callee.owner,
                name: callee.name.clone(),
                args: Vec::new(),
                ty: callee.ret,
                span: root.locals[0].span,
            },
        );
        root.blocks[0].stmts = vec![call; 8192];
        let mut mir = Mir {
            bodies: vec![root, callee],
            destructor_glue: Default::default(),
            generation: 0,
            instance_names: Default::default(),
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            diag::cancel::with_test_cancel_after(512, || {
                Context::acyclic(&mir, DefId(0), &mut HashSet::new(), &mut HashSet::new())
            })
        }));
        assert!(result
            .expect_err("call graph walk must poll")
            .is::<diag::cancel::Cancelled>());
        assert!(!diag::cancel::is_cancelled());
        assert!(Context::acyclic(
            &mir,
            DefId(0),
            &mut HashSet::new(),
            &mut HashSet::new()
        ));
        if let Stmt::Assign(_, Rvalue::Call { def, .. }) = &mut mir.bodies[0].blocks[0].stmts[0] {
            *def = DefId(0);
        }
        assert!(!Context::acyclic(
            &mir,
            DefId(0),
            &mut HashSet::new(),
            &mut HashSet::new()
        ));
    }
}
