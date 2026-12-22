//! A04-05 (phase-04 §9): **structural validation of the HIR**.
//!
//! Lowering runs after a successful type check, so every node it produces must be
//! well formed: it has a concrete type (no inference variable survives), it is never
//! the surface `Expr::Error` placeholder, and a local read names a declared local. The
//! checker and the lowering are supposed to make all three true; a violation means the
//! two layers disagree, which is exactly the class of defect that otherwise reaches
//! analyses and codegen as a silent `unit`/garbage value.
//!
//! The check runs per expression while the tree is built (`hir::lower` calls
//! [`check_expr`] on each node) and is reported through `Lowered::errors` as
//! **E9000**, the internal-compiler-error class phase-00 reserves for this.

use crate::data::{Expr, LocalDecl};
use diag::Diagnostic;
use ty::{TyCtx, TyKind};

/// Validates one lowered expression. Returns the diagnostics to report (empty when the
/// node is well formed).
pub fn check_expr(expr: &Expr, cx: &TyCtx, locals: &[LocalDecl]) -> Vec<Diagnostic> {
    let mut out = Vec::new();

    if let Expr::Error(_) = expr {
        out.push(Diagnostic::error(
            "E9000",
            "internal compiler error: the HIR contains a surface `Expr::Error` node after a \
             successful type check (phase-04 §9)",
        ));
    }

    let ty = crate::report::expr_type(expr);
    if matches!(cx.kind(cx.resolve(ty)), TyKind::Infer(_)) {
        out.push(Diagnostic::error(
            "E9000",
            "internal compiler error: a HIR expression has an unresolved inference type after a \
             successful type check (phase-04 §9)",
        ));
    }

    if let Expr::Local(local, _, span) = expr {
        if !locals.iter().any(|decl| decl.id == *local) {
            out.push(
                Diagnostic::error(
                    "E9000",
                    format!(
                        "internal compiler error: a HIR read names local {local}, which the body \
                         does not declare (phase-04 §9)"
                    ),
                )
                .with_primary(*span, "undeclared local"),
            );
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::Const;
    use span::{BytePos, SourceId, SourceMap, Span};

    /// A tiny checked program, for a real `TyCtx`.
    fn ctx(text: &str) -> (TyCtx, Vec<LocalDecl>) {
        let mut sm = SourceMap::new();
        let src = sm.add("t.tn", text);
        let parsed = parser::parse(&sm, src);
        let resolved = resolve::resolve(&parsed.ast, src);
        let checked = ty::check(&parsed.ast, &resolved.defs, &resolved.res);
        let locals = vec![LocalDecl {
            id: 0,
            def: None,
            name: symbol::sym("x"),
            ty: checked.cx.i32_id(),
            access: crate::data::HirAccess::Owned,
            storage: None,
            span: Span::new(SourceId(0), BytePos(0), BytePos(0)),
            align: None,
            parallel: None,
        }];
        (checked.cx, locals)
    }

    #[test]
    fn a_well_formed_expression_passes() {
        let (cx, locals) = ctx("function f(): i32 { return 1; }");
        let unit = cx.unit_id();
        let expr = Expr::Const(Const::Unit, unit);
        assert!(check_expr(&expr, &cx, &locals).is_empty());
    }

    #[test]
    fn a_surface_error_node_is_reported() {
        let (cx, locals) = ctx("function f(): i32 { return 1; }");
        let unit = cx.unit_id();
        let expr = Expr::Error(unit);
        let diagnostics = check_expr(&expr, &cx, &locals);
        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        assert_eq!(diagnostics[0].code, "E9000");
        assert!(diagnostics[0].message.contains("surface `Expr::Error`"));
    }

    #[test]
    fn an_unresolved_inference_type_is_reported() {
        let (mut cx, locals) = ctx("function f(): i32 { return 1; }");
        let infer = cx.fresh();
        let expr = Expr::Const(Const::Unit, infer);
        let diagnostics = check_expr(&expr, &cx, &locals);
        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        assert_eq!(diagnostics[0].code, "E9000");
        assert!(diagnostics[0].message.contains("unresolved inference type"));
    }

    #[test]
    fn an_undeclared_local_read_is_reported() {
        let (cx, locals) = ctx("function f(): i32 { return 1; }");
        let i32_ty = cx.i32_id();
        let span = Span::new(SourceId(0), BytePos(0), BytePos(1));
        // Local 7 is not in `locals`.
        let expr = Expr::Local(7, i32_ty, span);
        let diagnostics = check_expr(&expr, &cx, &locals);
        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        assert_eq!(diagnostics[0].code, "E9000");
        assert!(diagnostics[0].message.contains("local 7"));
    }

    #[test]
    fn a_declared_local_read_passes() {
        let (cx, locals) = ctx("function f(): i32 { return 1; }");
        let i32_ty = cx.i32_id();
        let span = Span::new(SourceId(0), BytePos(0), BytePos(1));
        let expr = Expr::Local(0, i32_ty, span);
        assert!(check_expr(&expr, &cx, &locals).is_empty());
    }
}
