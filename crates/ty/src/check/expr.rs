//! The larger expression forms, extracted from `check_expr_inner` (CR-ty-14).
//!
//! Each method is one arm of `check_expr_inner`, moved verbatim; it re-destructures its
//! expression.

use super::*;

/// The variant name of an `is .Variant` target (Phase 03 rev 30).
pub(crate) fn dotted_variant(ty: &TypeRef) -> Option<String> {
    match &ty.kind {
        TypeRefKind::Path { segments }
            if segments.len() == 1 && segments[0].name.starts_with('.') =>
        {
            Some(segments[0].name[1..].to_string())
        }
        _ => None,
    }
}

impl<'a> Checker<'a> {
    /// An `is` runtime type test (Phases 03 and 52).
    ///
    /// One arm of `check_expr_inner`, moved verbatim (CR-ty-14).
    pub(crate) fn check_is_expr(&mut self, expr: &Expr) -> TyId {
        let ExprKind::Is { scrutinee, ty } = &expr.kind else {
            unreachable!("check_is_expr is called for its own expression kind");
        };
        let scrut_ty = self.check_expr(scrutinee);
        if let Some(name) = dotted_variant(ty) {
            let s = self.cx.resolve(scrut_ty);
            return match self.cx.kind(s).clone() {
                TyKind::Enum(enum_def, _) => {
                    self.check_variant_test(expr.id, scrutinee, scrut_ty, ty, enum_def, &name)
                }
                TyKind::Unknown | TyKind::Infer(_) | TyKind::Error | TyKind::Never => {
                    self.cx.bool()
                }
                _ => {
                    self.errors.push(
                        Diagnostic::error(
                            "E0301",
                            format!(
                                "`is .{name}` requires an enum scrutinee, but this is `{}`",
                                self.cx.display(s)
                            ),
                        )
                        .with_primary(scrutinee.span, "not an enum value"),
                    );
                    self.cx.bool()
                }
            };
        }
        if let Some(enum_def) = self.variant_test_target(ty) {
            let name = match &ty.kind {
                TypeRefKind::Path { segments } => segments[1].name.to_string(),
                _ => String::new(),
            };
            return self.check_variant_test(expr.id, scrutinee, scrut_ty, ty, enum_def, &name);
        }
        let target = self.lower_type(ty);
        let s = self.cx.resolve(scrut_ty);
        let t = self.cx.resolve(target);
        let sk = self.cx.kind(s).clone();
        let tk = self.cx.kind(t).clone();
        // Phase 03 §5.4g: the scrutinee of `is` must be a dynamic or
        // tag-carrying value (`unknown`, enum, optional, class,
        // interface, struct); a scalar such as `x is i32` with
        // `x: i32` has no runtime test to perform.
        let testable = match &sk {
            // An unresolved numeric literal has no runtime identity
            // test; a genuine type variable stays lenient for generics.
            TyKind::Infer(v) => !(self.cx.is_int_var(*v) || self.cx.is_float_var(*v)),
            _ => matches!(
                &sk,
                TyKind::Unknown
                    | TyKind::Enum(..)
                    | TyKind::Optional(..)
                    | TyKind::Class(..)
                    | TyKind::Interface(..)
                    | TyKind::Struct(..)
                    | TyKind::Param(_)
                    | TyKind::Never
                    | TyKind::Error
            ),
        };
        if !testable {
            self.errors.push(
                Diagnostic::error(
                    "E0301",
                    format!(
                        "`is` requires an unknown, enum, optional, class, interface, or struct scrutinee, but this is `{}` (a `Result` is taken apart with `match` or `if (let ...)`)",
                        self.cx.display(s)
                    ),
                )
                .with_primary(scrutinee.span, "not a runtime-testable value"),
            );
        }
        // A nested optional has two absent states a single `is` cannot tell
        // apart, so it is taken apart with `match` or `if (let ...)` (A03-19).
        if let TyKind::Optional(inner) = &sk {
            if matches!(self.cx.kind(self.cx.resolve(*inner)), TyKind::Optional(_)) {
                self.errors.push(
                    Diagnostic::error(
                        "E0301",
                        format!(
                            "`is` does not accept a nested optional, but this is `{}`",
                            self.cx.display(s)
                        ),
                    )
                    .with_primary(
                        scrutinee.span,
                        "take it apart with `match` or `if (let ...)`",
                    ),
                );
            }
        }
        let result = match (&sk, &tk) {
            (TyKind::Class(cdef, _), TyKind::Class(tdef, targs)) => {
                if is_subclass(&self.tables, *cdef, *tdef) {
                    // Phase 22 C5a: the same class with other base
                    // arguments is never the target (`D<i32> is B<i64>`).
                    match self.class_ancestor_args(s, *tdef) {
                        Some(inherited) => {
                            if inherited.consts != targs.consts {
                                // Symbolic terms can become equal after substitution;
                                // only unequal concrete values prove a negative test.
                                if inherited
                                    .consts
                                    .iter()
                                    .chain(targs.consts.iter())
                                    .all(|term| {
                                        matches!(term, crate::const_generic::ConstTerm::Value(_))
                                    })
                                {
                                    Some(false)
                                } else {
                                    None
                                }
                            } else {
                                self.iface_args_relation(&inherited.types, &targs.types)
                            }
                        }
                        None => Some(true),
                    }
                } else if is_subclass(&self.tables, *tdef, *cdef) {
                    None
                } else {
                    Some(false)
                }
            }
            (TyKind::Class(cdef, _), TyKind::Interface(idef, targs)) => {
                if implements_interface(&self.tables, *cdef, *idef) {
                    self.iface_target_relation(s, *idef, targs)
                } else {
                    None
                }
            }
            (TyKind::Struct(sdef, _), TyKind::Interface(idef, targs)) => {
                if implements_interface(&self.tables, *sdef, *idef) {
                    self.iface_target_relation(s, *idef, targs)
                } else {
                    Some(false)
                }
            }
            // Different interfaces are *not* statically disjoint: a value behind
            // one may implement the other, so that answer has to come from the
            // runtime identity (Phase 52 52C §46). Folding it to `false` was a
            // silent wrong answer; only the same interface is decidable here.
            // Phase 50 §3.4/P50-I4-R2: the same interface is decidable only when
            // its *arguments* agree — an `Iface<i32>` value is never an
            // `Iface<bool>` — so the comparison is argument-aware.
            (TyKind::Interface(a, sa), TyKind::Interface(b, tb)) => {
                if a == b {
                    self.iface_args_relation(sa.types(), tb.types())
                } else {
                    None
                }
            }
            // Phase 03 §5.7: an enum or optional tested against its own type is
            // true, and two different enums are never the same type (A03-19). A
            // different instantiation of the same enum stays undecided.
            (TyKind::Enum(sdef, _), TyKind::Enum(tdef, _)) => {
                if s == t {
                    Some(true)
                } else if sdef != tdef {
                    Some(false)
                } else {
                    None
                }
            }
            // D1: a struct has no hidden identity, so the test is static: the
            // same type (same definition and arguments) is true, anything else
            // (another struct, or another instantiation) is false.
            (TyKind::Struct(..), TyKind::Struct(..)) => Some(sk == tk),
            (TyKind::Optional(_), TyKind::Optional(_)) if s == t => Some(true),
            _ => None,
        };
        // Phase 52 52C (§46/§49): an interface value's *itable* identifies the
        // concrete type behind it — the trampolines are named per implementer —
        // so the test stays dynamic and the backends compare that pointer
        // against the candidates (§49's direction needs no representation
        // change). The candidates are the types that are an instance of the
        // target *and* implement the source interface, which the backends
        // compute; a candidate whose implementer is generic has a
        // per-instantiation table and never reaches here, because its
        // construction is already refused where the table would be named.
        if let Some(v) = result {
            self.is_static.insert(expr.id, v);
        }
        self.cx.bool()
    }

    /// A `try ... else ...` expression (Phase 05).
    ///
    /// One arm of `check_expr_inner`, moved verbatim (CR-ty-14).
    pub(crate) fn check_try_else_expr(&mut self, expr: &Expr) -> TyId {
        let ExprKind::TryElse { operand, residual } = &expr.kind else {
            unreachable!("check_try_else_expr is called for its own expression kind");
        };
        let operand_ty = self.check_expr(operand);
        let resolved = self.cx.resolve(operand_ty);
        let kind = self.cx.kind(resolved).clone();
        let (success, err_ty, is_result, valid) = match kind {
            TyKind::Result(ok, err) => (ok, Some(err), true, true),
            TyKind::Optional(inner) => (inner, None, false, true),
            _ => {
                self.errors.push(
                    Diagnostic::error(
                        "E0307",
                        "`try` requires a `Result<T,E>` or an optional `T?`",
                    )
                    .with_primary(
                        operand.span,
                        format!("found `{}`", self.cx.display(operand_ty)),
                    ),
                );
                (self.cx.error(), None, false, false)
            }
        };
        self.check_try_residual(residual, success, err_ty, is_result, valid, expr.span)
    }

    /// A closure expression (Phase 17).
    ///
    /// One arm of `check_expr_inner`, moved verbatim (CR-ty-14).
    pub(crate) fn check_closure_expr(&mut self, expr: &Expr) -> TyId {
        let ExprKind::Closure { params, body, .. } = &expr.kind else {
            unreachable!("check_closure_expr is called for its own expression kind");
        };
        let mut param_tys = Vec::new();
        self.refinements.push(HashMap::new());
        for param in params {
            let ty = if matches!(param.ty.kind, TypeRefKind::Error) {
                // An unannotated closure parameter may have been seeded
                // from an expected function type (contextual inference,
                // Phase 48 I4 `map_error` mapper); otherwise unknown.
                match self
                    .res
                    .def_of(param.id)
                    .and_then(|def| self.local_types.get(&def).copied())
                {
                    Some(seeded) => seeded,
                    None => self.cx.unknown(),
                }
            } else {
                self.lower_type(&param.ty)
            };
            if let Some(def) = self.res.def_of(param.id) {
                self.local_types.insert(def, ty);
                // The closure signature defaults to read. Enforce that access
                // on the binding as well, including projected write arguments.
                let access = param.access.unwrap_or(Access::Read);
                self.tables.binding_access.insert(def, Some(access));
                if access == Access::Read {
                    self.read_bindings.insert(def);
                    self.explicit_read_bindings.insert(def);
                }
            }
            param_tys.push(ty);
        }
        let ret = self.cx.fresh();
        self.ret_stack.push(ret);
        let enclosing_loops = std::mem::replace(&mut self.loop_depth, 0);
        let enclosing_pf = self.parallel_for_base.take();
        let body_ty = self.check_block(body);
        self.loop_depth = enclosing_loops;
        self.parallel_for_base = enclosing_pf;
        self.ret_stack.pop();
        self.cx.unify(ret, body_ty);
        self.refinements.pop();
        let param_access: Vec<Access> = params
            .iter()
            .map(|p| p.access.unwrap_or(Access::Read))
            .collect();
        self.cx.mk(TyKind::Func(FnSig {
            abi: FunctionAbi::Internal,
            params: param_tys,
            param_access,
            ret,
            generics: Vec::new(),
        }))
    }

    // A component store writes the whole vector back to the originating
    // place. Compare physical lane numbers, including rgba aliases.
    fn check_vector_store(&mut self, target: &Expr) {
        let mut part = target;
        while let ExprKind::Field { base, .. } | ExprKind::Index { base, .. } = &part.kind {
            let Some(base_ty) = self.types.get(&base.id) else {
                break;
            };
            if matches!(self.cx.kind(self.cx.resolve(*base_ty)), TyKind::Matrix(..)) {
                part = base;
                break;
            }
            let TyKind::Vector(_, n) = self.cx.kind(self.cx.resolve(*base_ty)) else {
                break;
            };
            if let ExprKind::Field { name, .. } = &part.kind {
                if let Some(lanes) = vec_swizzle_lanes(name.as_ref(), *n) {
                    if lanes
                        .iter()
                        .enumerate()
                        .any(|(i, lane)| lanes[..i].contains(lane))
                    {
                        self.errors.push(
                            Diagnostic::error("E3004", "repeated lane in a swizzle assignment")
                                .with_primary(part.span, "each destination lane must be unique"),
                        );
                    }
                }
            }
            part = base;
        }
        if part.id != target.id
            && self
                .place_root_def(part)
                .is_some_and(|def| self.read_bindings.contains(&def))
        {
            self.errors.push(
                Diagnostic::error(
                    "E1001",
                    "cannot mutate a vector or matrix through read access",
                )
                .with_primary(target.span, "this value is read-only"),
            );
        }
    }

    /// An assignment or compound assignment (Phases 03, 40, 45, 47 and 54).
    ///
    /// One arm of `check_expr_inner`, moved verbatim (CR-ty-14).
    pub(crate) fn check_assign_expr(&mut self, expr: &Expr) -> TyId {
        let ExprKind::Assign { target, value, op } = &expr.kind else {
            unreachable!("check_assign_expr is called for its own expression kind");
        };
        let target_ty = self.check_expr(target);
        let value_ty = self.check_expr(value);
        if self
            .place_root_def(target)
            .is_some_and(|def| self.read_alias_components.contains_key(&def))
        {
            if let ExprKind::Field { base, .. } | ExprKind::Index { base, .. } = &target.kind {
                if self.expr_is_read_alias(base) {
                    self.errors.push(
                        Diagnostic::error("E1001", "cannot mutate through a read view")
                            .with_primary(target.span, "this component is read-only"),
                    );
                }
            }
        }
        // Phase 40 §7 rev 9 (E4009): writing a field of a
        // `@trusted_access` struct outside its defining module and
        // outside `trusted` is rejected; reading stays free.
        self.reject_trusted_access_place_write(target);
        // Phase 40 P40.4.10: an assignment's value is owned, so a live
        // `@fixed_address` place is moved into the target.
        self.reject_fixed_address_move(value, value_ty);
        // Phase 54 §2.7 item 2 / rev 5: an assignment's value is owned.
        self.reject_consuming_element_move(value, value.span);
        // An access-qualified tuple element is stored through as its inner type; a
        // `read` element is not mutable (E1001, as a store through a `read` access).
        let target_ty = match self.cx.kind(self.cx.resolve(target_ty)).clone() {
            TyKind::PackElement(inner, code) => {
                if code == 1 {
                    self.errors.push(
                        Diagnostic::error("E1001", "cannot mutate through a `read` access")
                            .with_primary(target.span, "this element is `read`"),
                    );
                }
                inner
            }
            _ => target_ty,
        };
        // A compound update has the shape of its binary result. A scalar
        // RHS may broadcast, but a matrix-vector product cannot replace a matrix.
        if let Some(op) = op.filter(|_| {
            matches!(
                self.cx.kind(self.cx.resolve(target_ty)),
                TyKind::Vector(..) | TyKind::Matrix(..)
            )
        }) {
            self.reject_binop_for_type(op, target_ty, expr.span);
            let result = self
                .check_matrix_binop(op, target_ty, value_ty, expr.span, target.span, value.span)
                .or_else(|| {
                    self.check_vector_binop(target_ty, value_ty, expr.span, target.span, value.span)
                });
            if let Some(result) = result {
                self.expect(target_ty, result, expr.span);
            }
        } else {
            self.expect_coerce_value(value, value_ty, target_ty, expr.span);
        }
        self.check_vector_store(target);
        // Phase 41 rev 12 (P41.3.7): a view owns nothing, so storing it into a
        // place would leave the place and the view's owner destroying one value.
        self.reject_view_into_owner(value, target_ty, "this place");
        // Phase 54 rev 17 (54-B1): a view of a literal `[T]` temporary stored into
        // a place (a local, a field or an element) outlives the statement that owns
        // the array; a named owner's view is a legal loan.
        if matches!(self.cx.kind(self.cx.resolve(target_ty)), TyKind::Slice(_))
            && self.expr_carries_literal_loan(value)
        {
            self.reject_literal_loan_escape(value, "an assignment");
        }
        let target_def = if let ExprKind::Path(_) = &target.kind {
            self.res.def_of(target.id)
        } else {
            None
        };
        // Phase 03 §5.5b (E0305): `lhs` must be a **mutable place** — a
        // binding (`Path`), or a field/index reached from one. A literal,
        // a call, an arithmetic expression, … is not a place at all, and
        // neither is a field/index whose **base** is not a place:
        // `p.get()[0] = v` projects from a value (a `read` view), so it
        // names no storage (P06.5.2 `place_of`). It used to pass the
        // checker and be refused later by MIR as the internal E9002
        // (with no source span).
        // E4110 (Phase 41 rev 9, BLK-3): a store through a `-> write T`
        // result is refused; it replaces E0305 for a call-rooted target.
        let write_return_store = self.is_write_return_rooted(target);
        if write_return_store {
            self.reject_write_return_store(target.span);
        }
        if !self.is_assignable_place(target) && !write_return_store {
            self.errors.push(
                Diagnostic::error("E0305", "this expression is not an assignable place")
                    .with_primary(
                        target.span,
                        "the target of an assignment must be a mutable place",
                    ),
            );
        }
        // Phase 03 §7 (E0305): a `const` is an immutable binding. The
        // assignment used to be accepted and silently dropped (the program
        // printed the old value on both backends).
        // A field or element of an aggregate `const` is the constant's storage
        // too (A42-09), so the root of the place decides.
        if let Some(def) = self.place_root_def(target) {
            if self.defs.get(def).kind == DefKind::Const {
                self.errors.push(
                    Diagnostic::error(
                        "E0305",
                        format!(
                            "cannot assign to the constant `{}`",
                            self.defs.get(def).name
                        ),
                    )
                    .with_primary(target.span, "constants are immutable"),
                );
            }
        }
        // Phase 03 §5.5b (rev 27, A09-11): a `read` binding is not a mutable place.
        if let Some(def) = target_def {
            if self.read_bindings.contains(&def) {
                self.errors.push(
                    Diagnostic::error(
                        "E0305",
                        format!(
                            "cannot assign to the `read` binding `{}`",
                            self.defs.get(def).name
                        ),
                    )
                    .with_primary(target.span, "a `read` binding is read-only"),
                );
            }
        }
        // Phase 47 §21 (increment E): an update of a `let reduce`
        // binding is a combine of its declared operator, not an ordinary
        // write (E4709).
        if let Some(def) = target_def {
            if self.reducers.contains_key(&def) {
                self.check_reduce_update(def, target, value, *op, expr.span);
            }
        }
        // Phase 40 §7 (E4012): a local assigned the address of a frame local carries it.
        if let Some(def) = target_def {
            if self.is_stack_address(value) {
                self.stack_address_locals.insert(def);
            }
        }
        self.track_struct_data_assign(target_def, value, value_ty, target_ty);
        self.record_read_alias_assignment(target, value);
        self.invalidate_refinement(target);
        self.cx.unit()
    }

    pub(crate) fn check_expr_inner(&mut self, expr: &Expr) -> TyId {
        match &expr.kind {
            ExprKind::Literal(lit) => {
                if let Literal::Int { raw, base } = lit {
                    self.integer_literals
                        .push((expr.id, raw.clone(), *base, expr.span));
                }
                self.check_literal(lit)
            }
            ExprKind::Path(_) => self.check_path(expr),
            ExprKind::Binary { op, lhs, rhs } => {
                self.warn_unknown_target_value(*op, lhs, rhs);
                self.check_binary(expr.id, *op, lhs, rhs, expr.span)
            }
            ExprKind::Unary { op, operand } => self.check_unary(*op, operand, expr.span),
            ExprKind::Call { callee, args } => {
                let ty = self.check_call(callee, args, expr.span, expr.id);
                // The selected method is a use of its declaration; the callee's
                // field name is the exact identifier (LSP F0a).
                if let ast::ExprKind::Field { name_span, .. } = &callee.kind {
                    let use_def = self
                        .method_calls
                        .get(&expr.id)
                        .copied()
                        .or_else(|| self.method_use_defs.get(&expr.id).copied());
                    if let Some(def) = use_def {
                        self.field_accesses.push(resolve::UseSite {
                            def,
                            node: expr.id,
                            span: *name_span,
                            exact: true,
                            kind: resolve::UseKind::Method,
                            via_alias: false,
                        });
                    }
                }
                ty
            }
            // S16: the argument mark is a spelling, not a type; the value is
            // what gets a type. The mark itself is compared with the callee's
            // declared access in `check_arg_coerced`.
            ExprKind::Arg { value, .. } => self.check_expr(value),
            ExprKind::TypeRef(_) => {
                self.errors.push(
                    Diagnostic::error(
                        "E3512",
                        "a type cannot be used as a value; use `Type.member(Ã¢â‚¬Â¦)` or `Type.Property`",
                    )
                    .with_primary(expr.span, "type used as a value"),
                );
                self.cx.error()
            }
            ExprKind::Field {
                base,
                name,
                name_span,
            } => self.check_field(base, name, expr.span, *name_span, expr.id),
            ExprKind::Index { base, index } => self.check_index(base, index, expr.span, expr.id),
            ExprKind::Projection { base, handle } => self.check_projection(base, handle, expr.id),
            ExprKind::StructLit { path, fields, .. } => {
                self.check_struct_literal(path, fields, expr)
            }
            ExprKind::VariantStructLit {
                base,
                variant,
                variant_span,
                fields,
            } => self.check_variant_struct_lit(base, variant, *variant_span, fields, expr),
            // A leading-`.` contextual enum value (Phase 51 Ã‚Â§7.1) has no type of
            // its own: the type its position expects is what resolves it, at the
            // coercion funnels (`expect_coerce_value` / `check_arg_coerced`, through
            // which every expected-type site routes). One that no expectation
            // reaches is E0306 at `finish`.
            ExprKind::ContextualVariant { name, .. } => {
                self.contextual_values
                    .push((expr.id, name.clone(), expr.span));
                self.cx.unknown()
            }
            ExprKind::Template { parts } => {
                for part in parts {
                    if let TemplatePart::Interp(inner) = part {
                        let t = self.check_expr(inner);
                        // Strings, primitives, and structural aggregates of
                        // stringable values interpolate (Phases 7/8 rev 4,
                        // Ã‚Â§4.8/Ã‚Â§5.10); anything else Ã¢â‚¬â€ including an
                        // unconstrained generic parameter Ã¢â‚¬â€ is rejected at
                        // the template definition, before monomorphization
                        // can emit an unsupported value.
                        if !self.is_stringable(t, 0) {
                            self.errors.push(
                                Diagnostic::error(
                                    "E0313",
                                    "this value has no textual form; only strings, primitives, \
                                     and aggregates of stringable values can be interpolated",
                                )
                                .with_primary(inner.span, "not stringable"),
                            );
                        }
                    }
                }
                self.cx.str()
            }
            ExprKind::Is { .. } => self.check_is_expr(expr),
            ExprKind::TryElse { .. } => self.check_try_else_expr(expr),
            // Phase47 rev81: Task<T> is consumed to T; ready values stay identities.
            // Generic await outputs remain projections until substitution.
            ExprKind::Await(operand) => {
                if matches!(
                    self.structured_scopes.last(),
                    Some(StructuredScope::Parallel)
                ) {
                    self.errors.push(
                        Diagnostic::error(
                            "E4706",
                            "`await` is not permitted directly inside a CPU parallel region",
                        )
                        .with_primary(
                            expr.span,
                            "suspension does not mix with execution-slot-local state",
                        ),
                    );
                }
                let ty = self.check_expr(operand);
                crate::await_output(&mut self.cx, &self.tables, ty)
            }
            ExprKind::Move(operand) => {
                let t = self.check_expr(operand);
                self.reject_foreign_global_move(operand);
                // Obligation: a live `@fixed_address` value is never moved (E4010).
                if type_properties_of(&self.cx, &self.tables, &self.struct_instances, t)
                    .fixed_address
                {
                    self.errors.push(
                        Diagnostic::error("E4010", "a live `@fixed_address` value cannot be moved")
                            .with_primary(operand.span, "fixed-address value"),
                    );
                    return self.cx.error();
                }
                t
            }
            ExprKind::Closure { .. } => {
                let depth = std::mem::take(&mut self.structural_depth);
                let ty = self.check_closure_expr(expr);
                self.structural_depth = depth;
                ty
            }
            ExprKind::Tuple(elems) => {
                // `()` is the unit value: the empty tuple type is not otherwise
                // observable, and a unit-payload success needs a spelling
                // (`Ok(())` for `Result<void, E>`, Ã‚Â§6.3's `Flush`).
                if elems.is_empty() {
                    return self.cx.unit();
                }
                let mut tys: Vec<TyId> = Vec::with_capacity(elems.len());
                for e in elems {
                    let t = self.check_expr(e);
                    // Phase 40 P40.4.10: a tuple field owns its value, so a
                    // live `@fixed_address` element is moved into the tuple.
                    self.reject_fixed_address_move(e, t);
                    // Phase 54 Ã‚Â§2.7 item 2 / rev 5: a tuple field owns its value.
                    self.reject_consuming_element_move(e, e.span);
                    tys.push(t);
                }
                self.cx.mk(TyKind::Tuple(tys))
            }
            ExprKind::Array(elems) => {
                let elem = self.cx.fresh();
                let mut first: Option<TyId> = None;
                for e in elems {
                    let t = self.check_expr(e);
                    // Phase 40 P40.4.10: an array element owns its value, so a
                    // live `@fixed_address` element is moved into the array.
                    self.reject_fixed_address_move(e, t);
                    // Phase 54 Ã‚Â§2.7 item 2 / rev 5: an array element owns its value.
                    self.reject_consuming_element_move(e, e.span);
                    if self.cx.unify(t, elem) {
                        if first.is_none() {
                            first = Some(t);
                        }
                    } else if let Some(f) = first {
                        // Heterogeneous elements: a contextual
                        // interface-element slice target may still claim
                        // this literal (Phase 27 rev 3, G08); otherwise
                        // `finish` reports E0301.
                        self.hetero_arrays.push((expr.id, f, t, e.span));
                    } else {
                        first = Some(t);
                    }
                }
                self.cx.mk(TyKind::OwnedSlice(elem))
            }
            // Phase 54 Ã‚Â§2.6 item 3 (P54.2.6.3): the repetition form `[value; N]`
            // evaluates `value` exactly once and yields `Array<T, N>`. The count
            // is a compile-time `usize`, and the element must be `Copyable`
            // (**E5411**, A54-17): every element is built from the one operand,
            // so a type that owns storage would be silently cloned N times.
            ExprKind::ArrayRepeat { value, count } => {
                let elem = self.check_expr(value);
                // Phase 40 P40.4.10: the repetition initializes each element
                // from the operand, so a live `@fixed_address` place is moved.
                self.reject_fixed_address_move(value, elem);
                // Phase 54 §2.6.3 (A54-17): decide the `Copyable` requirement
                // here. A bare type parameter is decided by the declaration's
                // `where` clause - the body is checked once, before any
                // substitution, so the bound is what makes the repetition legal;
                // without it the instantiation would be a hidden clone (A54-18).
                match self.cx.kind(self.cx.resolve(elem)).clone() {
                    TyKind::Infer(_) | TyKind::Unknown | TyKind::Error => {}
                    TyKind::Param(param_def) => {
                        let name = self.defs.get(param_def).name.clone();
                        let required = self
                            .current_callable
                            .and_then(|def| self.tables.where_clauses.get(&def))
                            .is_some_and(|clause| predicate_requires_copyable(clause, &name));
                        if !required {
                            self.errors.push(
                                Diagnostic::error(
                                    "E5411",
                                    format!(
                                        "the repetition form `[value; N]` requires a `Copyable` \
                                         element: `{name}` is not known to be `Copyable`"
                                    ),
                                )
                                .with_primary(value.span, "not known to be `Copyable`")
                                .with_note(Diagnostic::note(
                                    "add `where T.Copyable` to the declaration, or build the \
                                     elements with an element list",
                                )),
                            );
                        }
                    }
                    _ => {
                        if !type_copyable_of(&self.cx, &self.tables, &self.struct_instances, elem) {
                            let name = self.display_type(elem);
                            self.errors.push(
                                Diagnostic::error(
                                    "E5411",
                                    format!(
                                        "the repetition form `[value; N]` requires a `Copyable` \
                                         element: `{name}` is not `Copyable`"
                                    ),
                                )
                                .with_primary(value.span, "not `Copyable`")
                                .with_note(Diagnostic::note(
                                    "every element is built from this one operand; use an element \
                                     list for a type that owns storage",
                                )),
                            );
                        }
                    }
                }
                if let Some(def) = self
                    .res
                    .def_of(count.id)
                    .filter(|d| self.res.const_params.contains(d))
                {
                    return self.cx.mk(TyKind::Array(
                        elem,
                        crate::const_generic::ConstTerm::Param(def.0),
                    ));
                }
                match self.repeat_count(count) {
                    Some(n) => {
                        let term = crate::const_generic::ConstTerm::Value(
                            crate::const_generic::ConstValue::Usize(n),
                        );
                        self.cx.mk(TyKind::Array(elem, term))
                    }
                    None => {
                        self.errors.push(
                            Diagnostic::error(
                                "E5407",
                                "a `[value; N]` repetition count must be a compile-time \
                                 `usize` value",
                            )
                            .with_primary(count.span, "not a compile-time value"),
                        );
                        self.cx.error()
                    }
                }
            }
            ExprKind::Block(block) => self.check_block(block),
            // Phase 47 rev 64 (H1): every stage reads the lowered block.
            ExprKind::ParallelFor { lowered, .. } => self.check_expr(lowered),
            ExprKind::If { cond, then, els } => {
                let cond_ty = self.check_expr(cond);
                self.expect_condition(cond_ty, cond.span);
                self.note_static_if(cond);
                let refinement = self.narrowing_from_cond(cond);
                self.refinements.push(refinement);
                let then_ty = self.check_block(then);
                self.refinements.pop();
                match els {
                    Some(els) => {
                        let else_ty = self.check_expr(els);
                        // The two branches must agree: the `if` is an expression
                        // of the unified branch type. This used to discard the
                        // `unify` result, so a branch without a value (a `Unit`
                        // block) silently typed the whole `if` `Unit`.
                        self.expect(then_ty, else_ty, els.span);
                        self.cx.resolve(then_ty)
                    }
                    None => self.cx.unit(),
                }
            }
            // Phase 46 Ã‚Â§2 (P46.2.u7): a `match` in expression position. The arms
            // share the coverage engine with the statement form; the expression's
            // type is the unified arm-body type.
            ExprKind::Match { scrutinee, arms } => {
                let scrut_ty = self.check_expr(scrutinee);
                let mut result: Option<TyId> = None;
                for arm in arms {
                    let positive = !matches!(arm.pat.kind, PatKind::None);
                    self.refinements.push(HashMap::new());
                    self.check_pattern_read(&arm.pat, scrut_ty, positive, Some(scrutinee), false);
                    self.check_ambiguous_variant_binding(&arm.pat, scrut_ty);
                    if let Some(guard) = &arm.guard {
                        let guard_ty = self.check_expr(guard);
                        self.expect_condition(guard_ty, guard.span);
                    }
                    let arm_ty = self.check_block(&arm.body);
                    result = Some(match result {
                        None => arm_ty,
                        Some(prev) => {
                            self.expect(prev, arm_ty, arm.body.span);
                            prev
                        }
                    });
                    self.refinements.pop();
                }
                self.check_match_exhaustive(scrut_ty, arms, expr.span);
                result.unwrap_or_else(|| self.cx.unit())
            }
            ExprKind::ResultCtor { is_ok, value } => {
                let value_ty = self.check_expr(value);
                // Phase 40 P40.4.10: a constructor payload owns its value.
                self.reject_fixed_address_move(value, value_ty);
                // Phase 54 Ã‚Â§2.7 item 2 / rev 5: a constructor payload owns its value.
                self.reject_consuming_element_move(value, value.span);
                if *is_ok {
                    let err = self.cx.fresh();
                    self.cx.mk(TyKind::Result(value_ty, err))
                } else {
                    let ok = self.cx.fresh();
                    self.cx.mk(TyKind::Result(ok, value_ty))
                }
            }
            ExprKind::Range {
                start,
                end,
                inclusive,
            } => {
                let operand = self.cx.fresh();
                if let Some(start) = start {
                    let t = self.check_expr(start);
                    self.require_range_bound(t, start.span);
                    self.cx.unify(t, operand);
                }
                if let Some(end) = end {
                    let t = self.check_expr(end);
                    self.require_range_bound(t, end.span);
                    self.cx.unify(t, operand);
                }
                // Phase 50 Ã‚Â§3.3: the six sugar forms are distinct types. The
                // **bound descriptors** (`..end`/`..=end`/`..`) are not
                // iterable on their own (**E2401**, never an implicit start),
                // so a start-less range carries a descriptor kind rather than
                // collapsing onto the iterable bounded form.
                match (start, end) {
                    (None, Some(_)) => self.cx.mk(TyKind::RangeTo(operand, *inclusive)),
                    (None, None) => self.cx.mk(TyKind::RangeFull),
                    // The open-start form carries only its start; its iteration
                    // runs to the element type's domain maximum (Ã‚Â§3.3).
                    (Some(_), None) => self.cx.mk(TyKind::RangeFrom(operand)),
                    _ => self.cx.mk(TyKind::Range(operand, *inclusive)),
                }
            }
            ExprKind::Assign { .. } => self.check_assign_expr(expr),
            ExprKind::Error => self.cx.error(),
        }
    }

    fn check_path(&mut self, expr: &Expr) -> TyId {
        let ExprKind::Path(_) = &expr.kind else {
            return self.cx.error();
        };
        let Some(def) = self.res.def_of(expr.id) else {
            return self.cx.error();
        };
        self.check_self_use(expr, def);
        // Phase 55 §2.1 item 3: a field handle is not a value. Its only uses are
        // a member (`f.name`, `f.index`, `f.Type`, `f.has_attr(..)`) and the
        // operand of a projection, and neither reaches here.
        if self.res.field_handles.contains(&def) {
            let name = self.defs.get(def).name.clone();
            self.errors.push(
                Diagnostic::error(
                    "E5501",
                    format!(
                        "`{name}` is a field handle, not a value; use `{name}.name`, \
                         `{name}.index`, `{name}.Type` or `e.({name})`"
                    ),
                )
                .with_primary(expr.span, "a handle cannot be used as a value"),
            );
            return self.cx.error();
        }
        // Phase 02 Ã‚Â§7 (E0205): a *type* name is not a value. `i32`, an enum `E` or
        // a struct `P` in a value position used to resolve to the type itself and
        // pass silently (a struct name even resolved to the struct's type, so
        // `P + 1` was accepted). A `Path` that is a *call callee* never reaches
        // here Ã¢â‚¬â€ `check_call` resolves it through `def_of` Ã¢â‚¬â€ so the constructor
        // spellings `P(Ã¢â‚¬Â¦)`, `Some(Ã¢â‚¬Â¦)` and `E.Variant` are unaffected.
        //
        // `DefKind::Param` names a **value** parameter (`self`, a method
        // argument Ã¢â‚¬â€ `check_path` reads it from `local_types`), so it is only a
        // type here when it is *not* in `local_types`. A generic parameter is
        // `DefKind::GenericParam` (the checker's `bind_generics` allocates it),
        // which `is_type_def_kind` does not cover because the type-receiver form
        // `T.member()` uses it Ã¢â‚¬â€ so it is added here.
        // Phase 55 §2.3 item 1: an item set is not a value. Its only uses are
        // `name.count` (item 3) and `for item … of name` (item 4).
        if self.defs.get(def).kind == DefKind::BuildInput {
            let name = self.defs.get(def).name.clone();
            self.errors.push(
                Diagnostic::error(
                    "E5506",
                    format!("`{name}` is an item set, not a value; use `{name}.count`"),
                )
                .with_primary(expr.span, "an item set cannot be used as a value")
                .with_note(Diagnostic::note(format!(
                    "`{name}.count` is the number of members"
                ))),
            );
            return self.cx.error();
        }
        // Phase 41 rev 13 (BLK-3 slice 1): a function that returns a place has no
        // function-value type (`function(..): T` says nothing of the place ABI), so
        // naming one as a value is refused. A call never reaches here: `check_call`
        // resolves its callee through `def_of`.
        if crate::tables::returns_place(&self.cx, &self.tables, def) {
            self.errors.push(
                Diagnostic::error(
                    "E4110",
                    "a function that returns a place (`-> write T`) cannot be used as a value",
                )
                .with_primary(expr.span, "call it and bind the result with `let write`"),
            );
            return self.cx.error();
        }
        // Phase 55 §2.3 items 5-6: an item handle. When the member is a function
        // the handle denotes that function - it MAY be called and used as a
        // function value - and otherwise it is not a value.
        if self.res.item_handles.contains(&def) {
            let name = self.defs.get(def).name.clone();
            let Some(context) = self.item_context(def) else {
                return self.cx.error();
            };
            if context.member.kind != ItemMemberKind::Function {
                self.errors.push(
                    Diagnostic::error(
                        "E5501",
                        format!(
                            "`{name}` is an item handle, not a value; the current member `{}` \
                             is not a function",
                            context.member.name
                        ),
                    )
                    .with_primary(expr.span, "a handle cannot be used as a value")
                    .with_note(Diagnostic::note(
                        "a handle has `name`, `IsFunction`, `IsType` and `Type`",
                    )),
                );
                return self.cx.error();
            }
            let mut sig = self
                .tables
                .fn_sigs
                .get(&context.member.def)
                .cloned()
                .unwrap_or(FnSig {
                    abi: FunctionAbi::Internal,
                    param_access: Vec::new(),
                    params: Vec::new(),
                    ret: TyId(0),
                    generics: Vec::new(),
                });
            if let Some(abi) = self.tables.extern_fn_abis.get(&context.member.def) {
                sig.abi = *abi;
            }
            // A function item is not a first-class value yet (E4924), exactly as
            // for a named function; a `meta function` is folded and is exempt.
            if !self.res.meta_fns.contains(&context.member.def) && sig.abi == FunctionAbi::Internal
            {
                self.fn_item_uses.push((expr.id, expr.span));
            }
            return self.cx.mk(TyKind::Func(sig));
        }
        let kind = self.defs.get(def).kind;
        let is_value_param = kind == DefKind::Param && self.local_types.contains_key(&def);
        if (is_type_def_kind(kind) || kind == DefKind::GenericParam) && !is_value_param {
            self.errors.push(
                Diagnostic::error(
                    "E0205",
                    format!("`{}` is a type, not a value", self.defs.get(def).name),
                )
                .with_primary(expr.span, "a type name cannot be used as a value"),
            );
            return self.cx.error();
        }
        for scope in self.refinements.iter().rev() {
            if let Some(&ty) = scope.get(&def) {
                return ty;
            }
        }
        match self.defs.get(def).kind {
            DefKind::Local | DefKind::Param | DefKind::Static => self
                .local_types
                .get(&def)
                .copied()
                .unwrap_or_else(|| self.cx.error()),
            DefKind::Fn => {
                let mut sig = self.tables.fn_sigs.get(&def).cloned().unwrap_or(FnSig {
                    abi: FunctionAbi::Internal,
                    param_access: Vec::new(),
                    params: Vec::new(),
                    ret: TyId(0),
                    generics: Vec::new(),
                });
                // Phase 49 Ã‚Â§2.6: a function item has the calling-convention type
                // identity of its declaration.
                if let Some(abi) = self.tables.extern_fn_abis.get(&def) {
                    sig.abi = *abi;
                }
                // A function item is not a first-class value yet; record the
                // use so `finish` can reject it unless it is a call callee
                // (a `meta function` is folded at compile time and is exempt).
                // Phase 49 Ã‚Â§2.6: an `extern(C)`/`extern(native)` function item
                // materializes as its function-pointer value, so it is *not* an
                // E4924 use; only an Internal-ABI (ordinary/closure) function
                // item remains non-materializable.
                if !self.res.meta_fns.contains(&def) && sig.abi == FunctionAbi::Internal {
                    self.fn_item_uses.push((expr.id, expr.span));
                }
                self.cx.mk(TyKind::Func(sig))
            }
            DefKind::Struct => self.tables.struct_tys.get(&def).copied().unwrap_or(TyId(0)),
            DefKind::Enum => self.tables.enum_tys.get(&def).copied().unwrap_or(TyId(0)),
            // A `const` reference takes the constant's declared type
            // (Phase 42, Layer B); its value folds during HIR lowering.
            DefKind::Const => self.tables.const_tys.get(&def).copied().unwrap_or(TyId(0)),
            // A global reference takes the global's storage type (Phase 45).
            DefKind::Global => self.tables.global_tys.get(&def).copied().unwrap_or(TyId(0)),
            // An item set is not a value: `check_path` reports **E5506**, so
            // this arm is only reached defensively.
            DefKind::BuildInput => self.cx.error(),
            DefKind::BuiltinFn => {
                let param = self.cx.unknown();
                let ret = self.cx.unit();
                let sig = FnSig {
                    abi: FunctionAbi::Internal,
                    param_access: Vec::new(),
                    params: vec![param],
                    ret,
                    generics: Vec::new(),
                };
                self.cx.mk(TyKind::Func(sig))
            }
            DefKind::BuiltinVariant if self.defs.get(def).name.as_ref() == "none" => {
                let inner = self.cx.fresh();
                self.cx.mk(TyKind::Optional(inner))
            }
            // `undefined`: the `Uninitialized` lifecycle state (Phase 45). Its
            // type is the expected type of the context; an unconstrained use
            // is reported as E0306 from `finish`.
            DefKind::BuiltinVariant if self.defs.get(def).name.as_ref() == "undefined" => {
                self.cx.fresh()
            }
            // A user variant is not a value in scope: it is written `Enum.Variant`
            // or with the leading-`.` shorthand (Phase 46 rev 18). A bare name
            // silently became the error type before, which later surfaced as a
            // codegen failure with no diagnostic at the use.
            DefKind::Variant => {
                let name = self.defs.get(def).name.to_string();
                self.errors.push(
                    Diagnostic::error(
                        "E0201",
                        format!("cannot use variant `{name}` as a value on its own"),
                    )
                    .with_primary(expr.span, "write `Enum.Variant` or `.Variant`"),
                );
                self.cx.error()
            }
            // S01: `Ok`/`Err` are constructors that take a payload; a bare name is not a value.
            DefKind::BuiltinVariant if matches!(self.defs.get(def).name.as_ref(), "Ok" | "Err") => {
                let name = self.defs.get(def).name.to_string();
                self.errors.push(
                    Diagnostic::error(
                        "E0201",
                        format!("cannot use constructor `{name}` as a value on its own"),
                    )
                    .with_primary(expr.span, format!("write `{name}(value)`")),
                );
                self.cx.error()
            }
            _ => self.cx.error(),
        }
    }
}
