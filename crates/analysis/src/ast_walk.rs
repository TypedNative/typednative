//! Small AST walks for the editor queries (Phase 56 rev 25).
//!
//! `ast::visit` deliberately stops at a block or closure body; the queries here
//! need the member/attribute name spans wherever they occur, so the walk visits
//! statements, expressions and declaration attributes explicitly.

use ast::*;
use span::{SourceId, Span};
use symbol::Symbol;

pub(crate) struct MemberAccess<'a> {
    pub base: &'a Expr,
    pub name: Symbol,
    pub name_span: Span,
}

#[derive(Default)]
struct Found<'a> {
    source: Option<SourceId>,
    member: Option<MemberAccess<'a>>,
    member_len: u32,
    attribute: Option<&'a Attribute>,
    attribute_len: u32,
    receiver: Option<&'a Expr>,
    receiver_len: u32,
    context: Option<&'a Expr>,
    context_len: u32,
    struct_literal: Option<&'a Expr>,
    struct_literal_len: u32,
    spans: Vec<(Span, ast::NodeId)>,
    /// Every `.name` member access, in traversal order (semantic tokens).
    members: Vec<MemberAccess<'a>>,
    /// The names of explicit `read` bindings (semantic-token `readonly`).
    reads: Vec<Span>,
    /// The names of `async function` declarations (semantic-token `async`).
    asyncs: Vec<Span>,
    /// Every type reference in the crate, including nested type arguments
    /// (semantic-token generic delimiters, Phase 56 rev 43).
    types: Vec<&'a TypeRef>,
    /// Every call expression (Phase 44 §26: `open_scope` with a literal name).
    calls: Vec<&'a Expr>,
}

fn contains(span: Span, source: Option<SourceId>, byte: u32) -> bool {
    Some(span.src) == source && !span.is_empty() && span.lo.0 <= byte && byte < span.hi.0
}

fn shorter(candidate: u32, current: u32) -> bool {
    current == 0 || candidate < current
}

impl<'a> Found<'a> {
    fn member(&mut self, base: &'a Expr, name: &'a Symbol, span: Span, byte: u32) {
        self.members.push(MemberAccess {
            base,
            name: name.clone(),
            name_span: span,
        });
        if !contains(span, self.source, byte) {
            return;
        }
        let length = span.hi.0 - span.lo.0;
        if shorter(length, self.member_len) {
            self.member = Some(MemberAccess {
                base,
                name: name.clone(),
                name_span: span,
            });
            self.member_len = length;
        }
    }

    fn attribute(&mut self, attribute: &'a Attribute, byte: u32) {
        if !contains(attribute.name_span, self.source, byte) {
            return;
        }
        let length = attribute.name_span.hi.0 - attribute.name_span.lo.0;
        if shorter(length, self.attribute_len) {
            self.attribute = Some(attribute);
            self.attribute_len = length;
        }
    }

    fn receiver(&mut self, expr: &'a Expr, byte: u32) {
        if !contains(expr.span, self.source, byte) {
            return;
        }
        let length = expr.span.hi.0 - expr.span.lo.0;
        if shorter(length, self.receiver_len) {
            self.receiver = Some(expr);
            self.receiver_len = length;
        }
    }

    fn context(&mut self, expr: &'a Expr, byte: u32) {
        if !contains(expr.span, self.source, byte) {
            return;
        }
        let length = expr.span.hi.0 - expr.span.lo.0;
        if shorter(length, self.context_len) {
            self.context = Some(expr);
            self.context_len = length;
        }
    }

    fn struct_literal(&mut self, expr: &'a Expr, byte: u32) {
        if !contains(expr.span, self.source, byte) {
            return;
        }
        let length = expr.span.hi.0 - expr.span.lo.0;
        if shorter(length, self.struct_literal_len) {
            self.struct_literal = Some(expr);
            self.struct_literal_len = length;
        }
    }
}

pub(crate) fn member_access(items: &[Item], src: SourceId, byte: u32) -> Option<MemberAccess<'_>> {
    let mut found = Found {
        source: Some(src),
        ..Found::default()
    };
    visit_items(items, byte, &mut found);
    found.member
}

/// Every member access in the crate, in traversal order (semantic tokens).
pub(crate) fn members(items: &[Item]) -> Vec<MemberAccess<'_>> {
    let mut found = Found::default();
    visit_items(items, u32::MAX, &mut found);
    found.members
}

/// The name spans of explicit `read` bindings: parameters, `let read`,
/// `for read` and closure parameters (semantic-token `readonly`).
pub(crate) fn read_names(items: &[Item]) -> Vec<Span> {
    let mut found = Found::default();
    visit_items(items, u32::MAX, &mut found);
    found.reads
}

/// The name spans of `async function` declarations (semantic-token `async`).
pub(crate) fn async_names(items: &[Item]) -> Vec<Span> {
    let mut found = Found::default();
    visit_items(items, u32::MAX, &mut found);
    found.asyncs
}

/// Every type reference in the crate, nested type arguments included.
pub(crate) fn type_refs(items: &[Item]) -> Vec<&TypeRef> {
    let mut found = Found::default();
    visit_items(items, u32::MAX, &mut found);
    found.types
}

fn collect_ty<'a>(ty: &'a TypeRef, found: &mut Found<'a>) {
    found.types.push(ty);
    for child in ast::visit::walk_ty(ty) {
        collect_ty(child, found);
    }
}

pub(crate) fn attribute_at(items: &[Item], src: SourceId, byte: u32) -> Option<&Attribute> {
    let mut found = Found {
        source: Some(src),
        ..Found::default()
    };
    visit_items(items, byte, &mut found);
    found.attribute
}

pub(crate) fn receiver_expr_at(items: &[Item], src: SourceId, byte: u32) -> Option<&Expr> {
    let mut found = Found {
        source: Some(src),
        ..Found::default()
    };
    visit_items(items, byte, &mut found);
    found.receiver
}

/// The innermost expression whose span contains `byte`.
pub(crate) fn enclosing_expr_at(items: &[Item], src: SourceId, byte: u32) -> Option<&Expr> {
    let mut found = Found {
        source: Some(src),
        ..Found::default()
    };
    visit_items(items, byte, &mut found);
    found.context
}

/// The innermost struct or variant-struct literal containing `byte`, with its
/// named fields.
pub(crate) fn struct_literal_at(
    items: &[Item],
    src: SourceId,
    byte: u32,
) -> Option<(&Expr, &[FieldInit])> {
    let mut found = Found {
        source: Some(src),
        ..Found::default()
    };
    visit_items(items, byte, &mut found);
    let expr = found.struct_literal?;
    let fields = match &expr.kind {
        ExprKind::StructLit { fields, .. } | ExprKind::VariantStructLit { fields, .. } => {
            fields.as_slice()
        }
        _ => return None,
    };
    Some((expr, fields))
}

/// Every call expression in the crate, in traversal order.
pub(crate) fn calls(items: &[Item]) -> Vec<&Expr> {
    let mut found = Found::default();
    visit_items(items, u32::MAX, &mut found);
    found.calls
}

/// Every expression span in the crate, in source order. `type_at` uses this
/// alongside the name-use index so a literal, an operator, an index, a swizzle,
/// a tuple element or a call result has a type.
pub(crate) fn expression_spans(items: &[Item]) -> Vec<(Span, ast::NodeId)> {
    let mut found = Found::default();
    visit_items(items, u32::MAX, &mut found);
    found.spans
}

fn visit_attributes<'a>(attributes: &'a [Attribute], byte: u32, found: &mut Found<'a>) {
    for attribute in attributes {
        found.attribute(attribute, byte);
    }
}

fn visit_items<'a>(items: &'a [Item], byte: u32, found: &mut Found<'a>) {
    for item in items {
        visit_item(item, byte, found);
    }
}

fn visit_item<'a>(item: &'a Item, byte: u32, found: &mut Found<'a>) {
    match item {
        Item::Export(decl) => visit_item(&decl.item, byte, found),
        Item::Internal(decl) => visit_item(&decl.item, byte, found),
        Item::ItemWhen(decl) => {
            for (_, items, _) in &decl.arms {
                visit_items(items, byte, found);
            }
            if let Some((items, _)) = &decl.else_items {
                visit_items(items, byte, found);
            }
        }
        Item::ForType(decl) => visit_items(&decl.body, byte, found),
        Item::BuildGenerator(decl) => visit_items(&decl.body, byte, found),
        Item::Fn(decl) => {
            visit_attributes(&decl.attributes, byte, found);
            if decl.is_async {
                found.asyncs.push(decl.name_span);
            }
            visit_params(&decl.params, found);
            if let Some(ret) = &decl.ret {
                collect_ty(ret, found);
            }
            visit_block(&decl.body, byte, found);
        }
        Item::Struct(decl) => {
            visit_attributes(&decl.attributes, byte, found);
            for field in &decl.fields {
                visit_attributes(&field.attributes, byte, found);
                collect_ty(&field.ty, found);
            }
            for method in &decl.methods {
                visit_method(method, byte, found);
            }
        }
        Item::Class(decl) => {
            visit_attributes(&decl.attributes, byte, found);
            for member in &decl.members {
                match member {
                    ClassMember::Field(field) => {
                        visit_attributes(&field.attributes, byte, found);
                        collect_ty(&field.ty, found);
                    }
                    ClassMember::Method(method) => visit_method(method, byte, found),
                }
            }
        }
        Item::Interface(decl) => {
            for method in &decl.methods {
                visit_method(method, byte, found);
            }
        }
        Item::Enum(decl) => {
            visit_attributes(&decl.attributes, byte, found);
            for variant in &decl.variants {
                visit_attributes(&variant.attributes, byte, found);
                for payload in &variant.payload {
                    collect_ty(payload, found);
                }
            }
        }
        Item::Distinct(decl) => visit_attributes(&decl.attributes, byte, found),
        Item::Extend(decl) => {
            for method in &decl.methods {
                visit_method(method, byte, found);
            }
        }
        Item::Implements(decl) => {
            for method in &decl.methods {
                visit_method(method, byte, found);
            }
        }
        Item::Const(decl) => {
            visit_attributes(&decl.attributes, byte, found);
            if let Some(ty) = &decl.ty {
                collect_ty(ty, found);
            }
            if let Some(init) = &decl.init {
                visit_expr(init, byte, found);
            }
        }
        Item::Global(decl) => {
            visit_attributes(&decl.attributes, byte, found);
            if let Some(ty) = &decl.ty {
                collect_ty(ty, found);
            }
            if let Some(init) = &decl.init {
                visit_expr(init, byte, found);
            }
        }
        Item::TypeAlias(decl) => collect_ty(&decl.ty, found),
        _ => {}
    }
}

fn visit_method<'a>(method: &'a MethodDecl, byte: u32, found: &mut Found<'a>) {
    visit_attributes(&method.attributes, byte, found);
    visit_params(&method.params, found);
    if let Some(ret) = &method.ret {
        collect_ty(ret, found);
    }
    if let Some(body) = &method.body {
        visit_block(body, byte, found);
    }
}

fn visit_params<'a>(params: &'a [Param], found: &mut Found<'a>) {
    for param in params {
        if param.access == Some(Access::Read) {
            found.reads.push(param.name_span);
        }
        collect_ty(&param.ty, found);
    }
}

fn visit_read_pattern(pat: &Pat, found: &mut Found<'_>) {
    if let PatKind::Binding { name_span, .. } = &pat.kind {
        found.reads.push(*name_span);
    }
    for child in ast::visit::walk_pat(pat) {
        visit_read_pattern(child, found);
    }
}

fn visit_block<'a>(block: &'a Block, byte: u32, found: &mut Found<'a>) {
    for stmt in &block.stmts {
        visit_stmt(stmt, byte, found);
    }
}

fn visit_stmt<'a>(stmt: &'a Stmt, byte: u32, found: &mut Found<'a>) {
    match &stmt.kind {
        StmtKind::Let {
            access,
            name_span,
            ty,
            init,
            pat,
            attributes,
            ..
        } => {
            visit_attributes(attributes, byte, found);
            if let Some(ty) = ty {
                collect_ty(ty, found);
            }
            if *access == Some(Access::Read) {
                match pat {
                    Some(pat) => visit_read_pattern(pat, found),
                    None => found.reads.push(*name_span),
                }
            }
            if let Some(init) = init {
                visit_expr(init, byte, found);
            }
        }
        StmtKind::Expr(expr) => visit_expr(expr, byte, found),
        StmtKind::Item(item) => visit_item(item, byte, found),
        StmtKind::If { cond, then, els } => {
            visit_expr(cond, byte, found);
            visit_block(then, byte, found);
            if let Some(els) = els {
                visit_stmt(els, byte, found);
            }
        }
        StmtKind::IfLet {
            scrutinee,
            then,
            els,
            ..
        } => {
            visit_expr(scrutinee, byte, found);
            visit_block(then, byte, found);
            if let Some(els) = els {
                visit_stmt(els, byte, found);
            }
        }
        StmtKind::Match { scrutinee, arms } => {
            visit_expr(scrutinee, byte, found);
            for arm in arms {
                visit_block(&arm.body, byte, found);
            }
        }
        StmtKind::While { cond, body } => {
            visit_expr(cond, byte, found);
            visit_block(body, byte, found);
        }
        StmtKind::WhileLet {
            scrutinee, body, ..
        } => {
            visit_expr(scrutinee, byte, found);
            visit_block(body, byte, found);
        }
        StmtKind::Region { body }
        | StmtKind::Parallel { body, .. }
        | StmtKind::Concurrent { body }
        | StmtKind::Spawn { body } => visit_block(body, byte, found),
        StmtKind::For {
            access,
            iter,
            body,
            binding_span,
            pat,
            ..
        } => {
            if *access == Some(Access::Read) {
                match pat {
                    Some(pat) => visit_read_pattern(pat, found),
                    None => found.reads.push(*binding_span),
                }
            }
            visit_expr(iter, byte, found);
            visit_block(body, byte, found);
        }
        StmtKind::ForType { body, types, .. } => {
            for ty in types {
                collect_ty(ty, found);
            }
            visit_block(body, byte, found)
        }
        StmtKind::ForField { body, of, .. } => {
            collect_ty(of, found);
            visit_block(body, byte, found)
        }
        StmtKind::ForItem { of, body, .. } => {
            visit_expr(of, byte, found);
            visit_block(body, byte, found);
        }
        StmtKind::Return(Some(expr)) => visit_expr(expr, byte, found),
        StmtKind::When { arms, else_block } => {
            for (_, body) in arms {
                visit_block(body, byte, found);
            }
            if let Some(body) = else_block {
                visit_block(body, byte, found);
            }
        }
        _ => {}
    }
}

fn visit_expr<'a>(expr: &'a Expr, byte: u32, found: &mut Found<'a>) {
    found.spans.push((expr.span, expr.id));
    if matches!(expr.kind, ExprKind::Call { .. }) {
        found.calls.push(expr);
    }
    found.context(expr, byte);
    if matches!(
        expr.kind,
        ExprKind::StructLit { .. } | ExprKind::VariantStructLit { .. }
    ) {
        found.struct_literal(expr, byte);
    }
    match &expr.kind {
        ExprKind::Field {
            base,
            name,
            name_span,
        } => {
            found.member(base, name, *name_span, byte);
            visit_expr(base, byte, found);
            return;
        }
        ExprKind::Path(_) | ExprKind::TypeRef(_) => {
            if let ExprKind::TypeRef(ty) = &expr.kind {
                collect_ty(ty, found);
                return;
            }
            found.receiver(expr, byte);
        }
        ExprKind::Is { ty, .. } => {
            collect_ty(ty, found);
        }
        ExprKind::Block(block) => {
            visit_block(block, byte, found);
            return;
        }
        ExprKind::If { cond, then, els } => {
            visit_expr(cond, byte, found);
            visit_block(then, byte, found);
            if let Some(els) = els {
                visit_expr(els, byte, found);
            }
            return;
        }
        ExprKind::Match { scrutinee, arms } => {
            visit_expr(scrutinee, byte, found);
            for arm in arms {
                visit_block(&arm.body, byte, found);
            }
            return;
        }
        ExprKind::TryElse { operand, residual } => {
            visit_expr(operand, byte, found);
            match residual {
                ElseResidual::Return => {}
                ElseResidual::Fallback(fallback) => visit_expr(fallback, byte, found),
                ElseResidual::Bind { body, .. } => visit_block(body, byte, found),
            }
            return;
        }
        ExprKind::Closure { params, ret, body } => {
            visit_params(params, found);
            if let Some(ret) = ret {
                collect_ty(ret, found);
            }
            visit_block(body, byte, found);
            return;
        }
        _ => {}
    }
    for child in ast::visit::walk_expr(expr) {
        visit_expr(child, byte, found);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Identical offsets in two modules must never select the first module.
    macro_rules! source_query {
        ($name:ident, $query:ident, $text:expr, $needle:expr, $span:expr) => {
            #[test]
            fn $name() {
                let mut sources = span::SourceMap::new();
                let foreign = sources.add("foreign.tn", $text);
                let requested = sources.add("requested.tn", $text);
                let first = parser::parse(&sources, foreign);
                assert!(first.errors.is_empty(), "{:?}", first.errors);
                let second = parser::parse_at(&sources, requested, first.next_node);
                assert!(second.errors.is_empty(), "{:?}", second.errors);
                let mut items = first.ast.items;
                items.extend(second.ast.items);
                let byte = $text.find($needle).unwrap() as u32;
                let result = $query(&items, requested, byte).unwrap();
                let get_span: fn(_) -> Span = $span;
                assert_eq!(get_span(result).src, requested);
                assert!($query(&items, SourceId(2), byte).is_none());
            }
        };
    }

    source_query!(
        member_source,
        member_access,
        "function f() { x.len(); }",
        "len",
        |access: MemberAccess<'_>| access.name_span
    );
    source_query!(
        attribute_source,
        attribute_at,
        "@inline function f() {}",
        "inline",
        |attr: &Attribute| attr.name_span
    );
    source_query!(
        receiver_source,
        receiver_expr_at,
        "function f() { value; }",
        "value",
        |expr: &Expr| expr.span
    );
    source_query!(
        context_source,
        enclosing_expr_at,
        "function f() { 123; }",
        "123",
        |expr: &Expr| expr.span
    );
    source_query!(
        struct_literal_source,
        struct_literal_at,
        "function f() { P { x: 123 }; }",
        "123",
        |(expr, _): (&Expr, &[FieldInit])| expr.span
    );
}
