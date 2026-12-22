//! Structural type-predicate evaluation (Phase 42).
//!
//! Extracted verbatim from `check/mod.rs` (CR-ty-14); the methods are one
//! coherent group and stay inherent methods on `Checker`.

use super::*;

impl<'a> Checker<'a> {
    /// Whether a predicate reads a `for item` handle (phase 55 §2.3 item 6).
    pub(crate) fn predicate_reads_item_handle(&self, expr: &PredicateExpr) -> bool {
        match expr {
            PredicateExpr::Literal { .. } => false,
            PredicateExpr::Not(inner, _) | PredicateExpr::Paren(inner, _) => {
                self.predicate_reads_item_handle(inner)
            }
            PredicateExpr::And(a, b, _) | PredicateExpr::Or(a, b, _) => {
                self.predicate_reads_item_handle(a) || self.predicate_reads_item_handle(b)
            }
            PredicateExpr::Property { ty, .. } | PredicateExpr::Compare { ty, .. } => {
                self.res.item_property_refs.contains_key(&ty.id)
            }
            PredicateExpr::Satisfies { ty, iface, .. } => {
                self.res.item_property_refs.contains_key(&ty.id)
                    || self.res.item_property_refs.contains_key(&iface.id)
            }
            PredicateExpr::Apply { args, .. } => args
                .iter()
                .any(|arg| self.res.item_property_refs.contains_key(&arg.id)),
            PredicateExpr::Target { .. } => false,
            PredicateExpr::ConstCompare { left, right, .. } => {
                self.res.item_property_refs.contains_key(&left.id)
                    || self.res.item_property_refs.contains_key(&right.id)
            }
        }
    }

    /// Evaluates a structural predicate formula (Phase 42, Layer A). Returns
    /// `None` when the formula cannot be decided yet (a still-generic operand).
    pub(crate) fn eval_predicate(
        &mut self,
        expr: &PredicateExpr,
        env: &HashMap<DefId, TyId>,
        const_env: &HashMap<u32, crate::const_generic::ConstTerm>,
    ) -> Option<bool> {
        match expr {
            PredicateExpr::Literal { value, .. } => Some(*value),
            PredicateExpr::Target {
                fact, op, value, ..
            } => eval_target_compare(&self.target_facts, fact.as_ref(), *op, value),
            PredicateExpr::Not(inner, _) => self.eval_predicate(inner, env, const_env).map(|v| !v),
            PredicateExpr::Paren(inner, _) => self.eval_predicate(inner, env, const_env),
            PredicateExpr::And(a, b, _) => {
                let a = self.eval_predicate(a, env, const_env);
                if a == Some(false) {
                    return Some(false);
                }
                let b = self.eval_predicate(b, env, const_env);
                match (a, b) {
                    (Some(true), Some(true)) => Some(true),
                    (_, Some(false)) => Some(false),
                    _ => None,
                }
            }
            PredicateExpr::Or(a, b, _) => {
                let a = self.eval_predicate(a, env, const_env);
                if a == Some(true) {
                    return Some(true);
                }
                let b = self.eval_predicate(b, env, const_env);
                match (a, b) {
                    (_, Some(true)) => Some(true),
                    (Some(false), Some(false)) => Some(false),
                    _ => None,
                }
            }
            PredicateExpr::Property { ty, name, .. } => {
                // Phase 55 §2.3 item 6: `c.IsFunction` / `c.IsType` is decided for
                // the member being checked.
                if let Some(&handle) = self.res.item_property_refs.get(&ty.id) {
                    let context = self.item_context(handle)?;
                    return match name.as_ref() {
                        "IsFunction" => Some(context.member.kind == ItemMemberKind::Function),
                        "IsType" => Some(context.member.kind == ItemMemberKind::Type),
                        _ => None,
                    };
                }
                let arg = self.predicate_operand_ty(ty, env)?;
                property_of(
                    &self.cx,
                    &self.tables,
                    &self.struct_instances,
                    arg,
                    name.as_ref(),
                )
            }
            PredicateExpr::Compare {
                ty,
                prop,
                op,
                value,
                ..
            } => {
                let arg = self.predicate_operand_ty(ty, env)?;
                let (size, align) = size_align(&self.tables, &self.cx, arg);
                let lhs = match prop.as_ref() {
                    "Size" => size as i64,
                    "Align" => align as i64,
                    _ => return None,
                };
                Some(match op {
                    BinOp::Lt => lhs < *value,
                    BinOp::Le => lhs <= *value,
                    BinOp::Gt => lhs > *value,
                    BinOp::Ge => lhs >= *value,
                    BinOp::Eq => lhs == *value,
                    BinOp::Ne => lhs != *value,
                    _ => return None,
                })
            }
            // Phase 54 Ã‚Â§2.4: a const comparison, decided once its operands are
            // concrete (a const parameter's value comes from `const_env`; a
            // still-symbolic operand leaves the predicate undecided).
            PredicateExpr::ConstCompare {
                left, op, right, ..
            } => {
                // Rev 26: two *types* compare by identity; rev 27: `E.index` is decided
                // per unrolled copy (never at the checker, which sees the body once).
                match (
                    self.predicate_operand_class(left),
                    self.predicate_operand_class(right),
                ) {
                    (PredOperandClass::Type, PredOperandClass::Type) => {
                        if !matches!(op, BinOp::Eq | BinOp::Ne) {
                            return None;
                        }
                        let a = self.predicate_operand_ty(left, env)?;
                        let b = self.predicate_operand_ty(right, env)?;
                        let a = canonicalize_type(&mut self.cx, a);
                        let b = canonicalize_type(&mut self.cx, b);
                        return Some((a == b) == matches!(op, BinOp::Eq));
                    }
                    (PredOperandClass::Const, PredOperandClass::Const) => {}
                    _ => return None,
                }
                let a = self.predicate_const_value(left, const_env)?;
                let b = self.predicate_const_value(right, const_env)?;
                Some(match op {
                    BinOp::Lt => a < b,
                    BinOp::Le => a <= b,
                    BinOp::Gt => a > b,
                    BinOp::Ge => a >= b,
                    BinOp::Eq => a == b,
                    BinOp::Ne => a != b,
                    _ => return None,
                })
            }
            PredicateExpr::Satisfies { ty, iface, .. } => {
                let arg = self.predicate_operand_ty(ty, env)?;
                let iface_def = self.res.def_of(iface.id)?;
                match type_def(&self.cx, arg) {
                    Some(def) => Some(
                        self.tables
                            .impls
                            .get(&def)
                            .map(|v| v.iter().any(|(i, _)| *i == iface_def))
                            .unwrap_or(false),
                    ),
                    // A concrete type with no nominal definition (a primitive,
                    // tuple, function, Ã¢â‚¬Â¦) can never implement a nominal
                    // interface; a still-generic operand stays undecided.
                    None => match self.cx.kind(self.cx.resolve(arg)) {
                        TyKind::Awaited(_)
                        | TyKind::Param(_)
                        | TyKind::Infer(_)
                        | TyKind::Unknown
                        | TyKind::Error => None,
                        _ => Some(false),
                    },
                }
            }
            PredicateExpr::Apply { name, args, .. } => {
                let def = *self.res.predicate_defs.get(name)?;
                let (generics, formula) = self.tables.predicate_decls.get(&def)?.clone();
                let mut inner: HashMap<DefId, TyId> = HashMap::new();
                for (param, arg) in generics.iter().zip(args.iter()) {
                    let arg_ty = self.predicate_operand_ty(arg, env)?;
                    inner.insert(*param, arg_ty);
                }
                self.eval_predicate(&formula, &inner, const_env)
            }
        }
    }

    /// Phase 54 Ã‚Â§2.4: the value of a const-comparison operand Ã¢â‚¬â€ an integer
    /// literal, a const parameter bound in `const_env`, or a named `const`.
    pub(crate) fn predicate_const_value(
        &self,
        operand: &TypeRef,
        const_env: &HashMap<u32, crate::const_generic::ConstTerm>,
    ) -> Option<i64> {
        if let TypeRefKind::Const(c) = &operand.kind {
            return Some(c.value);
        }
        let def = self.res.def_of(operand.id)?;
        if let Some(term) = const_env.get(&def.0) {
            return crate::const_generic::as_usize(term);
        }
        match self.tables.const_values.get(&def) {
            Some(ConstVal::Int(v)) => Some(*v),
            _ => None,
        }
    }

    /// Records the checked type of every type reference a `when` predicate
    /// names, so HIR lowering reads them by node id instead of an `Error`
    /// placeholder (CR-ty-13).
    pub(crate) fn record_predicate_types(&mut self, expr: &PredicateExpr) {
        match expr {
            PredicateExpr::Literal { .. } => {}
            PredicateExpr::Not(inner, _) | PredicateExpr::Paren(inner, _) => {
                self.record_predicate_types(inner);
            }
            PredicateExpr::And(a, b, _) | PredicateExpr::Or(a, b, _) => {
                self.record_predicate_types(a);
                self.record_predicate_types(b);
            }
            PredicateExpr::Property { ty, .. } | PredicateExpr::Compare { ty, .. } => {
                // Phase 55 §2.3 item 6: a handle operand is not a type, so it has
                // no checked type to record.
                if !self.res.item_property_refs.contains_key(&ty.id) {
                    self.lower_type(ty);
                }
            }
            PredicateExpr::Satisfies { ty, iface, .. } => {
                self.lower_type(ty);
                self.lower_type(iface);
            }
            PredicateExpr::Apply { args, .. } => {
                for arg in args {
                    self.lower_type(arg);
                }
            }
            PredicateExpr::Target {
                fact,
                op,
                value,
                span,
            } => self.check_target_predicate(fact, *op, value, *span),
            PredicateExpr::ConstCompare {
                left, op, right, ..
            } => {
                for operand in [left, right] {
                    match operand.index_base() {
                        Some(base) => {
                            self.lower_type(&base);
                        }
                        None => {
                            self.lower_type(operand);
                        }
                    }
                }
                // Rev 26: a type against a const, or an ordering between types, is E4203.
                let (lc, rc) = (
                    self.predicate_operand_class(left),
                    self.predicate_operand_class(right),
                );
                let bad = match (lc, rc) {
                    (PredOperandClass::Type, PredOperandClass::Type) => {
                        (!matches!(op, BinOp::Eq | BinOp::Ne))
                            .then_some("an ordering operator is not defined between types")
                    }
                    (PredOperandClass::Type, _) | (_, PredOperandClass::Type) => {
                        Some("a type cannot be compared with a const value")
                    }
                    _ => None,
                };
                if let Some(why) = bad {
                    self.errors.push(
                        Diagnostic::error("E4203", "invalid comparison in a type predicate")
                            .with_primary(left.span.merge(right.span), why)
                            .with_note(Diagnostic::note(
                                "two types compare with `==`/`!=` (identity); two const values compare with any comparison (Phase 42 rev 26)",
                            )),
                    );
                }
            }
        }
    }

    /// Classifies a comparison operand of a type predicate (Phase 42 rev 26/27).
    pub(crate) fn predicate_operand_class(&self, operand: &TypeRef) -> PredOperandClass {
        classify_predicate_operand(self.res, self.defs, operand)
    }

    /// Resolves a predicate operand to a concrete `TyId`, or `None` if it is
    /// still generic/unresolved.
    pub(crate) fn predicate_operand_ty(
        &mut self,
        ty: &TypeRef,
        env: &HashMap<DefId, TyId>,
    ) -> Option<TyId> {
        if let TypeRefKind::Path { segments } = &ty.kind {
            if segments.len() == 1 && segments[0].args.is_empty() {
                if let Some(def) = self.res.def_of(ty.id) {
                    if self.defs.get(def).kind == DefKind::GenericParam {
                        return env.get(&def).copied();
                    }
                }
            }
        }
        let lowered = self.lower_type(ty);
        let lowered = self.cx.resolve(lowered);
        if !matches!(
            self.cx.kind(lowered),
            TyKind::Awaited(_)
                | TyKind::Param(_)
                | TyKind::Infer(_)
                | TyKind::Unknown
                | TyKind::Error
        ) {
            return Some(lowered);
        }
        if let TyKind::Param(def) = self.cx.kind(lowered).clone() {
            return env.get(&def).copied();
        }
        None
    }
}
