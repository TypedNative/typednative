//! Binary/comparison operator checking (CR-ty-14, H1). Extracted verbatim
//! from `check/mod.rs`.

use super::*;

impl<'a> Checker<'a> {
    pub(crate) fn check_binary(
        &mut self,
        id: NodeId,
        op: BinOp,
        lhs: &Expr,
        rhs: &Expr,
        span: Span,
    ) -> TyId {
        let l = self.check_expr(lhs);
        let r = self.check_expr(rhs);
        match op {
            BinOp::And | BinOp::Or => {
                let bool_ty = self.cx.bool();
                self.expect(l, bool_ty, lhs.span);
                let bool_ty = self.cx.bool();
                self.expect(r, bool_ty, rhs.span);
                self.cx.bool()
            }
            // Phase 03 Ã‚Â§5.4n (rev 19): `lhs ?? rhs` requires an optional left
            // operand, with no truthiness. The two result shapes are
            // `T? ?? T -> T` and `T? ?? T? -> T?`; `??` is not a Ã‚Â§5.9
            // widening site, so the right operand is checked against exactly
            // `T` / `T?`.
            BinOp::Coalesce => {
                let inner = match self.cx.kind(self.cx.resolve(l)).clone() {
                    TyKind::Optional(inner) => inner,
                    TyKind::Error => return self.cx.error(),
                    _ => {
                        let found = self.cx.display(self.cx.resolve(l));
                        self.errors.push(
                            Diagnostic::error("E0301", "`??` requires an optional left operand")
                                .with_primary(lhs.span, format!("found `{found}`")),
                        );
                        return self.cx.error();
                    }
                };
                // W0301 (Phase 03 rev 24/25): with a nested optional left operand a bare
                // `none` fits both rules, and the second one is what is taken below unless
                // the expected type decides (`resolve_coalesce_by_expected`).
                if matches!(self.cx.kind(self.cx.resolve(inner)), TyKind::Optional(_))
                    && matches!(rhs.kind, ExprKind::Path(_))
                    && self.res.def_of(rhs.id).is_some_and(|def| {
                        self.defs.get(def).kind == DefKind::BuiltinVariant
                            && self.defs.get(def).name.as_ref() == "none"
                    })
                {
                    let left = self.cx.display(self.cx.resolve(l));
                    let layer = self.cx.display(self.cx.resolve(inner));
                    let warning = Diagnostic::warning(
                            "W0301",
                            format!("`??` with a nested optional `{left}` and a bare `none` fits both forms"),
                        )
                        .with_primary(
                            rhs.span,
                            format!("read as `{left} ?? {left}`: the result is `{left}`, the left operand unchanged"),
                        )
                        .with_note(Diagnostic::note(format!(
                            "to unwrap one layer instead, give the `none` a type: `let n: {layer} = none;` and write `lhs ?? n`"
                        )));
                    if !self.pending_coalesce.iter().any(|(node, ..)| *node == id) {
                        self.pending_coalesce.push((id, inner, warning));
                    }
                }
                if let TyKind::Optional(rinner) = self.cx.kind(self.cx.resolve(r)).clone() {
                    if self.cx.unify(inner, rinner) {
                        return self.cx.mk(TyKind::Optional(rinner));
                    }
                }
                if self.cx.unify(inner, r) {
                    inner
                } else {
                    self.mismatch(r, inner, rhs.span);
                    self.cx.error()
                }
            }
            BinOp::Eq | BinOp::Ne => {
                if let Some(ty) = self.check_simd_compare(l, r, span) {
                    return ty;
                }
                if self.promote_numeric_operands(lhs, rhs, l, r).is_some() {
                    return self.cx.bool();
                }
                self.check_comparison_operands(op, l, r, span, id);
                self.cx.bool()
            }
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                if let Some(ty) = self.check_simd_compare(l, r, span) {
                    return ty;
                }
                if self.promote_numeric_operands(lhs, rhs, l, r).is_some() {
                    return self.cx.bool();
                }
                self.check_comparison_operands(op, l, r, span, id);
                self.cx.bool()
            }
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                self.reject_binop_for_type(op, l, span);
                self.reject_binop_for_type(op, r, span);
                // A03-17: two strings are one E0301 with the concatenation hint.
                if self.is_str_operand(l) && self.is_str_operand(r) {
                    let label = if op == BinOp::Add {
                        "join strings with a template, e.g. `` `${a}${b}` ``"
                    } else {
                        "a string has no arithmetic operator"
                    };
                    self.errors.push(
                        Diagnostic::error(
                            "E0301",
                            format!("`{}` is not defined for the type `string`", binop_text(op)),
                        )
                        .with_primary(span, label),
                    );
                    return self.cx.error();
                }
                // Phase 03 Ã‚Â§5.4a: the arithmetic operators require two numeric
                // operands; `true + false` and `"a" + 1` are E0301. One bad
                // operand ends the expression: the mismatch that would follow
                // is a cascade of the same mistake (A03-16).
                let left_bad = self.require_numeric_operand(l, lhs.span, binop_text(op), true);
                let right_bad = self.require_numeric_operand(r, rhs.span, binop_text(op), true);
                if left_bad || right_bad {
                    return self.cx.error();
                }
                if let Some(ty) = self.check_simd_binop(l, r, span) {
                    return ty;
                }
                if let Some(ty) = self.check_matrix_binop(op, l, r, span, lhs.span, rhs.span) {
                    return ty;
                }
                if let Some(ty) = self.check_vector_binop(l, r, span, lhs.span, rhs.span) {
                    return ty;
                }
                // Phase 52 rev 3 (P52-02): mixed widths take their lossless common type.
                if let Some(common) = self.promote_numeric_operands(lhs, rhs, l, r) {
                    return common;
                }
                self.expect(l, r, span);
                l
            }
            BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shl | BinOp::Shr => {
                self.reject_binop_for_type(op, l, span);
                self.reject_binop_for_type(op, r, span);
                self.expect(l, r, span);
                l
            }
        }
    }

    /// Phase 50 Ã‚Â§3.2 (P50.3.2.4) and Ã‚Â§9.5#9 (operator absence): the comparison
    /// operators keep their built-in meaning on the primitive types and define
    /// **no** user-type dispatch backed by `Equatable`/`Comparable`. A struct,
    /// class, interface, or enum operand is a type error (**E0301**); comparison
    /// of a user type is spelled `.equals(...)`/`.compare(...)`. Mixing two
    /// different types keeps the ordinary mismatch shape.
    ///
    /// S18 (2026-11-12) reverses the user-type half for a type that **conforms**
    /// to the compiler-known protocol (`core.cmp`): `==`/`!=` resolve to
    /// `Equatable.equals`, and the ordering operators to `Comparable.compare`.
    /// A user type that does not conform keeps **E0301**.
    fn check_comparison_operands(&mut self, op: BinOp, l: TyId, r: TyId, span: Span, node: NodeId) {
        if !self.cx.unify(l, r) {
            self.mismatch(l, r, span);
            return;
        }
        let resolved = self.cx.resolve(l);
        let kind = self.cx.kind(resolved).clone();
        // Phase 30 Ã‚Â§2.14Ã¢â‚¬â€œ2.17 (rev 4): a `vec` defines `==`/`!=` (yielding
        // `bool`, true iff every lane is equal) but no ordering; a `mat` defines
        // neither.
        match &kind {
            TyKind::Vector(..) if matches!(op, BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge) => {
                self.errors.push(
                    Diagnostic::error(
                        "E0301",
                        format!(
                            "`{}` is not defined for the vector type `{}`",
                            binop_text(op),
                            self.cx.display(resolved)
                        ),
                    )
                    .with_primary(
                        span,
                        "a vector has no ordering; `==`/`!=` compare all lanes",
                    ),
                );
                return;
            }
            // Phase 03 Ã‚Â§5.11: `==`/`!=` compare the bytes; no order is defined.
            TyKind::Str if matches!(op, BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge) => {
                self.errors.push(
                    Diagnostic::error(
                        "E0301",
                        format!("`{}` is not defined for the type `string`", binop_text(op)),
                    )
                    .with_primary(span, "a string has no ordering; compare with `==`/`!=`"),
                );
                return;
            }
            TyKind::Matrix(..) => {
                self.errors.push(
                    Diagnostic::error(
                        "E0301",
                        format!(
                            "`{}` is not defined for the matrix type `{}`",
                            binop_text(op),
                            self.cx.display(resolved)
                        ),
                    )
                    .with_primary(span, "a matrix has no comparison operator"),
                );
                return;
            }
            // A52-13: a boxed `unknown` has no comparison operator (the box is two pointers
            // whose payload type is erased); the match fell through and the backend failed with
            // E0803 on `icmp eq { ptr, ptr }`. Narrow it with `is` / `try_cast<T>` first.
            TyKind::Unknown => {
                self.errors.push(
                    Diagnostic::error(
                        "E0301",
                        format!(
                            "`{}` is not defined for the type `unknown`",
                            binop_text(op)
                        ),
                    )
                    .with_primary(
                        span,
                        "an `unknown` value has no comparison operator: narrow it first with `is` or `try_cast<T>(value)`",
                    ),
                );
                return;
            }
            _ => {}
        }
        let Some(name) = user_type_kind_name(&kind) else {
            return;
        };
        // S18 (phase 50 Ã‚Â§3.2): a user type that conforms to the compiler-known
        // equality protocol compares with `==`/`!=` through `equals`.
        if matches!(op, BinOp::Eq | BinOp::Ne) {
            if let Some(iface) = self.tables.equatable_iface {
                if let Some(def) = operator_type_def(&kind) {
                    if crate::tables::implements_interface(&self.tables, def, iface) {
                        if let Some(method) = self.find_method(def, &symbol::sym("equals")) {
                            if self.operator_method_fits(method, resolved) {
                                self.operator_equals.insert(node, method);
                                return;
                            }
                        }
                    }
                }
            }
        }
        // S18 (phase 50 rev 101): the ordering operators dispatch to
        // `Comparable.compare` and test the returned `Ordering`.
        if matches!(op, BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge) {
            if let Some(iface) = self.tables.comparable_iface {
                if let Some(def) = operator_type_def(&kind) {
                    if crate::tables::implements_interface(&self.tables, def, iface) {
                        if let Some(method) = self.find_method(def, &symbol::sym("compare")) {
                            if let Some(info) = self.comparable_operator(method, resolved) {
                                self.operator_compares.insert(node, info);
                                return;
                            }
                        }
                    }
                }
            }
        }
        self.errors.push(
            Diagnostic::error(
                "E0301",
                format!(
                    "`{}` is not defined for the {name} type `{}`",
                    binop_text(op),
                    self.cx.display(resolved)
                ),
            )
            .with_primary(
                span,
                if matches!(kind, TyKind::Class(..)) {
                    // Phase 25 Ã‚Â§5.5: a class has identity, not value.
                    "a class has identity, not value: compare identity with \
                     `address_of(a) == address_of(b)`; value comparison is the \
                     class's own `.equals(...)`"
                } else {
                    "comparison of a user type is `.equals(...)`/`.compare(...)`; \
                     operators are not overloaded"
                },
            ),
        );
    }

    /// S18 (phase 50 Ã‚Â§3.2): the `equals` method a `==`/`!=` lowers to must be
    /// the protocol shape Ã¢â‚¬â€ two parameters of the operand type and a `bool`
    /// result. A same-named method with another shape falls back to **E0301**
    /// instead of producing a malformed call.
    fn operator_method_fits(&mut self, method: DefId, operand: TyId) -> bool {
        let Some(sig) = self.tables.fn_sigs.get(&method).cloned() else {
            return false;
        };
        let bool_ty = self.cx.bool();
        sig.params.len() == 2
            && self.cx.unify(sig.params[0], operand)
            && self.cx.unify(sig.params[1], operand)
            && self.cx.unify(sig.ret, bool_ty)
    }
}
