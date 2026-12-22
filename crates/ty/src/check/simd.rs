//! simd.
//!
//! Extracted verbatim from `check.rs` (CR-ty-14); the methods are one
//! coherent group and stay inherent methods on `Checker`.

use super::*;

impl<'a> Checker<'a> {
    /// Types explicit-SIMD built-ins (`simd`, `select`, `any`/`all`/`none`,
    /// `reduce_add`/`reduce_min`/`reduce_max`); `None` for other names.
    pub(crate) fn check_simd_builtin(
        &mut self,
        name: &str,
        args: &[Expr],
        span: Span,
    ) -> Option<TyId> {
        let arity_err = |this: &mut Self, want: usize| {
            this.errors.push(
                Diagnostic::error("E0307", format!("`{name}` takes {want} argument(s)"))
                    .with_primary(span, "wrong number of arguments"),
            );
        };
        match name {
            "simd" => {
                if args.is_empty() {
                    arity_err(self, 1);
                    return Some(self.cx.error());
                }
                let mut elem: Option<TyId> = None;
                for arg in args {
                    let t = self.check_expr(arg);
                    match elem {
                        None => elem = Some(t),
                        Some(e) => self.expect(t, e, arg.span),
                    }
                }
                let e = elem.unwrap_or_else(|| self.cx.error());
                let e = self.default_numeric(e);
                Some(self.cx.mk(TyKind::Simd(e, args.len() as i64)))
            }
            "select" => {
                if args.len() != 3 {
                    arity_err(self, 3);
                    return Some(self.cx.error());
                }
                let m = self.check_expr(&args[0]);
                let a = self.check_expr(&args[1]);
                let b = self.check_expr(&args[2]);
                // Phase 31 §4 `type_select`: `mask<N> x simd<T,N> x simd<T,N> ->
                // simd<T,N>`; §9.5 line 125: a `mask<N>` is consumed here.
                let mk = self.cx.kind(self.cx.resolve(m)).clone();
                let ak = self.cx.kind(self.cx.resolve(a)).clone();
                let bk = self.cx.kind(self.cx.resolve(b)).clone();
                match (&mk, &ak, &bk) {
                    (TyKind::Mask(n), TyKind::Simd(ta, na), TyKind::Simd(tb, nb)) => {
                        if n != na || n != nb {
                            self.errors.push(
                                Diagnostic::error(
                                    "E3001",
                                    "`select` mask and value lane counts must match",
                                )
                                .with_primary(span, "incompatible lanes"),
                            );
                            return Some(self.cx.error());
                        }
                        self.expect(*ta, *tb, args[2].span);
                        Some(a)
                    }
                    _ => {
                        self.errors.push(
                            Diagnostic::error(
                                "E3003",
                                "`select` requires a `mask` and two same-shaped `simd` values",
                            )
                            .with_primary(span, "bad arguments"),
                        );
                        Some(self.cx.error())
                    }
                }
            }
            "any" | "all" | "none" => {
                if args.len() != 1 {
                    arity_err(self, 1);
                    return Some(self.cx.error());
                }
                let m = self.check_expr(&args[0]);
                // Phase 31 §4/§9.5 line 125: `any`/`all`/`none` consume a `mask<N>`.
                if !matches!(self.cx.kind(self.cx.resolve(m)), TyKind::Mask(_)) {
                    self.errors.push(
                        Diagnostic::error("E3003", format!("`{name}` requires a `mask` value"))
                            .with_primary(args[0].span, "not a mask"),
                    );
                }
                Some(self.cx.bool())
            }
            "reduce_add" | "reduce_min" | "reduce_max" | "reduce_and" | "reduce_or" => {
                if args.len() != 1 {
                    arity_err(self, 1);
                    return Some(self.cx.error());
                }
                let v = self.check_expr(&args[0]);
                match self.cx.kind(self.cx.resolve(v)).clone() {
                    TyKind::Simd(e, _) => {
                        if matches!(name, "reduce_and" | "reduce_or")
                            && !matches!(
                                self.cx.kind(self.cx.resolve(e)),
                                TyKind::Int(_)
                                    | TyKind::Uint(_)
                                    | TyKind::Infer(_)
                                    | TyKind::Param(_)
                                    | TyKind::Error
                            )
                        {
                            self.errors.push(
                                Diagnostic::error(
                                    "E3003",
                                    format!("`{name}` requires integer lanes"),
                                )
                                .with_primary(args[0].span, "not an integer SIMD value"),
                            );
                            return Some(self.cx.error());
                        }
                        Some(e)
                    }
                    _ => {
                        self.errors.push(
                            Diagnostic::error("E3003", format!("`{name}` requires a `simd` value"))
                                .with_primary(args[0].span, "not a simd value"),
                        );
                        Some(self.cx.error())
                    }
                }
            }
            "simd_load" => {
                if args.len() != 3 {
                    arity_err(self, 3);
                    return Some(self.cx.error());
                }
                let s = self.check_expr(&args[0]);
                let idx = self.check_expr(&args[1]);
                let i32_ty = self.cx.i32_id();
                self.expect(idx, i32_ty, args[1].span);
                let elem = match self.cx.kind(self.cx.resolve(s)).clone() {
                    TyKind::Slice(e) | TyKind::OwnedSlice(e) => e,
                    _ => {
                        self.errors.push(
                            Diagnostic::error("E3003", "`simd_load` requires a slice")
                                .with_primary(args[0].span, "not a slice"),
                        );
                        return Some(self.cx.error());
                    }
                };
                let n = match ast::int_literal_value(&args[2]) {
                    Some(v) if v > 0 => v,
                    _ => {
                        self.errors.push(
                            Diagnostic::error("E3003", "`simd_load` lane count must be positive")
                                .with_primary(args[2].span, "bad lane count"),
                        );
                        return Some(self.cx.error());
                    }
                };
                Some(self.cx.mk(TyKind::Simd(elem, n)))
            }
            "simd_store" => {
                if args.len() != 3 {
                    arity_err(self, 3);
                    return Some(self.cx.error());
                }
                let s = self.check_expr(&args[0]);
                let idx = self.check_expr(&args[1]);
                let i32_ty = self.cx.i32_id();
                self.expect(idx, i32_ty, args[1].span);
                let v = self.check_expr(&args[2]);
                match (
                    self.cx.kind(self.cx.resolve(s)).clone(),
                    self.cx.kind(self.cx.resolve(v)).clone(),
                ) {
                    (TyKind::Slice(e) | TyKind::OwnedSlice(e), TyKind::Simd(e2, _)) => {
                        self.expect(e2, e, args[2].span);
                    }
                    _ => {
                        self.errors.push(
                            Diagnostic::error(
                                "E3003",
                                "`simd_store` requires a slice and a simd value",
                            )
                            .with_primary(span, "bad arguments"),
                        );
                    }
                }
                Some(self.cx.unit())
            }
            "shuffle" => {
                if args.len() != 2 {
                    arity_err(self, 2);
                    return Some(self.cx.error());
                }
                let v = self.check_expr(&args[0]);
                let (elem, lanes) = match self.cx.kind(self.cx.resolve(v)).clone() {
                    TyKind::Simd(e, n) | TyKind::Vector(e, n) => (e, n),
                    _ => {
                        self.errors.push(
                            Diagnostic::error("E3003", "`shuffle` requires a simd value")
                                .with_primary(args[0].span, "not a vector or simd value"),
                        );
                        return Some(self.cx.error());
                    }
                };
                let idxs = match &args[1].kind {
                    ExprKind::Array(elems) => {
                        let mut out = Vec::new();
                        for e in elems {
                            match ast::int_literal_value(e) {
                                Some(i) if i >= 0 && i < lanes => out.push(i as u32),
                                _ => {
                                    self.errors.push(
                                        Diagnostic::error(
                                            "E3004",
                                            "invalid shuffle lane (must be a constant in range)",
                                        )
                                        .with_primary(e.span, "bad lane"),
                                    );
                                    return Some(self.cx.error());
                                }
                            }
                        }
                        out
                    }
                    _ => {
                        self.errors.push(
                            Diagnostic::error("E3004", "shuffle lanes must be `[i, j, ...]`")
                                .with_primary(args[1].span, "not a lane list"),
                        );
                        return Some(self.cx.error());
                    }
                };
                Some(self.cx.mk(TyKind::Simd(elem, idxs.len() as i64)))
            }
            "gather" => {
                if args.len() != 2 {
                    arity_err(self, 2);
                    return Some(self.cx.error());
                }
                let s = self.check_expr(&args[0]);
                let idx = self.check_expr(&args[1]);
                match (
                    self.cx.kind(self.cx.resolve(s)).clone(),
                    self.cx.kind(self.cx.resolve(idx)).clone(),
                ) {
                    (TyKind::Slice(e) | TyKind::OwnedSlice(e), TyKind::Simd(idx_elem, n)) => {
                        // Phase 34: gather indices are integer lanes.
                        if !matches!(
                            self.cx.kind(self.cx.resolve(idx_elem)),
                            TyKind::Int(_) | TyKind::Uint(_)
                        ) {
                            self.errors.push(
                                Diagnostic::error(
                                    "E3003",
                                    "`gather` requires an integer index vector",
                                )
                                .with_primary(args[1].span, "not an integer vector"),
                            );
                            return Some(self.cx.error());
                        }
                        Some(self.cx.mk(TyKind::Simd(e, n)))
                    }
                    _ => {
                        self.errors.push(
                            Diagnostic::error(
                                "E3003",
                                "`gather` requires a slice and a simd index vector",
                            )
                            .with_primary(span, "bad arguments"),
                        );
                        Some(self.cx.error())
                    }
                }
            }
            "scatter" => {
                if args.len() != 3 {
                    arity_err(self, 3);
                    return Some(self.cx.error());
                }
                let s = self.check_expr(&args[0]);
                let idx = self.check_expr(&args[1]);
                let v = self.check_expr(&args[2]);
                match (
                    self.cx.kind(self.cx.resolve(s)).clone(),
                    self.cx.kind(self.cx.resolve(idx)).clone(),
                    self.cx.kind(self.cx.resolve(v)).clone(),
                ) {
                    (
                        TyKind::Slice(e) | TyKind::OwnedSlice(e),
                        TyKind::Simd(idx_elem, n1),
                        TyKind::Simd(e2, n2),
                    ) => {
                        // Phase 34: scatter indices are integer lanes.
                        if !matches!(
                            self.cx.kind(self.cx.resolve(idx_elem)),
                            TyKind::Int(_) | TyKind::Uint(_)
                        ) {
                            self.errors.push(
                                Diagnostic::error(
                                    "E3003",
                                    "`scatter` requires an integer index vector",
                                )
                                .with_primary(args[1].span, "not an integer vector"),
                            );
                            return Some(self.cx.error());
                        }
                        if n1 != n2 {
                            self.errors.push(
                                Diagnostic::error(
                                    "E3003",
                                    "`scatter` index and value lane counts must match",
                                )
                                .with_primary(span, "lane mismatch"),
                            );
                        }
                        self.expect(e2, e, args[2].span);
                    }
                    _ => {
                        self.errors.push(
                            Diagnostic::error(
                                "E3003",
                                "`scatter` requires a slice, an index vector, and a value vector",
                            )
                            .with_primary(span, "bad arguments"),
                        );
                    }
                }
                Some(self.cx.unit())
            }
            _ => None,
        }
    }
    pub(crate) fn check_simd_binop(&mut self, l: TyId, r: TyId, span: Span) -> Option<TyId> {
        let lk = self.cx.kind(self.cx.resolve(l)).clone();
        let rk = self.cx.kind(self.cx.resolve(r)).clone();
        match (&lk, &rk) {
            (TyKind::Simd(e1, n1), TyKind::Simd(e2, n2)) => {
                if n1 == n2 && self.cx.unify(*e1, *e2) {
                    Some(l)
                } else {
                    self.mismatch(l, r, span);
                    Some(self.cx.error())
                }
            }
            _ => None,
        }
    }

    /// Comparison of two `simd` values, yielding `mask<N>`.
    pub(crate) fn check_simd_compare(&mut self, l: TyId, r: TyId, span: Span) -> Option<TyId> {
        let lk = self.cx.kind(self.cx.resolve(l)).clone();
        let rk = self.cx.kind(self.cx.resolve(r)).clone();
        match (&lk, &rk) {
            (TyKind::Simd(e1, n1), TyKind::Simd(e2, n2)) => {
                if n1 == n2 && self.cx.unify(*e1, *e2) {
                    Some(self.cx.mk(TyKind::Mask(*n1)))
                } else {
                    self.mismatch(l, r, span);
                    Some(self.cx.error())
                }
            }
            _ => None,
        }
    }

    /// Types a vector math built-in (`dot`, `cross`, `length`,
    /// `length_squared`, `normalize`); `None` if `name` is not one of them.
    /// **E0314** when `elem_size · lanes` (a matrix's `rows · cols`) does not fit
    /// the 32-bit layout limit; returns true on overflow (the diagnostic is
    /// pushed). Keeps the `vec`/`mat` layout from silently saturating (CR-ty-04).
    pub(crate) fn vector_size_overflows(
        &mut self,
        elem: TyId,
        lanes: i64,
        span: Span,
        what: &str,
    ) -> bool {
        let (elem_size, _) = self.size_align(elem);
        // The *aligned* size (`round_up(total, align)`) must fit too, not just
        // `elem_size · lanes`: `vec<i8, 4294967281>` fits the product but rounds
        // up past `u32::MAX`. Both are the E0314 condition (RC-11).
        let overflows = lanes <= 0
            || crate::layout::vector_like_size_align_checked(elem_size, lanes as u64).is_none();
        if overflows {
            self.errors.push(
                Diagnostic::error(
                    "E0314",
                    format!("the {what} size overflows the 32-bit layout limit"),
                )
                .with_primary(span, "size overflow"),
            );
        }
        overflows
    }

    /// Phase 30 §2.14 (rev 4): a `vec`/`mat` element is an integer, unsigned
    /// integer or float kind; any other element is a type error (**E3001** for a
    /// vector, **E3002** for a matrix). An unresolved element (an inference
    /// variable or a generic parameter) is admitted — the constraint is
    /// discharged when it resolves.
    pub(crate) fn require_numeric_element(&mut self, elem: TyId, code: &str, span: Span) {
        let resolved = self.cx.resolve(elem);
        if matches!(
            self.cx.kind(resolved),
            TyKind::Int(_)
                | TyKind::Uint(_)
                | TyKind::Float(_)
                | TyKind::Infer(_)
                | TyKind::Param(_)
                | TyKind::Error
        ) {
            return;
        }
        self.errors.push(
            Diagnostic::error(
                code,
                format!(
                    "expected an integer or floating-point element, found `{}`",
                    self.cx.display(resolved)
                ),
            )
            .with_primary(span, "not a numeric element"),
        );
    }

    /// Preserve contextual f32/f64 inference, then check unresolved operands
    /// after literal defaulting and generic instantiation.
    fn require_float_element(&mut self, name: &str, operand: TyId, span: Span) {
        let elem = self.math_element(operand);
        match self.cx.kind(elem) {
            TyKind::Float(_) | TyKind::Error => {}
            TyKind::Infer(v) if self.cx.is_float_var(*v) => {}
            TyKind::Infer(_) | TyKind::Param(_) => {
                self.pending_float_operands.push((name.into(), elem, span));
            }
            _ => self.float_operand_error(name, elem, span),
        }
    }

    fn math_element(&self, ty: TyId) -> TyId {
        let ty = self.cx.resolve(ty);
        match self.cx.kind(ty) {
            TyKind::Vector(e, _) | TyKind::Simd(e, _) => self.cx.resolve(*e),
            _ => ty,
        }
    }

    fn float_operand_error(&mut self, name: &str, elem: TyId, span: Span) {
        self.errors.push(
            Diagnostic::error("E3001", format!("`{name}` requires a floating-point value"))
                .with_primary(
                    span,
                    format!("expected f32 or f64, found {}", self.cx.display(elem)),
                )
                .with_note(Diagnostic::note(
                    "use a floating-point literal such as 9.0 or convert the argument explicitly",
                )),
        );
    }

    pub(crate) fn check_pending_float_operands(&mut self) {
        for (name, ty, span) in std::mem::take(&mut self.pending_float_operands) {
            let mut work = vec![ty];
            let mut seen = HashSet::new();
            while let Some(ty) = work.pop() {
                let elem = self.math_element(ty);
                match self.cx.kind(elem) {
                    TyKind::Float(_) | TyKind::Error | TyKind::Infer(_) => {}
                    TyKind::Param(param) => {
                        if !seen.insert(*param) {
                            continue;
                        }
                        // Follow forwarded parameters as well as direct calls.
                        // Method arguments follow receiver substitutions.
                        for (def, args) in &self.instances {
                            let Some(sig) = self.tables.fn_sigs.get(def) else {
                                continue;
                            };
                            let params = sig
                                .generics
                                .iter()
                                .rev()
                                .filter(|g| !self.res.const_params.contains(g));
                            for (g, actual) in params.zip(args.types.iter().rev()) {
                                if g == param {
                                    work.push(*actual);
                                }
                            }
                        }
                    }
                    _ => {
                        self.float_operand_error(&name, elem, span);
                        break;
                    }
                }
            }
        }
    }

    pub(crate) fn check_vec_math_builtin(
        &mut self,
        name: &str,
        args: &[Expr],
        span: Span,
    ) -> Option<TyId> {
        let arity_err = |this: &mut Self, want: usize| {
            this.errors.push(
                Diagnostic::error("E0307", format!("`{name}` takes {want} argument(s)"))
                    .with_primary(span, "wrong number of arguments"),
            );
        };
        match name {
            "sqrt" | "sin" | "cos" | "tan" | "floor" | "ceil" | "round" | "trunc" => {
                if args.len() != 1 {
                    arity_err(self, 1);
                    return Some(self.cx.error());
                }
                let v = self.check_expr(&args[0]);
                // Phase 30 §2.18 (rev 4): a float-only built-in.
                self.require_float_element(name, v, args[0].span);
                Some(v)
            }
            "min" | "max" => {
                if args.len() != 2 {
                    arity_err(self, 2);
                    return Some(self.cx.error());
                }
                let a = self.check_expr(&args[0]);
                let b = self.check_expr(&args[1]);
                let element = |ty| match self.cx.kind(self.cx.resolve(ty)) {
                    TyKind::Vector(e, _) | TyKind::Simd(e, _) => Some(*e),
                    _ => None,
                };
                // Only a scalar can broadcast. Two vectors must agree on
                // their kind, width and element type, even for one lane.
                let (result, elem) = match (element(a), element(b)) {
                    (Some(e), None) => {
                        self.expect(b, e, args[1].span);
                        (a, e)
                    }
                    (None, Some(e)) => {
                        self.expect(a, e, args[0].span);
                        (b, e)
                    }
                    (lhs, _) => {
                        self.expect(b, a, args[1].span);
                        (a, lhs.unwrap_or(a))
                    }
                };
                self.require_numeric_element(elem, "E3001", span);
                Some(result)
            }
            "abs" | "clamp" => {
                let arity = if name == "abs" { 1 } else { 3 };
                if args.len() != arity {
                    arity_err(self, arity);
                    return Some(self.cx.error());
                }
                let a = self.check_expr(&args[0]);
                let elem = match self.cx.kind(self.cx.resolve(a)).clone() {
                    TyKind::Vector(e, _) | TyKind::Simd(e, _) => e,
                    _ => a,
                };
                for arg in &args[1..] {
                    let b = self.check_expr(arg);
                    // A vector bound must still match both the shape and kind.
                    let scalar_bound = elem != a
                        && !matches!(
                            self.cx.kind(self.cx.resolve(b)),
                            TyKind::Vector(..) | TyKind::Simd(..)
                        );
                    self.expect(if scalar_bound { elem } else { a }, b, arg.span);
                }
                self.require_numeric_element(elem, "E3001", args[0].span);
                Some(a)
            }
            "dot" | "cross" => {
                if args.len() != 2 {
                    arity_err(self, 2);
                    return Some(self.cx.error());
                }
                let a = self.check_expr(&args[0]);
                let b = self.check_expr(&args[1]);
                match self.cx.kind(self.cx.resolve(a)).clone() {
                    TyKind::Vector(elem, lanes) => {
                        self.expect(b, a, span);
                        if name == "cross" && lanes != 3 {
                            self.errors.push(
                                Diagnostic::error("E3001", "`cross` requires 3-component vectors")
                                    .with_primary(args[0].span, "wrong lane count"),
                            );
                            return Some(self.cx.error());
                        }
                        Some(if name == "cross" { a } else { elem })
                    }
                    _ => {
                        self.errors.push(
                            Diagnostic::error(
                                "E3001",
                                format!("`{name}` requires vector arguments"),
                            )
                            .with_primary(args[0].span, "not a vector"),
                        );
                        Some(self.cx.error())
                    }
                }
            }
            "length" | "length_squared" => {
                if args.len() != 1 {
                    arity_err(self, 1);
                    return Some(self.cx.error());
                }
                let v = self.check_expr(&args[0]);
                // Phase 30 §2.20 (rev 4): `length` is float-only; `length_squared`
                // accepts an integer or float element.
                if name == "length" {
                    self.require_float_element(name, v, args[0].span);
                }
                match self.cx.kind(self.cx.resolve(v)).clone() {
                    TyKind::Vector(elem, _) => Some(elem),
                    _ => {
                        self.errors.push(
                            Diagnostic::error("E3001", format!("`{name}` requires a vector"))
                                .with_primary(args[0].span, "not a vector"),
                        );
                        Some(self.cx.error())
                    }
                }
            }
            "transpose" => {
                if args.len() != 1 {
                    arity_err(self, 1);
                    return Some(self.cx.error());
                }
                let m = self.check_expr(&args[0]);
                match self.cx.kind(self.cx.resolve(m)).clone() {
                    TyKind::Matrix(elem, r, c) => Some(self.intern_matrix(elem, c, r)),
                    _ => {
                        self.errors.push(
                            Diagnostic::error("E3002", "`transpose` requires a matrix")
                                .with_primary(args[0].span, "not a matrix"),
                        );
                        Some(self.cx.error())
                    }
                }
            }
            "normalize" | "normalize_or_zero" => {
                if args.len() != 1 {
                    arity_err(self, 1);
                    return Some(self.cx.error());
                }
                let v = self.check_expr(&args[0]);
                match self.cx.kind(self.cx.resolve(v)).clone() {
                    TyKind::Vector(elem, _)
                        if matches!(self.cx.kind(self.cx.resolve(elem)), TyKind::Float(_)) =>
                    {
                        Some(v)
                    }
                    _ => {
                        self.errors.push(
                            Diagnostic::error(
                                "E3001",
                                format!("`{name}` requires a floating-point vector"),
                            )
                            .with_primary(args[0].span, "not a float vector"),
                        );
                        Some(self.cx.error())
                    }
                }
            }
            _ => None,
        }
    }

    /// Mints a matrix type and records its column vector type, so HIR can
    /// address columns without a mutable type context.
    pub(crate) fn intern_matrix(&mut self, elem: TyId, rows: i64, cols: i64) -> TyId {
        let m = self.cx.mk(TyKind::Matrix(elem, rows, cols));
        let col = self.cx.mk(TyKind::Vector(elem, rows));
        self.matrix_cols.insert(m, col);
        m
    }

    /// The `(rows, cols, element)` spec for a matrix-constructor builtin.
    pub(crate) fn matrix_ctor_spec(&self, name: &str) -> Option<(i64, i64, TyId)> {
        let (n, elem) = match name {
            "mat2" => (2, self.cx.f32_id()),
            "mat3" => (3, self.cx.f32_id()),
            "mat4" => (4, self.cx.f32_id()),
            _ => return None,
        };
        Some((n, n, elem))
    }

    /// Aliases and explicit matrices share column order and the diagonal form.
    pub(crate) fn check_matrix_ctor(
        &mut self,
        elem: TyId,
        rows: i64,
        cols: i64,
        args: &[Expr],
        span: Span,
    ) {
        let count = args.len() as i64;
        let diagonal = rows == cols && count == 1;
        let scalars = rows * cols;
        if !diagonal && count != cols && count != scalars {
            let extra = if rows == cols {
                " or one diagonal scalar"
            } else {
                ""
            };
            self.errors.push(
                Diagnostic::error(
                    "E0307",
                    format!("expected {scalars} scalars in column order, {cols} columns{extra}"),
                )
                .with_primary(span, format!("got {count} arguments")),
            );
        }
        let column = self.cx.mk(TyKind::Vector(elem, rows));
        for arg in args {
            let at = self.check_expr(arg);
            // A one-row matrix also accepts a mix of scalars and one-lane columns.
            let vector = matches!(self.cx.kind(self.cx.resolve(at)), TyKind::Vector(..));
            let required = if count == cols && (rows != 1 || vector) {
                column
            } else {
                elem
            };
            self.expect_coerce(at, required, arg.span);
        }
    }

    pub(crate) fn check_vector_components(
        &mut self,
        elem: TyId,
        lanes: i64,
        args: &[Expr],
        span: Span,
    ) {
        let mut width = 0;
        for arg in args {
            let at = self.check_expr(arg);
            if let TyKind::Vector(_, n) = self.cx.kind(self.cx.resolve(at)).clone() {
                let expected = self.cx.mk(TyKind::Vector(elem, n));
                self.expect(at, expected, arg.span);
                width += n;
            } else {
                self.expect_coerce(at, elem, arg.span);
                width += if args.len() == 1 { lanes } else { 1 };
            }
        }
        if width != lanes {
            self.errors.push(
                Diagnostic::error(
                    "E0307",
                    format!("expected {lanes} vector components, got {width}"),
                )
                .with_primary(span, "wrong number of components"),
            );
        }
    }

    pub(crate) fn check_matrix_index(
        &mut self,
        index: &Expr,
        index_ty: TyId,
        elem: TyId,
        count: i64,
        width: i64,
    ) -> TyId {
        if !self.check_index_operand(index_ty, index.span) {
            return self.cx.error();
        }
        if let Some(i) = self.constant_index_value(index) {
            if i < 0 || i >= count {
                self.errors.push(
                    Diagnostic::error("E0301", format!("matrix index {i} outside 0..{count}"))
                        .with_primary(index.span, "out of range"),
                );
            }
        }
        self.cx.mk(TyKind::Vector(elem, width))
    }

    /// Explicit SIMD construction keeps its scalar-only rule.
    pub(crate) fn check_explicit_lane_ctor(
        &mut self,
        shape: (TyId, i64),
        args: &[Expr],
        span: Span,
        node: NodeId,
        ty: TyId,
    ) {
        let (elem, lanes) = shape;
        if args.len() as i64 != lanes {
            self.errors.push(
                Diagnostic::error(
                    "E0307",
                    format!(
                        "this constructor takes {lanes} scalar argument(s) but {} were supplied",
                        args.len()
                    ),
                )
                .with_primary(span, "wrong number of arguments"),
            );
        }
        for arg in args {
            let at = self.check_expr(arg);
            self.expect_coerce(at, elem, arg.span);
        }
        self.types.insert(node, ty);
    }

    /// The `(lanes, element)` spec for a vector-constructor builtin, else `None`.
    pub(crate) fn vector_ctor_spec(&self, name: &str) -> Option<(i64, TyId)> {
        let (lanes, elem) = match name {
            "vec2" => (2, self.cx.f32_id()),
            "vec3" => (3, self.cx.f32_id()),
            "vec4" => (4, self.cx.f32_id()),
            "ivec2" => (2, self.cx.i32_id()),
            "ivec3" => (3, self.cx.i32_id()),
            "ivec4" => (4, self.cx.i32_id()),
            "uvec2" => (2, self.cx.u32_id()),
            "uvec3" => (3, self.cx.u32_id()),
            "uvec4" => (4, self.cx.u32_id()),
            _ => return None,
        };
        Some((lanes, elem))
    }

    /// If either side is a matrix, types the matrix operation:
    /// `mat<R,C> * vec<C> -> vec<R>`, `mat<A,B> * mat<B,C> -> mat<A,C>`,
    /// element-wise `+`/`-` for equal shapes, and scalar broadcasting.
    pub(crate) fn check_matrix_binop(
        &mut self,
        op: BinOp,
        l: TyId,
        r: TyId,
        span: Span,
        lspan: Span,
        rspan: Span,
    ) -> Option<TyId> {
        let lk = self.cx.kind(self.cx.resolve(l)).clone();
        let rk = self.cx.kind(self.cx.resolve(r)).clone();
        match (&lk, &rk) {
            (TyKind::Matrix(e1, r1, c1), TyKind::Matrix(e2, r2, c2)) => match op {
                BinOp::Mul if c1 == r2 && self.cx.unify(*e1, *e2) => {
                    Some(self.intern_matrix(*e1, *r1, *c2))
                }
                BinOp::Add | BinOp::Sub if r1 == r2 && c1 == c2 && self.cx.unify(*e1, *e2) => {
                    Some(l)
                }
                BinOp::Mul | BinOp::Add | BinOp::Sub => {
                    self.mismatch(l, r, span);
                    Some(self.cx.error())
                }
                _ => {
                    self.mismatch(l, r, span);
                    Some(self.cx.error())
                }
            },
            (TyKind::Matrix(e1, r1, c1), TyKind::Vector(e2, n2)) => {
                if matches!(op, BinOp::Mul) && c1 == n2 && self.cx.unify(*e1, *e2) {
                    Some(self.cx.mk(TyKind::Vector(*e1, *r1)))
                } else {
                    self.mismatch(l, r, span);
                    Some(self.cx.error())
                }
            }
            (TyKind::Vector(..), TyKind::Matrix(..)) if matches!(op, BinOp::Mul) => {
                self.errors.push(
                    Diagnostic::error("E0301", "vector * matrix is not defined")
                        .with_primary(span, "matrix multiplication uses column vectors")
                        .with_note(Diagnostic::note(
                            "use `m * v` for a column vector or `transpose(m) * v` for a row vector",
                        )),
                );
                Some(self.cx.error())
            }
            (TyKind::Matrix(e1, _, _), _) => {
                let _ = lspan;
                self.expect_coerce(r, *e1, rspan);
                Some(l)
            }
            (_, TyKind::Matrix(e2, _, _)) => {
                self.expect_coerce(l, *e2, lspan);
                Some(r)
            }
            _ => None,
        }
    }

    /// If either side is a vector, types a component-wise vector operation with
    /// scalar broadcasting. Returns `None` when neither side is a vector.
    pub(crate) fn check_vector_binop(
        &mut self,
        l: TyId,
        r: TyId,
        span: Span,
        lspan: Span,
        rspan: Span,
    ) -> Option<TyId> {
        let lk = self.cx.kind(self.cx.resolve(l)).clone();
        let rk = self.cx.kind(self.cx.resolve(r)).clone();
        match (&lk, &rk) {
            (TyKind::Vector(e1, n1), TyKind::Vector(e2, n2)) => {
                if n1 == n2 && self.cx.unify(*e1, *e2) {
                    Some(l)
                } else {
                    self.mismatch(l, r, span);
                    Some(self.cx.error())
                }
            }
            (TyKind::Vector(e1, _), _) => {
                self.expect_coerce(r, *e1, rspan);
                let _ = lspan;
                Some(l)
            }
            (_, TyKind::Vector(e2, _)) => {
                self.expect_coerce(l, *e2, lspan);
                Some(r)
            }
            _ => None,
        }
    }

    /// Lowers the builtin vector/matrix type constructors and aliases
    /// (`vec<f32,3>`, `vec3`, `mat4`, Ã¢â‚¬Â¦). Returns `None` for other names.
    pub(crate) fn lower_vector_type(
        &mut self,
        name: &str,
        segment: &TypeSegment,
        span: Span,
    ) -> Option<TyId> {
        fn const_of(arg: &TypeRef) -> Option<&ConstExpr> {
            match &arg.kind {
                TypeRefKind::Const(c) => Some(c),
                _ => None,
            }
        }
        if let Some(lanes) = alias_lanes(name) {
            let elem = match name {
                "vec2" | "vec3" | "vec4" | "mat2" | "mat3" | "mat4" => self.cx.f32_id(),
                "ivec2" | "ivec3" | "ivec4" => self.cx.i32_id(),
                "uvec2" | "uvec3" | "uvec4" => self.cx.u32_id(),
                _ => self.cx.error_id(),
            };
            if name.starts_with("mat") {
                return Some(self.intern_matrix(elem, lanes, lanes));
            }
            return Some(self.cx.mk(TyKind::Vector(elem, lanes)));
        }
        if name == "simd" {
            if segment.args.len() != 2 {
                self.errors.push(
                    Diagnostic::error("E3003", "`simd<T, N>` takes two arguments")
                        .with_primary(span, "wrong arity"),
                );
                return Some(self.cx.error());
            }
            let elem = self.lower_type(&segment.args[0]);
            let Some(lanes) = self.lane_count(&segment.args[1], elem) else {
                self.errors.push(
                    Diagnostic::error("E3003", "`simd` lane count must be an integer")
                        .with_primary(segment.args[1].span, "not a constant"),
                );
                return Some(self.cx.error());
            };
            if lanes <= 0 {
                self.errors.push(
                    Diagnostic::error("E3003", "`simd` lane count must be positive")
                        .with_primary(segment.args[1].span, "not positive"),
                );
                return Some(self.cx.error());
            }
            // Phase 34 rev 5 (D2): `N` a power of two in `1..=64`, total Ã¢â€°Â¤ 512 B.
            if lanes > 64 || (lanes & (lanes - 1)) != 0 {
                self.errors.push(
                    Diagnostic::error(
                        "E3003",
                        format!("`simd` lane count must be a power of two in 1..=64 (got {lanes})"),
                    )
                    .with_primary(segment.args[1].span, "invalid lane count"),
                );
                return Some(self.cx.error());
            }
            let (elem_size, _) = self.size_align(elem);
            if elem_size.saturating_mul(lanes as u32) > 512 {
                self.errors.push(
                    Diagnostic::error("E3003", "`simd` total size must be at most 512 bytes")
                        .with_primary(segment.args[1].span, "vector too large"),
                );
                return Some(self.cx.error());
            }
            return Some(self.cx.mk(TyKind::Simd(elem, lanes)));
        }
        if name == "mask" {
            if segment.args.len() != 1 {
                self.errors.push(
                    Diagnostic::error("E3003", "`mask<N>` takes one argument")
                        .with_primary(span, "wrong arity"),
                );
                return Some(self.cx.error());
            }
            let Some(lanes) = const_of(&segment.args[0]).and_then(|c| self.const_expr_value(c))
            else {
                self.errors.push(
                    Diagnostic::error("E3003", "`mask` lane count must be an integer")
                        .with_primary(segment.args[0].span, "not a constant"),
                );
                return Some(self.cx.error());
            };
            if lanes <= 0 {
                self.errors.push(
                    Diagnostic::error("E3003", "`mask` lane count must be positive")
                        .with_primary(segment.args[0].span, "not positive"),
                );
                return Some(self.cx.error());
            }
            return Some(self.cx.mk(TyKind::Mask(lanes)));
        }
        match name {
            "vec" | "mat" => {
                if name == "vec" {
                    if segment.args.len() != 2 {
                        self.errors.push(
                            Diagnostic::error("E3001", "`vec<T, N>` takes two arguments")
                                .with_primary(span, "wrong arity"),
                        );
                        return Some(self.cx.error());
                    }
                    let elem = self.lower_type(&segment.args[0]);
                    // Phase 30 Ã‚Â§2.14 (rev 4): a numeric element.
                    self.require_numeric_element(elem, "E3001", span);
                    let Some(lanes) = self.lane_count(&segment.args[1], elem) else {
                        self.errors.push(
                            Diagnostic::error("E3003", "`vec` lane count must be an integer")
                                .with_primary(segment.args[1].span, "not a constant"),
                        );
                        return Some(self.cx.error());
                    };
                    if lanes <= 0 {
                        self.errors.push(
                            Diagnostic::error("E3003", "`vec` lane count must be positive")
                                .with_primary(segment.args[1].span, "not positive"),
                        );
                        return Some(self.cx.error());
                    }
                    // The size overflow (E0314) is reported first: a count past
                    // the ceiling (`1..=64`, Phase 30 rev 6) can also overflow the
                    // 32-bit layout limit, and the layout code wins for that
                    // larger, independently diagnosed case.
                    if self.vector_size_overflows(elem, lanes, segment.args[1].span, "vector") {
                        return Some(self.cx.error());
                    }
                    // Phase 30 rev 6 (A30-08, D2/RC-11): the lane ceiling. `vec`
                    // takes **any** `N` in `1..=64` (`vec3` stays legal); with a
                    // numeric element of at most 8 bytes the total is Ã¢â€°Â¤ 512 B.
                    // E3003 is the same code the `simd<T,N>` ceiling uses.
                    if lanes > 64 {
                        self.errors.push(
                            Diagnostic::error(
                                "E3003",
                                format!("`vec` lane count must be at most 64 (got {lanes})"),
                            )
                            .with_primary(segment.args[1].span, "too many lanes"),
                        );
                        return Some(self.cx.error());
                    }
                    Some(self.cx.mk(TyKind::Vector(elem, lanes)))
                } else {
                    if segment.args.len() != 3 {
                        self.errors.push(
                            Diagnostic::error("E3002", "`mat<T, R, C>` takes three arguments")
                                .with_primary(span, "wrong arity"),
                        );
                        return Some(self.cx.error());
                    }
                    let elem = self.lower_type(&segment.args[0]);
                    // Phase 30 Ã‚Â§2.14 (rev 4): a numeric element.
                    self.require_numeric_element(elem, "E3002", span);
                    let rows = const_of(&segment.args[1]).and_then(|c| self.const_expr_value(c));
                    let cols = const_of(&segment.args[2]).and_then(|c| self.const_expr_value(c));
                    let (Some(rows), Some(cols)) = (rows, cols) else {
                        self.errors.push(
                            Diagnostic::error("E3002", "`mat` dimensions must be integers")
                                .with_primary(span, "not constants"),
                        );
                        return Some(self.cx.error());
                    };
                    if rows <= 0 || cols <= 0 {
                        self.errors.push(
                            Diagnostic::error("E3002", "`mat` dimensions must be positive")
                                .with_primary(span, "not positive"),
                        );
                        return Some(self.cx.error());
                    }
                    let lanes = rows.checked_mul(cols);
                    // The size overflow (E0314) is reported first, as for `vec`.
                    if lanes.is_none()
                        || self.vector_size_overflows(elem, lanes.unwrap_or(0), span, "matrix")
                    {
                        return Some(self.cx.error());
                    }
                    // Phase 30 rev 6 (A30-08, D2/RC-11): the lane ceiling,
                    // `RÃ‚Â·C Ã¢â€°Â¤ 64` (total Ã¢â€°Â¤ 512 B). E3003.
                    if lanes.unwrap_or(0) > 64 {
                        self.errors.push(
                            Diagnostic::error(
                                "E3003",
                                format!(
                                    "`mat` lane count `RÃ‚Â·C` must be at most 64 (got {rows}Ã‚Â·{cols})"
                                ),
                            )
                            .with_primary(span, "too many lanes"),
                        );
                        return Some(self.cx.error());
                    }
                    Some(self.intern_matrix(elem, rows, cols))
                }
            }
            _ => None,
        }
    }
}
