//! AST visitor helpers and traversals (pure move from `lib.rs`).

use span::Span;

use super::node::*;

impl Crate {
    /// Replaces top-level visibility wrappers (`export`, `internal`) with their
    /// wrapped declarations. Visibility is recorded by resolution before this
    /// runs (Phase 43/44).
    pub fn flatten_exports(&mut self) {
        let mut items = Vec::with_capacity(self.items.len());
        for item in self.items.drain(..) {
            items.push(strip_visibility(item));
        }
        self.items = items;
    }
}

/// Removes nested `export`/`internal` wrappers, yielding the declaration.
fn strip_visibility(item: Item) -> Item {
    match item {
        Item::Export(decl) => strip_visibility(*decl.item),
        Item::Internal(decl) => strip_visibility(*decl.item),
        other => other,
    }
}

impl Item {
    /// Strips top-level visibility wrappers, yielding the wrapped declaration.
    pub fn unexport(&self) -> &Item {
        match self {
            Item::Export(decl) => decl.item.unexport(),
            Item::Internal(decl) => decl.item.unexport(),
            other => other,
        }
    }

    /// The visibility of the outermost wrapper (`Module` when unmodified).
    pub fn visibility(&self) -> Visibility {
        match self {
            Item::Export(_) => Visibility::Public,
            Item::Internal(_) => Visibility::Package,
            _ => Visibility::Module,
        }
    }
}

impl PredicateExpr {
    pub fn span(&self) -> Span {
        match self {
            PredicateExpr::Property { span, .. }
            | PredicateExpr::Literal { span, .. }
            | PredicateExpr::Not(_, span)
            | PredicateExpr::And(_, _, span)
            | PredicateExpr::Or(_, _, span)
            | PredicateExpr::Paren(_, span)
            | PredicateExpr::Apply { span, .. } => *span,
            PredicateExpr::Compare { span, .. } => *span,
            PredicateExpr::ConstCompare { span, .. } => *span,
            PredicateExpr::Target { span, .. } => *span,
            PredicateExpr::Satisfies { span, .. } => *span,
        }
    }
}

impl LifecycleState {
    /// The surface spelling of the state (the contextual identifier).
    pub fn as_str(self) -> &'static str {
        match self {
            LifecycleState::Uninitialized => "uninitialized",
            LifecycleState::Initializing => "initializing",
            LifecycleState::Live => "live",
            LifecycleState::Moved => "moved",
            LifecycleState::Dropped => "dropped",
        }
    }
}

/// Value of an integer literal expression, if it is one.
pub fn int_literal_value(expr: &Expr) -> Option<i64> {
    if let ExprKind::Literal(Literal::Int { raw, base }) = &expr.kind {
        let digits = raw
            .trim_start_matches("0x")
            .trim_start_matches("0o")
            .trim_start_matches("0b");
        i64::from_str_radix(&digits.replace('_', ""), *base).ok()
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Canonical walkers (CR-ast-01)
//
// Each function returns the **immediate children of the same node kind**, in
// source order. Consumers recurse by kind instead of hand-maintaining an
// exhaustive `match` per crate: adding an `ExprKind` variant forces the one
// walker below to be updated, and every consumer sees it.
//
// A closure body is a `Block` (statements), so `walk_expr` does not descend
// into it; pair it with [`block_stmts`]/[`walk_stmt`]. Likewise an `Item` nested
// in a statement is reached through `StmtKind::Item` and [`walk_item`].
// ---------------------------------------------------------------------------

/// The statements of a block, in source order.
pub fn block_stmts(block: &Block) -> &[Stmt] {
    &block.stmts
}

/// The direct child expressions of `expr`, in source order.
pub fn walk_expr(expr: &Expr) -> Vec<&Expr> {
    let mut out = Vec::new();
    match &expr.kind {
        ExprKind::Literal(_)
        | ExprKind::Path(_)
        | ExprKind::ContextualVariant { .. }
        | ExprKind::TypeRef(_)
        | ExprKind::Error => {}
        ExprKind::Binary { lhs, rhs, .. } => {
            out.push(lhs.as_ref());
            out.push(rhs.as_ref());
        }
        ExprKind::Unary { operand, .. } | ExprKind::Move(operand) | ExprKind::Await(operand) => {
            out.push(operand.as_ref())
        }
        ExprKind::ParallelFor { lowered, .. } => out.push(lowered.as_ref()),
        ExprKind::Call { callee, args } => {
            out.push(callee.as_ref());
            out.extend(args);
        }
        ExprKind::Arg { value, .. } => out.push(value.as_ref()),
        ExprKind::Field { base, .. } => out.push(base.as_ref()),
        ExprKind::Index { base, index } => {
            out.push(base.as_ref());
            out.push(index.as_ref());
        }
        ExprKind::Projection { base, handle } => {
            out.push(base.as_ref());
            out.push(handle.as_ref());
        }
        ExprKind::StructLit { fields, .. } => {
            for field in fields {
                if let Some(value) = &field.value {
                    out.push(value);
                }
            }
        }
        ExprKind::VariantStructLit { base, fields, .. } => {
            out.push(base.as_ref());
            for field in fields {
                if let Some(value) = &field.value {
                    out.push(value);
                }
            }
        }
        ExprKind::Template { parts } => {
            for part in parts {
                if let TemplatePart::Interp(value) = part {
                    out.push(value);
                }
            }
        }
        ExprKind::Is { scrutinee, .. } => out.push(scrutinee.as_ref()),
        ExprKind::TryElse { operand, .. } => out.push(operand.as_ref()),
        ExprKind::Closure { .. } => {}
        ExprKind::Tuple(elems) | ExprKind::Array(elems) => out.extend(elems),
        ExprKind::ArrayRepeat { value, count } => {
            out.push(value.as_ref());
            out.push(count.as_ref());
        }
        ExprKind::Block(_) => {}
        ExprKind::If { cond, els, .. } => {
            out.push(cond.as_ref());
            if let Some(els) = els {
                out.push(els.as_ref());
            }
        }
        ExprKind::Match { scrutinee, arms } => {
            out.push(scrutinee.as_ref());
            for arm in arms {
                if let Some(guard) = &arm.guard {
                    out.push(guard);
                }
            }
        }
        ExprKind::ResultCtor { value, .. } => out.push(value.as_ref()),
        ExprKind::Range { start, end, .. } => {
            if let Some(start) = start {
                out.push(start.as_ref());
            }
            if let Some(end) = end {
                out.push(end.as_ref());
            }
        }
        ExprKind::Assign { target, value, .. } => {
            out.push(target.as_ref());
            out.push(value.as_ref());
        }
    }
    out
}

/// The direct child statements of `stmt`, in source order.
pub fn walk_stmt(stmt: &Stmt) -> Vec<&Stmt> {
    let mut out = Vec::new();
    match &stmt.kind {
        StmtKind::Let { .. }
        | StmtKind::Expr(_)
        | StmtKind::Item(_)
        | StmtKind::Join
        | StmtKind::Break
        | StmtKind::Continue
        | StmtKind::Return(_) => {}
        StmtKind::If { then, els, .. } | StmtKind::IfLet { then, els, .. } => {
            out.extend(&then.stmts);
            if let Some(els) = els {
                out.push(els.as_ref());
            }
        }
        StmtKind::Match { arms, .. } => {
            for arm in arms {
                out.extend(&arm.body.stmts);
            }
        }
        StmtKind::While { body, .. }
        | StmtKind::WhileLet { body, .. }
        | StmtKind::Region { body }
        | StmtKind::Parallel { body, .. }
        | StmtKind::Concurrent { body }
        | StmtKind::Spawn { body }
        | StmtKind::For { body, .. }
        | StmtKind::ForType { body, .. }
        | StmtKind::ForField { body, .. }
        | StmtKind::ForItem { body, .. } => out.extend(&body.stmts),
        StmtKind::When { arms, else_block } => {
            for (_, body) in arms {
                out.extend(&body.stmts);
            }
            if let Some(block) = else_block {
                out.extend(&block.stmts);
            }
        }
    }
    out
}

/// The direct child patterns of `pat`, in source order.
pub fn walk_pat(pat: &Pat) -> Vec<&Pat> {
    let mut out = Vec::new();
    match &pat.kind {
        PatKind::Wild | PatKind::None | PatKind::Binding { .. } | PatKind::Literal(_) => {}
        PatKind::Result { sub, .. } => out.push(sub.as_ref()),
        PatKind::Tuple(pats) | PatKind::Or(pats) | PatKind::Enum { args: pats, .. } => {
            out.extend(pats);
        }
        PatKind::Struct { fields, .. } => {
            for (_, sub) in fields {
                if let Some(sub) = sub {
                    out.push(sub);
                }
            }
        }
        PatKind::Range { .. } => {}
    }
    out
}

/// The direct child type references of `ty`, in source order.
pub fn walk_ty(ty: &TypeRef) -> Vec<&TypeRef> {
    let mut out = Vec::new();
    match &ty.kind {
        TypeRefKind::Path { segments } => {
            for segment in segments {
                out.extend(&segment.args);
            }
        }
        TypeRefKind::Tuple(types) => out.extend(types),
        TypeRefKind::Array { elem, .. } | TypeRefKind::Slice(elem) => out.push(elem.as_ref()),
        TypeRefKind::Func { params, ret, .. } => {
            out.extend(params);
            out.push(ret.as_ref());
        }
        TypeRefKind::Optional(inner)
        | TypeRefKind::Access { ty: inner, .. }
        | TypeRefKind::PackExpansion(inner) => out.push(inner.as_ref()),
        TypeRefKind::Const(_) | TypeRefKind::Error => {}
    }
    out
}

/// The direct child items of `item`: a visibility wrapper's item and a build
/// generator's body. A function body's statements are reached through
/// [`walk_stmt`]/[`StmtKind::Item`].
pub fn walk_item(item: &Item) -> Vec<&Item> {
    let mut out = Vec::new();
    match item {
        Item::Export(decl) => out.push(decl.item.as_ref()),
        Item::Internal(decl) => out.push(decl.item.as_ref()),
        Item::BuildGenerator(decl) => out.extend(&decl.body),
        Item::ItemWhen(decl) => {
            for (_, items, _) in &decl.arms {
                out.extend(items);
            }
            if let Some((items, _)) = &decl.else_items {
                out.extend(items);
            }
        }
        Item::ForType(decl) => out.extend(&decl.body),
        _ => {}
    }
    out
}

#[cfg(test)]
mod walker_tests {
    use super::*;
    use span::{BytePos, SourceId};
    use symbol::sym;

    fn span() -> Span {
        Span::new(SourceId(0), BytePos(0), BytePos(0))
    }

    fn expr(kind: ExprKind) -> Expr {
        Expr {
            id: NodeId(0),
            span: span(),
            kind,
        }
    }

    fn path(name: &str) -> Expr {
        expr(ExprKind::Path(sym(name)))
    }

    fn ty(kind: TypeRefKind) -> TypeRef {
        TypeRef {
            id: NodeId(0),
            span: span(),
            kind,
        }
    }

    fn block(stmts: Vec<Stmt>) -> Block {
        Block {
            id: NodeId(0),
            span: span(),
            stmts,
        }
    }

    fn stmt(kind: StmtKind) -> Stmt {
        Stmt {
            id: NodeId(0),
            span: span(),
            kind,
        }
    }

    #[test]
    fn walks_expressions_in_order() {
        let tree = expr(ExprKind::Binary {
            op: BinOp::Add,
            lhs: Box::new(path("a")),
            rhs: Box::new(expr(ExprKind::Unary {
                op: UnOp::Neg,
                operand: Box::new(path("b")),
            })),
        });
        let children = walk_expr(&tree);
        assert_eq!(children.len(), 2);
        assert!(matches!(children[0].kind, ExprKind::Path(ref n) if n == &sym("a")));
        assert!(matches!(children[1].kind, ExprKind::Unary { .. }));
        assert_eq!(walk_expr(children[1]).len(), 1);
    }

    #[test]
    fn walks_patterns_types_and_items() {
        let pattern = Pat {
            id: NodeId(0),
            span: span(),
            kind: PatKind::Tuple(vec![
                Pat {
                    id: NodeId(0),
                    span: span(),
                    kind: PatKind::Binding {
                        access: None,
                        name: sym("x"),
                        name_span: span(),
                    },
                },
                Pat {
                    id: NodeId(0),
                    span: span(),
                    kind: PatKind::Enum {
                        path: sym("E"),
                        path_span: span(),
                        dot_span: Some(span()),
                        args: vec![Pat {
                            id: NodeId(0),
                            span: span(),
                            kind: PatKind::Wild,
                        }],
                        fields: None,
                        dotted: true,
                    },
                },
            ]),
        };
        assert_eq!(walk_pat(&pattern).len(), 2);

        let function_ty = ty(TypeRefKind::Func {
            abi: None,
            params: vec![ty(TypeRefKind::Path {
                segments: vec![TypeSegment {
                    name: sym("T"),
                    args: vec![ty(TypeRefKind::Slice(Box::new(ty(TypeRefKind::Path {
                        segments: Vec::new(),
                    }))))],
                    span: span(),
                    args_span: None,
                }],
            })],
            ret: Box::new(ty(TypeRefKind::Tuple(Vec::new()))),
        });
        let children = walk_ty(&function_ty);
        assert_eq!(children.len(), 2, "the parameter and the return");
        assert_eq!(walk_ty(children[0]).len(), 1, "the generic argument");

        let generator = Item::BuildGenerator(BuildGeneratorDecl {
            id: NodeId(0),
            span: span(),
            name: sym("gen"),
            inputs: Vec::new(),
            body: vec![Item::Import(ImportDecl {
                id: NodeId(0),
                span: span(),
                path: Vec::new(),
                segment_spans: Vec::new(),
                alias: None,
                alias_span: None,
                exported: false,
            })],
        });
        assert_eq!(walk_item(&generator).len(), 1);
    }

    #[test]
    fn walks_nested_statements() {
        let if_stmt = stmt(StmtKind::If {
            cond: path("c"),
            then: block(vec![stmt(StmtKind::Return(None))]),
            els: Some(Box::new(stmt(StmtKind::Break))),
        });
        let children = walk_stmt(&if_stmt);
        assert_eq!(children.len(), 2, "the then statement and the else branch");
        assert!(matches!(children[0].kind, StmtKind::Return(_)));
        assert!(matches!(children[1].kind, StmtKind::Break));
    }
}
