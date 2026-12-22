//! Builtin type-member queries (CR-ty-14, H1): reflection gating, `Size`/
//! `Align` completeness and the `meta_field_of` queries. Extracted verbatim
//! from `check_type_member`.

use super::*;

impl<'a> Checker<'a> {
    /// The reflection/`Size`/`Align`/meta-member block of `check_type_member`.
    /// `name` is updated to the reflection-stripped name for the caller's
    /// fall-through; `None` means the member is not one of these builtins.
    pub(crate) fn check_type_member_builtin(
        &mut self,
        name: &mut &str,
        of: TyId,
        args: &[Expr],
        span: Span,
    ) -> Option<TyId> {
        // Reflection queries are gated behind `@reflect` (E3802).
        let mut stripped = *name;
        if let Some(base) = stripped.strip_prefix("reflection_") {
            let reflected = type_def(&self.cx, of)
                .map(|def| self.tables.reflect.contains(&def))
                .unwrap_or(false);
            if !reflected {
                self.errors.push(
                    Diagnostic::error(
                        "E3802",
                        format!("`reflection_{base}` requires the type to be marked `@reflect`"),
                    )
                    .with_primary(span, "not reflected"),
                );
                return Some(self.cx.error());
            }
            stripped = base;
        }
        *name = stripped;
        // Phase 49 section 3.7 (rev 11, E4908): `T.Size` / `T.Align` need a
        // complete layout.
        if matches!(stripped, "Size" | "Align") && self.reject_incomplete_layout(of, span, stripped)
        {
            return Some(self.cx.error());
        }
        if let Some(field) = meta_field_of(stripped) {
            // The enum-introspection queries require an enum receiver; a
            // non-enum receiver is the existing wrong-receiver-type error
            // (E0302). The other aggregate queries stay lenient (they report
            // 0/empty for an unrelated type), so this check is scoped to the
            // two variant queries.
            if matches!(field, MetaField::VariantCount | MetaField::VariantIndexOf)
                && !is_enum_type(&self.cx, of)
            {
                self.errors.push(
                    Diagnostic::error("E0302", format!("`{stripped}` requires an enum type"))
                        .with_primary(span, "not an enum type"),
                );
                return Some(self.cx.error());
            }
            if meta_field_takes_str_arg(field) {
                let ok = args.len() == 1
                    && matches!(args[0].kind, ExprKind::Literal(ast::Literal::Str(_)));
                if ok {
                    return Some(self.meta_result_ty(field));
                }
                self.errors.push(
                    Diagnostic::error(
                        "E3504",
                        format!("`{stripped}::<T>(s)` requires one constant string argument"),
                    )
                    .with_primary(span, "not a constant string"),
                );
                return Some(self.cx.error());
            }
            if meta_field_is_indexed(field) {
                let want = if meta_field_is_two_indexed(field) {
                    2
                } else {
                    1
                };
                let ok = args.len() == want && args.iter().all(|a| int_literal_value(a).is_some());
                if ok {
                    return Some(self.meta_result_ty(field));
                }
                self.errors.push(
                    Diagnostic::error(
                        "E3504",
                        format!("`{stripped}::<T>(i)` requires {want} constant integer index(es)"),
                    )
                    .with_primary(span, "not a constant index"),
                );
                return Some(self.cx.error());
            }
            if args.is_empty() {
                return Some(self.meta_result_ty(field));
            }
            self.errors.push(
                Diagnostic::error(
                    "E3506",
                    format!("`{stripped}::<T>()` takes no value arguments"),
                )
                .with_primary(span, "wrong arity"),
            );
            return Some(self.cx.error());
        }
        None
    }
}
