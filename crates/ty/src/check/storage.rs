//! storage.
//!
//! Extracted verbatim from `check.rs` (CR-ty-14); the methods are one
//! coherent group and stay inherent methods on `Checker`.

use super::*;

impl<'a> Checker<'a> {
    /// Validates `ConstEligible<T>` at a `const` declaration site (Phase 45,
    /// **E4503**).
    pub(crate) fn check_const_eligibility(&mut self, decl: &ConstDecl, ty: TyId) {
        if let Some(reason) =
            const_ineligible_reason_of(&self.cx, &self.tables, &self.struct_instances, ty)
        {
            self.errors.push(
                Diagnostic::error(
                    "E4503",
                    format!("`const` type is not `ConstEligible`: {}", reason.reason()),
                )
                .with_primary(decl.name_span, "not const-eligible"),
            );
        }
    }

    /// Validates a block-scope `const NAME: T = e;` (Phase 45 rev 19). It is an immutable
    /// binding whose initializer must fold at compile time: no initializer or `undefined`
    /// is **E4501**, a type that is not `ConstEligible` is **E4503**, and an initializer
    /// that is not a compile-time constant is **E4213** (plus **E4502** when it needs
    /// runtime execution). The initializer may use literals, arithmetic and module
    /// `const`s; it cannot name another local `const`.
    pub(crate) fn check_local_const(
        &mut self,
        name: &Symbol,
        init: Option<&Expr>,
        ty: TyId,
        stmt: &Stmt,
    ) {
        if let Some(reason) =
            const_ineligible_reason_of(&self.cx, &self.tables, &self.struct_instances, ty)
        {
            self.errors.push(
                Diagnostic::error(
                    "E4503",
                    format!("`const` type is not `ConstEligible`: {}", reason.reason()),
                )
                .with_primary(stmt.span, "not const-eligible"),
            );
        }
        let Some(init) = init else {
            self.errors.push(
                Diagnostic::error("E4501", "a `const` requires an initializer")
                    .with_primary(stmt.span, "missing constant initializer"),
            );
            return;
        };
        let range_errors_before = self.const_range_errors;
        self.layer_b_depth += 1;
        let folded = self.eval_const_expr(init, &HashMap::new(), Some(ty));
        self.layer_b_depth -= 1;
        match folded {
            Some((_, ConstVal::Undef)) => {
                self.errors.push(
                    Diagnostic::error("E4501", "`const` can never be `undefined`")
                        .with_primary(init.span, "not a definite value"),
                );
            }
            Some((_, value)) => {
                if !self.const_fits(&value, ty) {
                    if let Some(integer_ty) = self.out_of_range_folded_integer_type(&value, ty) {
                        self.report_folded_integer_range(integer_ty, init.span);
                    } else {
                        self.errors.push(
                            Diagnostic::error(
                                "E4213",
                                format!(
                                    "the initializer of `{name}` does not fit its declared type"
                                ),
                            )
                            .with_primary(init.span, "not a compile-time constant of this type"),
                        );
                    }
                }
            }
            None => {
                if self.const_range_errors == range_errors_before {
                    self.errors.push(
                        Diagnostic::error(
                            "E4213",
                            "the constant initializer is not a compile-time constant",
                        )
                        .with_primary(init.span, "not a constant expression"),
                    );
                    if self.expr_requires_runtime(init) {
                        self.errors.push(
                            Diagnostic::error(
                                "E4502",
                                "the constant initializer requires runtime execution",
                            )
                            .with_primary(init.span, "not constructible at compile time"),
                        );
                    }
                }
            }
        }
    }

    /// Validates and folds a local `static let` binding (Phase 45). A local
    /// static is program storage whose value must be constructible without
    /// runtime execution (**E4502**); a `@fixed_address` attribute, a
    /// `@fixed_address` type, or a `NeedsDrop` type is **E4510**.
    pub(crate) fn check_local_static(
        &mut self,
        name: &Symbol,
        init: Option<&Expr>,
        ty: TyId,
        attributes: &[Attribute],
        stmt: &Stmt,
    ) {
        let def = self.res.def_of(stmt.id);
        // `@fixed_address`/`static` conflation (Phase 45, E4510).
        if let Some(attr) = attributes
            .iter()
            .find(|a| a.path.as_ref() == "fixed_address")
        {
            self.errors.push(
                Diagnostic::error(
                    "E4510",
                    "`@fixed_address` cannot be combined with `static`; the two are orthogonal",
                )
                .with_primary(attr.span, "attribute/`static` conflation"),
            );
        }
        // Storage type must be `ConstEligible<T>` (Phase 45, E4510).
        if let Some(reason) =
            const_ineligible_reason_of(&self.cx, &self.tables, &self.struct_instances, ty)
        {
            self.errors.push(
                Diagnostic::error(
                    "E4510",
                    format!(
                        "the local static `{name}` is not valid storage: {}",
                        reason.local_static_reason()
                    ),
                )
                .with_primary(stmt.span, "not valid local-static storage"),
            );
        }
        let Some(init) = init else {
            // No initializer: `Uninitialized` program storage, equivalent to
            // `= undefined` (design §5/§13, Phase 45 increment 4). The slot
            // is folded as `ConstVal::Undef` and materialized zero-filled.
            if let Some(def) = def {
                self.tables.local_static_values.insert(def, ConstVal::Undef);
            }
            return;
        };
        let range_errors_before = self.const_range_errors;
        match self.eval_storage_init(init, &HashMap::new(), Some(ty)) {
            Some((_value_ty, value)) => {
                // Scalar, `string`, and aggregate contents (Phase 45
                // increment 8); `undefined` is compile-time-constructible
                // for any storage type and materializes zero-filled.
                if self.const_fits(&value, ty) {
                    if let Some(def) = def {
                        self.tables.local_static_values.insert(def, value);
                    }
                } else if let Some(integer_ty) = self.out_of_range_folded_integer_type(&value, ty) {
                    self.report_folded_integer_range(integer_ty, init.span);
                } else {
                    self.errors.push(
                        Diagnostic::error(
                            "E4502",
                            "the local-static initializer requires runtime execution",
                        )
                        .with_primary(init.span, "not constructible at compile time")
                        .with_note(Diagnostic::note(
                            "only compile-time scalar, `string`, and aggregate initializers are \
                             supported",
                        )),
                    );
                }
            }
            None => {
                if self.const_range_errors == range_errors_before {
                    self.errors.push(
                        Diagnostic::error(
                            "E4502",
                            "the local-static initializer requires runtime execution",
                        )
                        .with_primary(init.span, "not constructible at compile time"),
                    );
                }
            }
        }
    }

    /// True when a folded compile-time value conforms to program-storage
    /// type `ty` (Phase 45 increment 8). Scalars keep the exact pre-increment
    /// rules of the `const`/global/static sites; aggregates recurse through
    /// struct fields, tuple elements, and array elements, unwrapping
    /// `distinct` inside aggregates.
    pub(crate) fn const_fits(&self, value: &ConstVal, ty: TyId) -> bool {
        let resolved = self.cx.resolve(ty);
        let kind = self.cx.kind(resolved).clone();
        match value {
            // `undefined` is compile-time-constructible for any storage type:
            // the slot materializes zero-filled (frozen decision 4).
            ConstVal::Undef => true,
            ConstVal::Int(n) => match kind {
                TyKind::Int(IntTy::I8) => i8::try_from(*n).is_ok(),
                TyKind::Int(IntTy::I16) => i16::try_from(*n).is_ok(),
                TyKind::Int(IntTy::I32) => i32::try_from(*n).is_ok(),
                TyKind::Int(IntTy::I64) | TyKind::Uint(UintTy::U64) => true,
                // A54-10: the range is the active target's, not the host's.
                TyKind::Int(IntTy::Isize) => {
                    if self.cx.pointer_bits() == 32 {
                        i32::try_from(*n).is_ok()
                    } else {
                        true
                    }
                }
                TyKind::Uint(UintTy::Usize) => {
                    if self.cx.pointer_bits() == 32 {
                        u32::try_from(*n).is_ok()
                    } else {
                        u64::try_from(*n).is_ok()
                    }
                }
                TyKind::Uint(UintTy::U8) => u8::try_from(*n).is_ok(),
                TyKind::Uint(UintTy::U16) => u16::try_from(*n).is_ok(),
                TyKind::Uint(UintTy::U32) => u32::try_from(*n).is_ok(),
                TyKind::Param(_) | TyKind::Infer(_) | TyKind::Unknown => true,
                _ => false,
            },
            ConstVal::Float(_) => matches!(
                kind,
                TyKind::Float(_) | TyKind::Param(_) | TyKind::Infer(_) | TyKind::Unknown
            ),
            ConstVal::Bool(_) => matches!(kind, TyKind::Bool),
            ConstVal::Char(_) => matches!(kind, TyKind::Char),
            ConstVal::Str(_) => matches!(kind, TyKind::Str),
            ConstVal::Aggregate(elems) => self.aggregate_fits(elems, resolved, kind),
        }
    }

    /// Range check for a folded scalar program-storage value that knows the
    /// value's source type, so signedness is preserved: a high `u64` bit
    /// pattern (`>= 2^63`) stored into a signed destination or a negative
    /// signed value stored into `u64` is E0314, rather than being accepted as
    /// a same-width bit pattern. Aggregate leaves are validated during folding
    /// and fall through to `out_of_range_folded_integer_type` (G17).
    ///
    /// SPEC-GAP: a cross-signedness storage initializer (`const BAD: i64 =
    /// HIGH_U64;`) is reported as folded-range E0314 rather than the
    /// no-implicit-conversion E0301, because const/global initializers are
    /// folded but not type-checked. See the G17 rev-13 delivery report.
    pub(crate) fn folded_storage_range_issue(
        &self,
        value: &ConstVal,
        source_ty: TyId,
        target_ty: TyId,
    ) -> Option<TyId> {
        if let ConstVal::Int(n) = value {
            let source = self.cx.kind(self.cx.resolve(source_ty)).clone();
            let target = self.cx.kind(self.cx.resolve(target_ty)).clone();
            if matches!(source, TyKind::Uint(_)) {
                let max = match target {
                    TyKind::Int(IntTy::I8) => Some(i8::MAX as u64),
                    TyKind::Int(IntTy::I16) => Some(i16::MAX as u64),
                    TyKind::Int(IntTy::I32) => Some(i32::MAX as u64),
                    TyKind::Int(IntTy::I64) => Some(i64::MAX as u64),
                    _ => None,
                };
                if max.is_some_and(|max| (*n as u64) > max) {
                    return Some(self.cx.resolve(target_ty));
                }
            } else if matches!(source, TyKind::Int(_))
                && matches!(target, TyKind::Uint(UintTy::U64))
                && *n < 0
            {
                return Some(self.cx.resolve(target_ty));
            }
        }
        self.out_of_range_folded_integer_type(value, target_ty)
    }

    /// Returns the first integer leaf whose folded value exceeds its declared
    /// type, but only when the complete aggregate otherwise has valid shape
    /// and element kinds. Structural mismatches retain E4502.
    pub(crate) fn out_of_range_folded_integer_type(
        &self,
        value: &ConstVal,
        ty: TyId,
    ) -> Option<TyId> {
        self.folded_integer_range_issue(value, ty).ok().flatten()
    }

    /// Meta arguments retain their source type while being folded. Use it to
    /// interpret a full-range `u64` bit pattern before checking a signed
    /// parameter, and to reject a signed negative value for `u64`.
    pub(crate) fn out_of_range_meta_argument_type(
        &self,
        value: &ConstVal,
        source_ty: TyId,
        target_ty: TyId,
        arg: &Expr,
    ) -> Option<TyId> {
        if let ConstVal::Int(n) = value {
            let source = self.cx.kind(self.cx.resolve(source_ty));
            let target = self.cx.kind(self.cx.resolve(target_ty));
            if matches!(source, TyKind::Uint(_)) {
                let max = match target {
                    TyKind::Int(IntTy::I8) => Some(i8::MAX as u64),
                    TyKind::Int(IntTy::I16) => Some(i16::MAX as u64),
                    TyKind::Int(IntTy::I32) => Some(i32::MAX as u64),
                    TyKind::Int(IntTy::I64) => Some(i64::MAX as u64),
                    _ => None,
                };
                if max.is_some_and(|max| (*n as u64) > max) {
                    return Some(self.cx.resolve(target_ty));
                }
            } else if matches!(source, TyKind::Int(_))
                && matches!(target, TyKind::Uint(UintTy::U64))
                && *n < 0
                && !contains_large_positive_integer_literal(arg)
            {
                return Some(self.cx.resolve(target_ty));
            }
        }
        self.out_of_range_folded_integer_type(value, target_ty)
    }

    pub(crate) fn folded_integer_range_issue(
        &self,
        value: &ConstVal,
        ty: TyId,
    ) -> Result<Option<TyId>, ()> {
        let ty = self.cx.resolve(ty);
        match (value, self.cx.kind(ty).clone()) {
            (ConstVal::Int(_), TyKind::Int(_) | TyKind::Uint(_)) => {
                Ok((!self.const_fits(value, ty)).then_some(ty))
            }
            (ConstVal::Aggregate(_), TyKind::Distinct(def)) => {
                let base = self.tables.distinct_base.get(&def).copied().ok_or(())?;
                self.folded_integer_range_issue(value, base)
            }
            (ConstVal::Aggregate(values), TyKind::Struct(_, _)) => {
                let fields = type_fields_of(&self.cx, &self.tables, &self.struct_instances, ty);
                if values.len() != fields.len() {
                    return Err(());
                }
                let mut issue = None;
                for (value, (_, field_ty)) in values.iter().zip(fields) {
                    issue = issue.or(self.folded_integer_range_issue(value, field_ty)?);
                }
                Ok(issue)
            }
            (ConstVal::Aggregate(values), TyKind::Tuple(types)) => {
                if values.len() != types.len() {
                    return Err(());
                }
                let mut issue = None;
                for (value, field_ty) in values.iter().zip(types) {
                    issue = issue.or(self.folded_integer_range_issue(value, field_ty)?);
                }
                Ok(issue)
            }
            (ConstVal::Aggregate(values), TyKind::Slice(elem_ty) | TyKind::OwnedSlice(elem_ty)) => {
                let mut issue = None;
                for value in values {
                    issue = issue.or(self.folded_integer_range_issue(value, elem_ty)?);
                }
                Ok(issue)
            }
            _ if self.const_fits(value, ty) => Ok(None),
            _ => Err(()),
        }
    }

    pub(crate) fn report_folded_integer_range(&mut self, ty: TyId, span: Span) {
        self.errors.push(
            Diagnostic::error(
                "E0314",
                format!(
                    "integer constant is outside the range of `{}`",
                    self.cx.display(ty)
                ),
            )
            .with_primary(span, "out of range"),
        );
    }

    pub(crate) fn checked_folded_integer(
        &mut self,
        result: Option<i64>,
        ty: TyId,
        span: Span,
    ) -> Option<i64> {
        // A result that does not fit the operand type (an `i32` sum above `i32::MAX`) is as
        // unrepresentable as an `i64` overflow: the fold is declined, not wrapped or widened.
        let result = result.filter(|value| self.const_fits(&ConstVal::Int(*value), ty));
        if result.is_none() {
            self.report_folded_integer_range(ty, span);
            self.const_range_errors += 1;
        }
        result
    }

    /// Conformance of a folded aggregate against one storage type.
    pub(crate) fn aggregate_fits(&self, elems: &[ConstVal], resolved: TyId, kind: TyKind) -> bool {
        match kind {
            TyKind::Distinct(def) => match self.tables.distinct_base.get(&def) {
                Some(base) => {
                    let base = self.cx.resolve(*base);
                    self.aggregate_fits(elems, base, self.cx.kind(base).clone())
                }
                None => false,
            },
            TyKind::Struct(_, _) => {
                let fields =
                    type_fields_of(&self.cx, &self.tables, &self.struct_instances, resolved);
                fields.len() == elems.len()
                    && fields
                        .iter()
                        .zip(elems)
                        .all(|((_, fty), value)| self.const_fits(value, *fty))
            }
            TyKind::Tuple(tys) => {
                tys.len() == elems.len()
                    && tys
                        .iter()
                        .zip(elems)
                        .all(|(ty, value)| self.const_fits(value, *ty))
            }
            // A fixed-array storage `[T; N]` folds from a literal of exactly `N`
            // elements that fit `T` (A42-09: a lookup table as program storage).
            TyKind::Array(elem, len) => {
                crate::const_generic::as_usize(&len)
                    .is_some_and(|n| usize::try_from(n).is_ok_and(|n| n == elems.len()))
                    && elems.iter().all(|v| self.const_fits(v, elem))
            }
            // An array literal's storage is slice-shaped (the language type
            // of `[a, b, …]` is `[]T`): any element count whose values fit
            // the element type.
            TyKind::Slice(elem) | TyKind::OwnedSlice(elem) => {
                elems.iter().all(|v| self.const_fits(v, elem))
            }
            _ => false,
        }
    }

    /// Evaluates a program-storage initializer (Phase 45 increment 8): first
    /// the ordinary const evaluator, then — against the annotated storage
    /// type — struct construction whose substitutions the annotation supplies
    /// (generic struct storage such as `let p: Box<i32> = Box(1)`).
    pub(crate) fn eval_storage_init(
        &mut self,
        e: &Expr,
        env: &HashMap<DefId, (TyId, ConstVal)>,
        expected: Option<TyId>,
    ) -> Option<(TyId, ConstVal)> {
        let range_errors_before = self.const_range_errors;
        if let Some(value) = self.eval_const_expr(e, env, expected) {
            return Some(value);
        }
        // The first evaluation already diagnosed an overflowing arithmetic
        // expression; the annotated generic-struct fallback cannot repair it.
        if self.const_range_errors != range_errors_before {
            return None;
        }
        let expected = expected?;
        let ExprKind::Call { callee, args } = &e.kind else {
            return None;
        };
        // `Atomic<i64>(0)` spells the callee as a type reference (A45-09).
        let def = match &callee.kind {
            ExprKind::Path(_) => self.res.def_of(callee.id)?,
            ExprKind::TypeRef(type_ref) => self.res.def_of(type_ref.id)?,
            _ => return None,
        };
        if self.defs.get(def).kind != DefKind::Struct {
            return None;
        }
        let resolved = self.cx.resolve(expected);
        let TyKind::Struct(sdef, substs) = self.cx.kind(resolved).clone() else {
            return None;
        };
        if sdef != def || substs.types().is_empty() {
            return None;
        }
        self.ensure_struct_fields(def);
        let child_expected = self.expected_child_types(Some(expected), args.len());
        let mut elems = Vec::with_capacity(args.len());
        for (arg, child) in args.iter().zip(child_expected) {
            let (_, value) = self.eval_const_expr(arg, env, child)?;
            elems.push(value);
        }
        Some((expected, ConstVal::Aggregate(elems)))
    }

    /// True when `ty` contains an inference variable that no later stage will
    /// resolve (CR-ty-10). Numeric-class variables (`int_vars`/`float_vars`)
    /// default to `i32`/`f64` in `default_numeric`, so they are not "open"; any
    /// other `Infer` has no payload to infer.
    pub(crate) fn contains_unconstrained_infer(&self, ty: TyId) -> bool {
        fn walk(cx: &TyCtx, ty: TyId, depth: u32) -> bool {
            if depth > 64 {
                return false;
            }
            match cx.kind(cx.resolve(ty)) {
                TyKind::Infer(var) => !(cx.is_int_var(*var) || cx.is_float_var(*var)),
                TyKind::Optional(inner)
                | TyKind::Ptr(inner)
                | TyKind::NonNull(inner)
                | TyKind::Pinned(inner)
                | TyKind::AlignedPtr(inner, _)
                | TyKind::RawColumn(inner)
                | TyKind::PackElement(inner, _)
                | TyKind::Slice(inner)
                | TyKind::OwnedSlice(inner)
                | TyKind::Vector(inner, _)
                | TyKind::Simd(inner, _)
                | TyKind::Range(inner, _)
                | TyKind::RangeFrom(inner)
                | TyKind::RangeTo(inner, _) => walk(cx, *inner, depth + 1),
                TyKind::Array(inner, _) => walk(cx, *inner, depth + 1),
                TyKind::Matrix(inner, _, _) => walk(cx, *inner, depth + 1),
                TyKind::Result(ok, err) => walk(cx, *ok, depth + 1) || walk(cx, *err, depth + 1),
                TyKind::Tuple(elems) | TyKind::TypeSet(elems) => {
                    elems.iter().any(|e| walk(cx, *e, depth + 1))
                }
                TyKind::PackTuple { fixed, pack } => {
                    fixed.iter().any(|e| walk(cx, *e, depth + 1))
                        || pack.is_some_and(|p| walk(cx, p, depth + 1))
                }
                TyKind::Struct(_, args) | TyKind::Class(_, args) | TyKind::Enum(_, args) => {
                    args.types().iter().any(|a| walk(cx, *a, depth + 1))
                }
                TyKind::Interface(_, args) => args.types().iter().any(|a| walk(cx, *a, depth + 1)),
                TyKind::Func(sig) => {
                    sig.params.iter().any(|p| walk(cx, *p, depth + 1))
                        || walk(cx, sig.ret, depth + 1)
                }
                _ => false,
            }
        }
        walk(&self.cx, ty, 0)
    }

    /// True when `e` is a reference to the prelude `undefined` value — the
    /// user-facing `Uninitialized` state (Phase 45, frozen decision 4).
    pub(crate) fn is_undefined_value(&self, e: &Expr) -> bool {
        let ExprKind::Path(_) = &e.kind else {
            return false;
        };
        self.res.def_of(e.id).is_some_and(|def| {
            self.defs.get(def).kind == DefKind::BuiltinVariant
                && self.defs.get(def).name.as_ref() == "undefined"
        })
    }

    /// True when evaluating `e` at compile time would require runtime execution
    /// — a call to anything other than a `meta function` (Phase 45, **E4502**).
    pub(crate) fn expr_requires_runtime(&self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Call { callee, args } => {
                let runtime_callee = match self.res.def_of(callee.id) {
                    Some(def) => {
                        self.defs.get(def).kind == DefKind::Fn && !self.res.meta_fns.contains(&def)
                    }
                    None => false,
                };
                runtime_callee || args.iter().any(|a| self.expr_requires_runtime(a))
            }
            ExprKind::Unary { operand, .. } => self.expr_requires_runtime(operand),
            ExprKind::Binary { lhs, rhs, .. } => {
                self.expr_requires_runtime(lhs) || self.expr_requires_runtime(rhs)
            }
            _ => false,
        }
    }

    /// Evaluates a constant expression to a compile-time value (Phase 42,
    /// Layer B). Supports literals, `const` references, parentheses, unary
    /// operators, and binary arithmetic/comparison/logic.
    pub(crate) fn eval_const_expr(
        &mut self,
        e: &Expr,
        env: &HashMap<DefId, (TyId, ConstVal)>,
        expected: Option<TyId>,
    ) -> Option<(TyId, ConstVal)> {
        match &e.kind {
            ExprKind::Literal(Literal::Int { raw, base }) => {
                let magnitude = match parse_integer_literal(raw, *base) {
                    Ok(magnitude) => magnitude,
                    Err(error) => {
                        if matches!(
                            error.kind(),
                            IntErrorKind::PosOverflow | IntErrorKind::NegOverflow
                        ) {
                            self.const_range_errors += 1;
                            if self.const_range_literal_nodes.insert(e.id) {
                                self.errors.push(
                                Diagnostic::error(
                                    "E0314",
                                    "integer literal exceeds the constant evaluator's `u64` range",
                                )
                                .with_primary(e.span, "out of range"),
                            );
                            }
                        }
                        return None;
                    }
                };
                // A literal adopts its destination integer type when the
                // context supplies one, and is range-checked against it: a
                // positive magnitude above the destination's signed maximum
                // (a high `u64` into `i64`) reports E0314 instead of folding
                // to a same-width bit pattern (G17). Without a context the
                // evaluator keeps its `i64` bit-pattern representation.
                let target = self.integer_expected(expected);
                if let Some(target) = target {
                    if !self.validate_integer_literal(raw, *base, target, false, e.span) {
                        self.const_range_literal_nodes.insert(e.id);
                        self.const_range_errors += 1;
                        return None;
                    }
                }
                let ty = target.unwrap_or_else(|| self.cx.i64_id());
                Some((ty, ConstVal::Int(magnitude as i64)))
            }
            ExprKind::Literal(Literal::Float(text)) => {
                let v: f64 = text.parse().ok()?;
                Some((self.cx.f64_id(), ConstVal::Float(v)))
            }
            ExprKind::Literal(Literal::Bool(v)) => Some((self.cx.bool(), ConstVal::Bool(*v))),
            ExprKind::Literal(Literal::Char(c)) => {
                Some((self.cx.mk(TyKind::Char), ConstVal::Char(*c)))
            }
            ExprKind::Literal(Literal::Str(s)) => {
                Some((self.cx.str_id(), ConstVal::Str(s.clone())))
            }
            ExprKind::Path(_) => {
                let def = self.res.def_of(e.id)?;
                // A `meta function` parameter or local binding.
                if let Some(bound) = env.get(&def) {
                    return Some(bound.clone());
                }
                match self.defs.get(def).kind {
                    DefKind::Const => {
                        if let (Some(ty), Some(value)) = (
                            self.tables.const_tys.get(&def).copied(),
                            self.tables.const_values.get(&def).cloned(),
                        ) {
                            return Some((ty, value));
                        }
                    }
                    DefKind::Global => {
                        // Phase 42 §4 post2 (**E4213**): Layer B is deterministic
                        // over *explicit inputs* — a mutable global (`let`) is not
                        // one, and its compile-time value would diverge from the
                        // runtime one. A global's **own** initializer is storage
                        // (Phase 45), not Layer B, so it may still read another
                        // global.
                        if self.layer_b_depth > 0 {
                            self.errors.push(
                                Diagnostic::error(
                                    "E4213",
                                    "a `const`/`meta function` may not read a mutable global",
                                )
                                .with_primary(e.span, "not an explicit compile-time input"),
                            );
                            return None;
                        }
                        if let (Some(ty), Some(value)) = (
                            self.tables.global_tys.get(&def).copied(),
                            self.tables.global_values.get(&def).cloned(),
                        ) {
                            return Some((ty, value));
                        }
                    }
                    // `undefined` folds to the `Uninitialized` state
                    // (Phase 45); its type comes from the surrounding context.
                    DefKind::BuiltinVariant if self.defs.get(def).name.as_ref() == "undefined" => {
                        return Some((self.cx.fresh(), ConstVal::Undef));
                    }
                    _ => return None,
                }
                // Declared later (or referenced before its own evaluation):
                // evaluate the target's initializer on demand, cycle-guarded.
                // Cycles are caught exactly by `const_eval_active`; this only bounds
                // the fold depth of a pathological acyclic chain so it cannot exhaust
                // the (large) compiler stack. 64 was sized for the old 1 MiB stack.
                if self.const_eval_depth >= 1024 {
                    return None;
                }
                let init = self.decl_inits.get(&def).cloned()?;
                if !self.const_eval_active.insert(def) {
                    return None;
                }
                self.const_eval_depth += 1;
                // Prefer the target's own declared storage type over the
                // consumer's context, so a forward reference folds with its
                // declared signedness.
                let declared = self
                    .tables
                    .const_tys
                    .get(&def)
                    .or_else(|| self.tables.global_tys.get(&def))
                    .copied();
                let result = self.eval_const_expr(&init, env, declared);
                self.const_eval_depth -= 1;
                self.const_eval_active.remove(&def);
                result
            }
            ExprKind::Call { callee, args } => {
                // Struct construction as a compile-time value (Phase 45
                // increment 8): non-generic structs fold positionally into
                // `ConstVal::Aggregate`; generic struct storage folds against
                // its annotation in `eval_storage_init`.
                if let ExprKind::Path(_) = &callee.kind {
                    if let Some(def) = self.res.def_of(callee.id) {
                        let is_struct = self.defs.get(def).kind == DefKind::Struct;
                        let generic = self
                            .tables
                            .struct_generics
                            .get(&def)
                            .map(|g| !g.is_empty())
                            .unwrap_or(false);
                        if is_struct && !generic {
                            // The field types are what gives each argument its
                            // destination type. `collect_item_types` records every
                            // struct as pending up front but collects the fields in
                            // item order, so a struct declared after this global -
                            // or in another module, whose items come later in the
                            // flat crate - has no fields yet (A45-09's rule, now on
                            // the non-generic constructor path too).
                            self.ensure_struct_fields(def);
                            let ty = self
                                .cx
                                .mk(TyKind::Struct(def, GenericArgs::types_only(Vec::new())));
                            let child_expected = self.expected_child_types(Some(ty), args.len());
                            let mut elems = Vec::with_capacity(args.len());
                            for (arg, child) in args.iter().zip(child_expected) {
                                let (_, value) = self.eval_const_expr(arg, env, child)?;
                                elems.push(value);
                            }
                            return Some((ty, ConstVal::Aggregate(elems)));
                        }
                    }
                }
                // `meta function` call: evaluate arguments, then the body.
                // `f<T>(x)` parses the callee as a type reference whose name
                // resolved to the function (A42-06); the explicit arguments
                // carry no value, so evaluation is the same as for `f(x)`.
                let def = match &callee.kind {
                    ExprKind::Path(_) => self.res.def_of(callee.id)?,
                    ExprKind::TypeRef(type_ref) => self.res.def_of(type_ref.id)?,
                    _ => return None,
                };
                if !self.res.meta_fns.contains(&def) {
                    return None;
                }
                let param_tys = self.tables.meta_fns.get(&def)?.param_tys.clone();
                if param_tys.len() != args.len() {
                    return None;
                }
                let mut argv: Vec<(TyId, ConstVal)> = Vec::new();
                for (arg, param_ty) in args.iter().zip(param_tys) {
                    if let Some((raw, base, negative)) = integer_literal_parts(arg) {
                        let literal_node = match &arg.kind {
                            ExprKind::Unary { operand, .. } => operand.id,
                            _ => arg.id,
                        };
                        if self.const_range_literal_nodes.contains(&literal_node)
                            || !self
                                .validate_integer_literal(raw, base, param_ty, negative, arg.span)
                        {
                            self.const_range_literal_nodes.insert(literal_node);
                            self.const_range_errors += 1;
                            return None;
                        }
                    }
                    let (arg_ty, value) = self.eval_const_expr(arg, env, Some(param_ty))?;
                    if let Some(integer_ty) =
                        self.out_of_range_meta_argument_type(&value, arg_ty, param_ty, arg)
                    {
                        self.report_folded_integer_range(integer_ty, arg.span);
                        self.const_range_errors += 1;
                        return None;
                    }
                    argv.push((arg_ty, value));
                }
                self.eval_meta_call(def, &argv)
            }
            ExprKind::Unary { op, operand } => {
                // A negated literal adopts the destination integer type and
                // is range-checked against it: unary minus permits the signed
                // minimum's magnitude for a signed destination, while a
                // nonzero magnitude is out of range for an unsigned one (G17).
                if matches!(op, UnOp::Neg) {
                    if let Some((raw, base, _)) = integer_literal_parts(operand) {
                        let target = self
                            .integer_expected(expected)
                            .unwrap_or_else(|| self.cx.i64_id());
                        if !self.validate_integer_literal(raw, base, target, true, e.span) {
                            self.const_range_literal_nodes.insert(operand.id);
                            self.const_range_errors += 1;
                            return None;
                        }
                        let magnitude = integer_literal_magnitude(raw, base)?;
                        return Some((target, ConstVal::Int((magnitude as i64).wrapping_neg())));
                    }
                }
                let (ty, value) = self.eval_const_expr(operand, env, expected)?;
                match (op, value) {
                    (UnOp::Neg, ConstVal::Int(n)) => Some((
                        ty,
                        ConstVal::Int(self.checked_folded_integer(n.checked_neg(), ty, e.span)?),
                    )),
                    (UnOp::Neg, ConstVal::Float(v)) => Some((ty, ConstVal::Float(-v))),
                    (UnOp::Not, ConstVal::Bool(b)) => Some((ty, ConstVal::Bool(!b))),
                    _ => None,
                }
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let (lty, lv) = self.eval_const_expr(lhs, env, expected)?;
                let (_rty, rv) = self.eval_const_expr(rhs, env, expected)?;
                let value = match (lv, rv) {
                    (ConstVal::Int(a), ConstVal::Int(b)) => {
                        // Unsigned const arithmetic folds in u64 so values
                        // above i64::MAX keep their meaning (G17). Results
                        // store the bit pattern back into ConstVal::Int;
                        // emission reinterprets by type. Overflow declines
                        // the fold (None) and runs at runtime instead.
                        if matches!(self.cx.kind(self.cx.resolve(lty)), TyKind::Uint(_)) {
                            let (au, bu) = (a as u64, b as u64);
                            match op {
                                BinOp::Add => ConstVal::Int(self.checked_folded_integer(
                                    au.checked_add(bu).map(|n| n as i64),
                                    lty,
                                    e.span,
                                )?),
                                BinOp::Sub => ConstVal::Int(self.checked_folded_integer(
                                    au.checked_sub(bu).map(|n| n as i64),
                                    lty,
                                    e.span,
                                )?),
                                BinOp::Mul => ConstVal::Int(self.checked_folded_integer(
                                    au.checked_mul(bu).map(|n| n as i64),
                                    lty,
                                    e.span,
                                )?),
                                BinOp::Div => ConstVal::Int(au.checked_div(bu)? as i64),
                                BinOp::Rem => ConstVal::Int(au.checked_rem(bu)? as i64),
                                BinOp::BitAnd => ConstVal::Int((au & bu) as i64),
                                BinOp::BitOr => ConstVal::Int((au | bu) as i64),
                                BinOp::BitXor => ConstVal::Int((au ^ bu) as i64),
                                BinOp::Shl => ConstVal::Int(au.checked_shl(bu as u32)? as i64),
                                BinOp::Shr => ConstVal::Int(au.checked_shr(bu as u32)? as i64),
                                BinOp::Eq => ConstVal::Bool(au == bu),
                                BinOp::Ne => ConstVal::Bool(au != bu),
                                BinOp::Lt => ConstVal::Bool(au < bu),
                                BinOp::Le => ConstVal::Bool(au <= bu),
                                BinOp::Gt => ConstVal::Bool(au > bu),
                                BinOp::Ge => ConstVal::Bool(au >= bu),
                                _ => return None,
                            }
                        } else {
                            match op {
                                BinOp::Add => ConstVal::Int(self.checked_folded_integer(
                                    a.checked_add(b),
                                    lty,
                                    e.span,
                                )?),
                                BinOp::Sub => ConstVal::Int(self.checked_folded_integer(
                                    a.checked_sub(b),
                                    lty,
                                    e.span,
                                )?),
                                BinOp::Mul => ConstVal::Int(self.checked_folded_integer(
                                    a.checked_mul(b),
                                    lty,
                                    e.span,
                                )?),
                                BinOp::Div => ConstVal::Int(a.checked_div(b)?),
                                BinOp::Rem => ConstVal::Int(a.checked_rem(b)?),
                                BinOp::BitAnd => ConstVal::Int(a & b),
                                BinOp::BitOr => ConstVal::Int(a | b),
                                BinOp::BitXor => ConstVal::Int(a ^ b),
                                BinOp::Shl => ConstVal::Int(a.checked_shl(b as u32)?),
                                BinOp::Shr => ConstVal::Int(a.checked_shr(b as u32)?),
                                BinOp::Eq => ConstVal::Bool(a == b),
                                BinOp::Ne => ConstVal::Bool(a != b),
                                BinOp::Lt => ConstVal::Bool(a < b),
                                BinOp::Le => ConstVal::Bool(a <= b),
                                BinOp::Gt => ConstVal::Bool(a > b),
                                BinOp::Ge => ConstVal::Bool(a >= b),
                                _ => return None,
                            }
                        }
                    }
                    (ConstVal::Float(a), ConstVal::Float(b)) => match op {
                        BinOp::Add => ConstVal::Float(a + b),
                        BinOp::Sub => ConstVal::Float(a - b),
                        BinOp::Mul => ConstVal::Float(a * b),
                        BinOp::Div => ConstVal::Float(a / b),
                        BinOp::Eq => ConstVal::Bool(a == b),
                        BinOp::Ne => ConstVal::Bool(a != b),
                        BinOp::Lt => ConstVal::Bool(a < b),
                        BinOp::Le => ConstVal::Bool(a <= b),
                        BinOp::Gt => ConstVal::Bool(a > b),
                        BinOp::Ge => ConstVal::Bool(a >= b),
                        _ => return None,
                    },
                    // Phase 33 §13: a target fact is compared with a string literal, so the
                    // evaluator folds equality of two strings (`target.os == "windows"`).
                    (ConstVal::Str(a), ConstVal::Str(b)) => match op {
                        BinOp::Eq => return Some((self.cx.bool(), ConstVal::Bool(a == b))),
                        BinOp::Ne => return Some((self.cx.bool(), ConstVal::Bool(a != b))),
                        _ => return None,
                    },
                    (ConstVal::Bool(a), ConstVal::Bool(b)) => match op {
                        BinOp::And => ConstVal::Bool(a && b),
                        BinOp::Or => ConstVal::Bool(a || b),
                        BinOp::Eq => ConstVal::Bool(a == b),
                        BinOp::Ne => ConstVal::Bool(a != b),
                        _ => return None,
                    },
                    _ => return None,
                };
                Some((lty, value))
            }
            ExprKind::Field { base, name, .. } => {
                // Phase 33 §13: a target fact is a compile-time constant.
                if let Some(value) = self.target_fact_value(base, name) {
                    let ty = match value {
                        ConstVal::Int(_) => self.cx.usize_id(),
                        _ => self.cx.str_id(),
                    };
                    return Some((ty, value));
                }
                // Phase 54 §2.1 item 1 / §2.3 item 1: the `Type.Size`/`Type.Align`
                // producer in the const-*value* position — `const N = Point.Size;`.
                // The base is a type path (not a value); a concrete named type
                // folds to its size/alignment. A non-concrete (generic) base, or
                // any other property, stays unfolded (E4213 as before).
                // Phase 55 §2.3 item 3: `items.count` in a const-value position
                // (`const N: usize = items.count;`). The operand is the item set,
                // not a type.
                if name.as_ref() == "count" {
                    if let ExprKind::Path(_) = &base.kind {
                        if let Some(def) = self.res.def_of(base.id) {
                            if self.defs.get(def).kind == DefKind::BuildInput {
                                let count =
                                    self.tables.item_set_counts.get(&def).copied().unwrap_or(0);
                                return Some((self.cx.usize_id(), ConstVal::Int(count)));
                            }
                        }
                    }
                }
                // The structural properties of a concrete type (`Point.Size`, `i32.Movable`).
                if let Some(folded) = self.type_property_const(e) {
                    return Some(folded);
                }
                // Projection from a folded aggregate value — an aggregate
                // component read inside an initializer (Phase 45 increment 8).
                let (bty, bval) = self.eval_const_expr(base, env, None)?;
                let ConstVal::Aggregate(elems) = bval else {
                    return None;
                };
                let resolved = self.cx.resolve(bty);
                match self.cx.kind(resolved).clone() {
                    TyKind::Struct(_, _) => {
                        let fields = type_fields_of(
                            &self.cx,
                            &self.tables,
                            &self.struct_instances,
                            resolved,
                        );
                        let pos = fields
                            .iter()
                            .position(|(fname, _)| fname.as_ref() == name.as_ref())?;
                        let fty = fields.get(pos)?.1;
                        Some((fty, elems.get(pos)?.clone()))
                    }
                    TyKind::Tuple(tys) => {
                        let idx: usize = name.as_ref().parse().ok()?;
                        let fty = *tys.get(idx)?;
                        Some((fty, elems.get(idx)?.clone()))
                    }
                    _ => None,
                }
            }
            ExprKind::Tuple(elems) => {
                // The empty tuple has no decidable element type here; leave
                // it unfolded as before (Phase 45 increment 8).
                if elems.is_empty() {
                    return None;
                }
                let child_expected = self.expected_child_types(expected, elems.len());
                let mut tys = Vec::with_capacity(elems.len());
                let mut vals = Vec::with_capacity(elems.len());
                for (elem, child) in elems.iter().zip(child_expected) {
                    let (ty, value) = self.eval_const_expr(elem, env, child)?;
                    tys.push(ty);
                    vals.push(value);
                }
                Some((self.cx.mk(TyKind::Tuple(tys)), ConstVal::Aggregate(vals)))
            }
            ExprKind::Array(elems) => {
                // Likewise an empty array literal carries no element type
                // (Phase 45 increment 8).
                if elems.is_empty() {
                    return None;
                }
                let child_expected = self.expected_child_types(expected, elems.len());
                let (elem_ty, first) = self.eval_const_expr(&elems[0], env, child_expected[0])?;
                let mut vals = Vec::with_capacity(elems.len());
                vals.push(first);
                for (elem, child) in elems[1..].iter().zip(&child_expected[1..]) {
                    let (_, value) = self.eval_const_expr(elem, env, *child)?;
                    vals.push(value);
                }
                // An array literal's language type is a slice (`check_expr`
                // line: `TyKind::Slice(elem) | TyKind::OwnedSlice(elem)`), so its folded storage value
                // is slice-shaped too (Phase 45 increment 8).
                Some((
                    self.cx.mk(TyKind::OwnedSlice(elem_ty)),
                    ConstVal::Aggregate(vals),
                ))
            }
            // `[value; N]` (A42-09): `value` once, `N` copies; `N` is a folded
            // non-negative integer within the meta budget.
            ExprKind::ArrayRepeat { value, count } => {
                let (_, ConstVal::Int(n)) = self.eval_const_expr(count, env, None)? else {
                    return None;
                };
                let n = usize::try_from(n).ok()?;
                if n > META_STEP_LIMIT {
                    return None;
                }
                let child = self
                    .expected_child_types(expected, 1)
                    .first()
                    .copied()
                    .flatten();
                let (elem_ty, element) = self.eval_const_expr(value, env, child)?;
                Some((
                    self.cx.mk(TyKind::OwnedSlice(elem_ty)),
                    ConstVal::Aggregate(vec![element; n]),
                ))
            }
            // `a[i]` on a folded array or slice value; an out-of-range index is not
            // a constant.
            ExprKind::Index { base, index } => {
                let (base_ty, ConstVal::Aggregate(elems)) =
                    self.eval_const_expr(base, env, None)?
                else {
                    return None;
                };
                let (_, ConstVal::Int(i)) = self.eval_const_expr(index, env, None)? else {
                    return None;
                };
                let i = usize::try_from(i).ok()?;
                let element = elems.get(i)?.clone();
                let elem_ty = match self.cx.kind(self.cx.resolve(base_ty)).clone() {
                    TyKind::Array(e, _) | TyKind::Slice(e) | TyKind::OwnedSlice(e) => e,
                    _ => return None,
                };
                Some((elem_ty, element))
            }
            _ => None,
        }
    }

    /// Evaluates a `meta function` call at compile time (Phase 42, Layer B),
    /// enforcing the step/recursion budget (**E4207**).
    pub(crate) fn eval_meta_call(
        &mut self,
        def: DefId,
        argv: &[(TyId, ConstVal)],
    ) -> Option<(TyId, ConstVal)> {
        self.meta_steps += 1;
        if self.meta_steps > META_STEP_LIMIT || self.meta_depth > META_DEPTH_LIMIT {
            let span = self.defs.get(def).span;
            self.report_meta_budget(span);
            return None;
        }
        let info = self.tables.meta_fns.get(&def)?.clone();
        if info.params.len() != argv.len() {
            return None;
        }
        if info.param_tys.len() != argv.len() {
            return None;
        }
        let mut env: HashMap<DefId, (TyId, ConstVal)> = HashMap::new();
        for ((param, (_, value)), ty) in info.params.iter().zip(argv.iter()).zip(info.param_tys) {
            env.insert(*param, (ty, value.clone()));
        }
        self.meta_depth += 1;
        let result = self.eval_meta_body(&info.body, &env);
        self.meta_depth -= 1;
        result
    }

    /// Evaluates a `meta function` body: `let` bindings, `if`/`else`, and
    /// `return` (straight-line, purely functional; Phase 42, Layer B).
    pub(crate) fn eval_meta_body(
        &mut self,
        body: &Block,
        env: &HashMap<DefId, (TyId, ConstVal)>,
    ) -> Option<(TyId, ConstVal)> {
        let mut scope = env.clone();
        self.layer_b_depth += 1;
        let flow = self.exec_meta_stmts(&body.stmts, &mut scope);
        self.layer_b_depth -= 1;
        match flow {
            MetaFlow::Return(value) => Some(value),
            _ => None,
        }
    }

    pub(crate) fn exec_meta_stmts(
        &mut self,
        stmts: &[Stmt],
        scope: &mut HashMap<DefId, (TyId, ConstVal)>,
    ) -> MetaFlow {
        for stmt in stmts {
            match self.exec_meta_stmt(stmt, scope) {
                MetaFlow::Normal => {}
                other => return other,
            }
        }
        MetaFlow::Normal
    }

    pub(crate) fn exec_meta_stmt(
        &mut self,
        stmt: &Stmt,
        scope: &mut HashMap<DefId, (TyId, ConstVal)>,
    ) -> MetaFlow {
        match &stmt.kind {
            StmtKind::Let { init, .. } => {
                let Some(init) = init else {
                    return MetaFlow::Normal;
                };
                let Some((ty, value)) = self.eval_const_expr(init, scope, None) else {
                    return MetaFlow::Normal;
                };
                if let Some(def) = self.res.def_of(stmt.id) {
                    scope.insert(def, (ty, value));
                }
                MetaFlow::Normal
            }
            StmtKind::Return(Some(e)) => match self.eval_const_expr(e, scope, None) {
                Some(value) => MetaFlow::Return(value),
                None => MetaFlow::Normal,
            },
            StmtKind::Return(None) => MetaFlow::Normal,
            StmtKind::If { cond, then, els } => {
                let Some((_, ConstVal::Bool(cond))) = self.eval_const_expr(cond, scope, None)
                else {
                    return MetaFlow::Normal;
                };
                if cond {
                    self.exec_meta_stmts(&then.stmts, scope)
                } else if let Some(alt) = els {
                    self.exec_meta_stmt(alt, scope)
                } else {
                    MetaFlow::Normal
                }
            }
            StmtKind::While { cond, body } => {
                loop {
                    self.meta_steps += 1;
                    if self.meta_steps > META_STEP_LIMIT {
                        self.report_meta_budget(stmt.span);
                        return MetaFlow::Normal;
                    }
                    let Some((_, ConstVal::Bool(true))) = self.eval_const_expr(cond, scope, None)
                    else {
                        break;
                    };
                    match self.exec_meta_stmts(&body.stmts, scope) {
                        MetaFlow::Return(value) => return MetaFlow::Return(value),
                        MetaFlow::Break => break,
                        MetaFlow::Error => return MetaFlow::Error,
                        _ => {}
                    }
                }
                MetaFlow::Normal
            }
            StmtKind::Break => MetaFlow::Break,
            StmtKind::Continue => MetaFlow::Continue,
            StmtKind::Expr(e) => match &e.kind {
                ExprKind::Block(block) => self.exec_meta_stmts(&block.stmts, scope),
                ExprKind::Assign { target, value, op }
                    if !matches!(target.kind, ExprKind::Path(_)) =>
                {
                    // A store into an element or field of a folded local (A42-09).
                    // Anything else is not evaluable, and silently skipping the
                    // store would fold a wrong constant, so it ends the evaluation.
                    if self.exec_meta_place_store(target, value, op.as_ref(), scope) {
                        MetaFlow::Normal
                    } else {
                        MetaFlow::Error
                    }
                }
                ExprKind::Assign { target, value, op } => {
                    let Some(def) = self.res.def_of(target.id) else {
                        return MetaFlow::Normal;
                    };
                    let result = match op {
                        Some(binop) => {
                            let Some(current) = scope.get(&def).cloned() else {
                                return MetaFlow::Normal;
                            };
                            let Some((_, rhs)) =
                                self.eval_const_expr(value, scope, Some(current.0))
                            else {
                                return MetaFlow::Normal;
                            };
                            let unsigned =
                                matches!(self.cx.kind(self.cx.resolve(current.0)), TyKind::Uint(_));
                            let integer_arithmetic = matches!(
                                (&current.1, &rhs, binop),
                                (
                                    ConstVal::Int(_),
                                    ConstVal::Int(_),
                                    BinOp::Add | BinOp::Sub | BinOp::Mul
                                )
                            );
                            let result = apply_meta_binop(*binop, current.1, rhs, unsigned);
                            if result.is_none() && integer_arithmetic {
                                self.report_folded_integer_range(current.0, e.span);
                                self.const_range_errors += 1;
                            }
                            if result.is_none() {
                                return MetaFlow::Error;
                            }
                            result.map(|value| (current.0, value))
                        }
                        None => self.eval_const_expr(value, scope, None),
                    };
                    if let Some((ty, value)) = result {
                        scope.insert(def, (ty, value));
                    }
                    MetaFlow::Normal
                }
                _ => MetaFlow::Normal,
            },
            _ => MetaFlow::Normal,
        }
    }

    /// Stores into `root[i]..` / `root.field..` where `root` is a folded local of the
    /// meta function (A42-09). The path is walked from the root, every index is
    /// bounds-checked, a compound operator reads the current element first, and any
    /// shape that cannot be evaluated returns `false`.
    fn exec_meta_place_store(
        &mut self,
        target: &Expr,
        value: &Expr,
        op: Option<&BinOp>,
        scope: &mut HashMap<DefId, (TyId, ConstVal)>,
    ) -> bool {
        // The path from the target down to the root local, then reversed.
        let mut steps: Vec<usize> = Vec::new();
        let mut cursor = target;
        let root = loop {
            match &cursor.kind {
                ExprKind::Index { base, index } => {
                    let Some((_, ConstVal::Int(i))) = self.eval_const_expr(index, scope, None)
                    else {
                        return false;
                    };
                    let Ok(i) = usize::try_from(i) else {
                        return false;
                    };
                    steps.push(i);
                    cursor = base;
                }
                ExprKind::Field { base, name, .. } => {
                    // A field position needs the struct's declared order.
                    let Some(base_ty) = self.meta_place_type(base, scope) else {
                        return false;
                    };
                    let resolved = self.cx.resolve(base_ty);
                    let fields =
                        type_fields_of(&self.cx, &self.tables, &self.struct_instances, resolved);
                    let Some(pos) = fields.iter().position(|(f, _)| f.as_ref() == name.as_ref())
                    else {
                        return false;
                    };
                    steps.push(pos);
                    cursor = base;
                }
                ExprKind::Path(_) => break cursor,
                _ => return false,
            }
        };
        steps.reverse();
        let Some(def) = self.res.def_of(root.id) else {
            return false;
        };
        let Some((root_ty, mut whole)) = scope.get(&def).cloned() else {
            return false;
        };
        // Evaluate the right-hand side before borrowing into the aggregate.
        let Some((rhs_ty, rhs)) = self.eval_const_expr(value, scope, None) else {
            return false;
        };
        let mut slot: &mut ConstVal = &mut whole;
        for i in &steps {
            let ConstVal::Aggregate(elems) = slot else {
                return false;
            };
            let Some(next) = elems.get_mut(*i) else {
                return false;
            };
            slot = next;
        }
        let stored = match op {
            None => rhs,
            Some(binop) => {
                let unsigned = matches!(self.cx.kind(self.cx.resolve(rhs_ty)), TyKind::Uint(_));
                match apply_meta_binop(*binop, slot.clone(), rhs, unsigned) {
                    Some(v) => v,
                    None => return false,
                }
            }
        };
        *slot = stored;
        scope.insert(def, (root_ty, whole));
        true
    }

    /// The folded type of a place expression made of a local and field/index steps.
    fn meta_place_type(
        &mut self,
        expr: &Expr,
        scope: &HashMap<DefId, (TyId, ConstVal)>,
    ) -> Option<TyId> {
        match &expr.kind {
            ExprKind::Path(_) => {
                let def = self.res.def_of(expr.id)?;
                Some(scope.get(&def)?.0)
            }
            ExprKind::Field { base, name, .. } => {
                let base_ty = self.meta_place_type(base, scope)?;
                let resolved = self.cx.resolve(base_ty);
                let fields =
                    type_fields_of(&self.cx, &self.tables, &self.struct_instances, resolved);
                let (_, fty) = fields.iter().find(|(f, _)| f.as_ref() == name.as_ref())?;
                Some(*fty)
            }
            ExprKind::Index { base, .. } => {
                let base_ty = self.meta_place_type(base, scope)?;
                match self.cx.kind(self.cx.resolve(base_ty)).clone() {
                    TyKind::Array(e, _) | TyKind::Slice(e) | TyKind::OwnedSlice(e) => Some(e),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Emits the **E4207** meta-evaluation budget error once.
    pub(crate) fn report_meta_budget(&mut self, span: Span) {
        if !self.meta_budget_reported {
            self.meta_budget_reported = true;
            self.errors.push(
                Diagnostic::error("E4207", "meta evaluation exceeded its budget")
                    .with_primary(span, "evaluation budget exceeded"),
            );
        }
    }

    /// The integer value of a `const`-position expression, resolving a named
    /// `const` reference (Phase 42 staging).
    pub(crate) fn const_expr_value(&self, c: &ConstExpr) -> Option<i64> {
        if c.meta.is_some() {
            // Phase 54 §2.3 item 1: a `Type.Size`/`Type.Align` producer is
            // evaluated in the `&mut` lowering paths (`lower_const_meta`), which
            // can lower the operand type; this `&self` fast path cannot.
            return None;
        }
        if c.name.is_some() {
            let def = self.res.def_of(c.id)?;
            match self.tables.const_values.get(&def) {
                Some(ConstVal::Int(v)) => Some(*v),
                _ => None,
            }
        } else {
            Some(c.value)
        }
    }
}
