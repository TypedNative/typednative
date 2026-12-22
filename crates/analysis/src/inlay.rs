//! Inlay hints (LSP F2 and F13, Phase 56 section 5.13).
//!
//! Three kinds of hint are produced:
//! - the inferred type of an unannotated `let`/`const` binding, at the end of
//!   its name;
//! - the declared parameter name before each explicit call argument;
//! - the binding type of a `for` element/index variable and of a
//!   `match`/`if let`/`while let` pattern binding, at the end of its name.
//!
//! The query walks statement bodies (including nested blocks). A binding
//! inside a closure body or a block expression is reached through the
//! expression walk.

use ast::{
    Access, Block, ClassMember, Expr, ExprKind, Item, MethodDecl, Pat, PatKind, Stmt, StmtKind,
    TypeRefKind,
};
use span::{BytePos, SourceId};
use ty::TyKind;

use crate::frontend::{Frontend, FrontendData};
use crate::signature::{call_definition, receiver_offset};
use crate::typetext::type_text;

/// The hint kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InlayKind {
    Type,
    Parameter,
}

/// One inlay hint. `offset` is the byte position where the hint is shown:
/// immediately after the binding name for a type hint, and immediately before
/// the argument for a parameter hint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlayHint {
    pub offset: BytePos,
    pub label: String,
    pub kind: InlayKind,
}

impl Frontend {
    /// The inlay hints of `src`, optionally filtered to the byte range
    /// `[lo, hi]` (the visible editor range).
    pub fn inlay_hints(&self, src: SourceId, range: Option<(u32, u32)>) -> Vec<InlayHint> {
        let Some(data) = self.data.as_ref() else {
            return Vec::new();
        };
        let Some(file) = self.sources.try_file(src) else {
            return Vec::new();
        };
        let text = file.text();
        let mut hints = Vec::new();
        for item in &data.flat_ast.items {
            if item.span().src != src {
                continue;
            }
            collect_item(item, data, text, src, range, &mut hints);
        }
        hints.sort_by_key(|hint| hint.offset.0);
        hints.dedup_by(|left, right| left.offset == right.offset && left.label == right.label);
        hints
    }
}

fn collect_item(
    item: &Item,
    data: &FrontendData,
    text: &str,
    src: SourceId,
    range: Option<(u32, u32)>,
    out: &mut Vec<InlayHint>,
) {
    match item {
        Item::Export(decl) => collect_item(&decl.item, data, text, src, range, out),
        Item::Internal(decl) => collect_item(&decl.item, data, text, src, range, out),
        Item::ItemWhen(decl) => {
            for (_, items, _) in &decl.arms {
                for item in items {
                    collect_item(item, data, text, src, range, out);
                }
            }
            if let Some((items, _)) = &decl.else_items {
                for item in items {
                    collect_item(item, data, text, src, range, out);
                }
            }
        }
        Item::ForType(decl) => {
            for item in &decl.body {
                collect_item(item, data, text, src, range, out);
            }
        }
        Item::Fn(decl) => collect_block(&decl.body, data, text, src, range, out),
        Item::Struct(decl) => {
            for method in &decl.methods {
                collect_method(method, data, text, src, range, out);
            }
        }
        Item::Class(decl) => {
            for member in &decl.members {
                if let ClassMember::Method(method) = member {
                    collect_method(method, data, text, src, range, out);
                }
            }
        }
        Item::Interface(decl) => {
            for method in &decl.methods {
                collect_method(method, data, text, src, range, out);
            }
        }
        Item::Extend(decl) => {
            for method in &decl.methods {
                collect_method(method, data, text, src, range, out);
            }
        }
        Item::Implements(decl) => {
            for method in &decl.methods {
                collect_method(method, data, text, src, range, out);
            }
        }
        Item::Const(decl) => {
            if let Some(init) = &decl.init {
                collect_expr(init, data, text, src, range, out);
            }
        }
        Item::Global(decl) => {
            if let Some(init) = &decl.init {
                collect_expr(init, data, text, src, range, out);
            }
        }
        Item::TypePredicate(_)
        | Item::TypeAlias(_)
        | Item::Distinct(_)
        | Item::Enum(_)
        | Item::Overload(_)
        | Item::BuildInput(_)
        | Item::BuildGenerator(_)
        | Item::Import(_)
        | Item::CImport(_) => {}
    }
}

fn collect_method(
    method: &MethodDecl,
    data: &FrontendData,
    text: &str,
    src: SourceId,
    range: Option<(u32, u32)>,
    out: &mut Vec<InlayHint>,
) {
    if let Some(body) = &method.body {
        collect_block(body, data, text, src, range, out);
    }
}

fn collect_block(
    block: &Block,
    data: &FrontendData,
    text: &str,
    src: SourceId,
    range: Option<(u32, u32)>,
    out: &mut Vec<InlayHint>,
) {
    for stmt in &block.stmts {
        collect_stmt(stmt, data, text, src, range, out);
    }
}

fn collect_stmt(
    stmt: &Stmt,
    data: &FrontendData,
    text: &str,
    src: SourceId,
    range: Option<(u32, u32)>,
    out: &mut Vec<InlayHint>,
) {
    if let StmtKind::Let {
        access,
        name_span,
        ty: None,
        init: Some(_),
        pat: None,
        parallel: None,
        ..
    } = &stmt.kind
    {
        type_hint(stmt.id, *name_span, *access, data, src, range, out);
    }
    // The element/index binding of a `for` loop. A destructuring pattern is
    // covered by the pattern walk below; a structural `for type`/`for field`/
    // `for item` binding is a compile-time handle, not a value.
    if let StmtKind::For {
        access,
        binding_span,
        pat: None,
        ..
    } = &stmt.kind
    {
        type_hint(stmt.id, *binding_span, *access, data, src, range, out);
    }
    if let StmtKind::For {
        access,
        pat: Some(pat),
        ..
    } = &stmt.kind
    {
        collect_pat(pat, *access, data, src, range, out);
    }
    // The structural loops bind a compile-time handle, not a value with a
    // type. The label says which handle it is (Phase 56 rev 34).
    if let StmtKind::ForType { binding_span, .. } = &stmt.kind {
        handle_hint(*binding_span, "type", src, range, out);
    }
    if let StmtKind::ForField { binding_span, .. } = &stmt.kind {
        handle_hint(*binding_span, "field", src, range, out);
    }
    if let StmtKind::ForItem { binding_span, .. } = &stmt.kind {
        handle_hint(*binding_span, "item", src, range, out);
    }
    if let StmtKind::IfLet { pat, .. } | StmtKind::WhileLet { pat, .. } = &stmt.kind {
        collect_pat(pat, None, data, src, range, out);
    }
    if let StmtKind::Match { arms, .. } = &stmt.kind {
        for arm in arms {
            collect_pat(&arm.pat, None, data, src, range, out);
        }
    }
    for expression in statement_expressions(stmt) {
        collect_expr(expression, data, text, src, range, out);
    }
    if let StmtKind::Item(item) = &stmt.kind {
        collect_item(item, data, text, src, range, out);
    }
    for child in ast::visit::walk_stmt(stmt) {
        collect_stmt(child, data, text, src, range, out);
    }
}

/// A type hint at the end of a binding's name span (Section 5.13). The
/// resolved type is recorded at the enclosing statement or pattern node.
fn type_hint(
    node: ast::NodeId,
    name_span: span::Span,
    access: Option<Access>,
    data: &FrontendData,
    src: SourceId,
    range: Option<(u32, u32)>,
    out: &mut Vec<InlayHint>,
) {
    if name_span.src != src || !visible(range, name_span.hi.0) {
        return;
    }
    let Some(ty) = data.check.types.get(&node).copied() else {
        return;
    };
    if is_open(&data.check, ty) {
        return;
    }
    out.push(InlayHint {
        offset: name_span.hi,
        label: type_label(data, ty, access),
        kind: InlayKind::Type,
    });
}

/// The visible type label. An explicit binding access is appended, so a reader
/// can tell `let write x` from an owning `let x` without opening the source
/// text (Phase 56 rev 34).
fn type_label(data: &FrontendData, ty: ty::TyId, access: Option<Access>) -> String {
    let ty = type_text(data, ty);
    match access {
        Some(Access::Read) => format!(": {ty} [read]"),
        Some(Access::Write) => format!(": {ty} [write]"),
        Some(Access::Move) => format!(": {ty} [move]"),
        None => format!(": {ty}"),
    }
}

fn collect_pat(
    pat: &Pat,
    access: Option<Access>,
    data: &FrontendData,
    src: SourceId,
    range: Option<(u32, u32)>,
    out: &mut Vec<InlayHint>,
) {
    if let PatKind::Binding { name_span, .. } = &pat.kind {
        if name_span.src == src && visible(range, name_span.hi.0) {
            if let Some(ty) = data.check.types.get(&pat.id).copied() {
                if !is_open(&data.check, ty) {
                    out.push(InlayHint {
                        offset: name_span.hi,
                        label: type_label(data, ty, access),
                        kind: InlayKind::Type,
                    });
                }
            }
        }
    }
    for child in ast::visit::walk_pat(pat) {
        collect_pat(child, access, data, src, range, out);
    }
}

fn collect_expr(
    expression: &Expr,
    data: &FrontendData,
    text: &str,
    src: SourceId,
    range: Option<(u32, u32)>,
    out: &mut Vec<InlayHint>,
) {
    if let ExprKind::Call { args, .. } = &expression.kind {
        collect_parameter_hints(expression, args, data, text, src, range, out);
    }
    collect_numeric_hints(expression, data, src, range, out);
    // `walk_expr` exposes the operands but not the blocks a closure, a block
    // expression, an `if` arm or a `match` arm contains.
    match &expression.kind {
        ExprKind::Closure { params, body, .. } => {
            collect_closure_params(expression, params, data, src, range, out);
            collect_block(body, data, text, src, range, out);
        }
        ExprKind::Block(block) => collect_block(block, data, text, src, range, out),
        ExprKind::If { then, .. } => collect_block(then, data, text, src, range, out),
        ExprKind::Match { arms, .. } => {
            for arm in arms {
                collect_pat(&arm.pat, None, data, src, range, out);
                collect_block(&arm.body, data, text, src, range, out);
            }
        }
        ExprKind::TryElse { residual, .. } => match residual {
            ast::ElseResidual::Return => {}
            ast::ElseResidual::Fallback(expr) => collect_expr(expr, data, text, src, range, out),
            ast::ElseResidual::Bind { body, .. } => {
                collect_block(body, data, text, src, range, out)
            }
        },
        _ => {}
    }
    for child in ast::visit::walk_expr(expression) {
        collect_expr(child, data, text, src, range, out);
    }
}

/// The inferred types of an unannotated closure parameter (Phase 56 rev 34).
/// The checker records the closure expression's function type, so the hint
/// comes from that signature rather than from a second inference.
fn collect_closure_params(
    closure: &Expr,
    params: &[ast::Param],
    data: &FrontendData,
    src: SourceId,
    range: Option<(u32, u32)>,
    out: &mut Vec<InlayHint>,
) {
    let Some(ty) = data.check.types.get(&closure.id).copied() else {
        return;
    };
    let TyKind::Func(signature) = data.check.cx.kind(data.check.cx.resolve(ty)) else {
        return;
    };
    for (index, param) in params.iter().enumerate() {
        if !matches!(param.ty.kind, TypeRefKind::Error) {
            continue;
        }
        if param.name_span.src != src || !visible(range, param.name_span.hi.0) {
            continue;
        }
        let Some(ty) = signature.params.get(index).copied() else {
            continue;
        };
        if is_open(&data.check, ty) {
            continue;
        }
        out.push(InlayHint {
            offset: param.name_span.hi,
            label: type_label(data, ty, param.access),
            kind: InlayKind::Type,
        });
    }
}

/// A parameter-name hint before each explicit argument of a call whose
/// declaration the checker selected (Section 5.13, rev 16).
fn collect_parameter_hints(
    call: &Expr,
    args: &[Expr],
    data: &FrontendData,
    text: &str,
    src: SourceId,
    range: Option<(u32, u32)>,
    out: &mut Vec<InlayHint>,
) {
    let Some(definition) = call_definition(data, call) else {
        return;
    };
    let Some(signature) = data.check.tables.fn_sigs.get(&definition) else {
        return;
    };
    let Some(parameter_defs) = data.check.tables.fn_param_defs.get(&definition) else {
        return;
    };
    let offset = receiver_offset(data, call);
    for (index, argument) in args.iter().enumerate() {
        let declared = index + offset;
        if declared >= signature.params.len() {
            break;
        }
        let Some(name) = parameter_defs
            .get(declared)
            .and_then(|definition| data.defs.try_get(*definition))
            .map(|definition| definition.name.to_string())
        else {
            continue;
        };
        if argument.span.src != src || !visible(range, argument.span.lo.0) {
            continue;
        }
        let written = text
            .get(argument.span.lo.to_usize()..argument.span.hi.to_usize())
            .unwrap_or("")
            .trim();
        if written == name {
            continue;
        }
        out.push(InlayHint {
            offset: argument.span.lo,
            label: format!("{name}: "),
            kind: InlayKind::Parameter,
        });
    }
}

/// The implicit numeric widening of an expression and the result type of an
/// arithmetic operator that promoted an operand (Phase 56 rev 46). The checker
/// records each converted node in `CheckResult::numeric_coercions`; an operator
/// hint is shown only when one of its operands was converted, so an ordinary
/// `i32 + i32` stays quiet.
fn collect_numeric_hints(
    expression: &Expr,
    data: &FrontendData,
    src: SourceId,
    range: Option<(u32, u32)>,
    out: &mut Vec<InlayHint>,
) {
    if expression.span.src != src {
        return;
    }
    if visible(range, expression.span.lo.0) {
        if let Some(target) = data.check.numeric_coercions.get(&expression.id).copied() {
            if !is_open(&data.check, target) {
                out.push(InlayHint {
                    offset: expression.span.lo,
                    label: format!("as {} ", type_text(data, target)),
                    kind: InlayKind::Type,
                });
            }
        }
    }
    let ExprKind::Binary { op, lhs, rhs } = &expression.kind else {
        return;
    };
    if !matches!(
        op,
        ast::BinOp::Add | ast::BinOp::Sub | ast::BinOp::Mul | ast::BinOp::Div | ast::BinOp::Rem
    ) {
        return;
    }
    let promoted = data.check.numeric_coercions.contains_key(&lhs.id)
        || data.check.numeric_coercions.contains_key(&rhs.id);
    if !promoted {
        return;
    }
    if !visible(range, expression.span.hi.0) {
        return;
    }
    let Some(result) = data.check.types.get(&expression.id).copied() else {
        return;
    };
    if is_open(&data.check, result) {
        return;
    }
    out.push(InlayHint {
        offset: expression.span.hi,
        label: type_label(data, result, None),
        kind: InlayKind::Type,
    });
}

fn handle_hint(
    name_span: span::Span,
    handle: &str,
    src: SourceId,
    range: Option<(u32, u32)>,
    out: &mut Vec<InlayHint>,
) {
    if name_span.src == src && visible(range, name_span.hi.0) {
        out.push(InlayHint {
            offset: name_span.hi,
            label: format!(": {handle} handle"),
            kind: InlayKind::Type,
        });
    }
}

fn visible(range: Option<(u32, u32)>, offset: u32) -> bool {
    range
        .map(|(lo, hi)| offset >= lo && offset <= hi)
        .unwrap_or(true)
}

/// The expressions a statement evaluates directly. Nested blocks are reached
/// through `walk_stmt`, and nested closures/blocks through `collect_expr`.
fn statement_expressions(stmt: &Stmt) -> Vec<&Expr> {
    let mut out = Vec::new();
    match &stmt.kind {
        StmtKind::Let {
            init: Some(init), ..
        } => out.push(init),
        StmtKind::Expr(expression) => out.push(expression),
        StmtKind::If { cond, .. } => out.push(cond),
        StmtKind::IfLet { scrutinee, .. } => out.push(scrutinee),
        StmtKind::Match { scrutinee, .. } => out.push(scrutinee),
        StmtKind::While { cond, .. } => out.push(cond),
        StmtKind::WhileLet { scrutinee, .. } => out.push(scrutinee),
        StmtKind::For { iter, .. } => out.push(iter),
        StmtKind::ForItem { of, .. } => out.push(of),
        StmtKind::Return(Some(value)) => out.push(value),
        _ => {}
    }
    out
}

/// True when the binding type still contains an inference variable or an error
/// type. Displaying it would show `_`/`<error>` instead of a real type.
fn is_open(check: &ty::tables::CheckResult, ty: ty::TyId) -> bool {
    match check.cx.kind(check.cx.resolve(ty)) {
        TyKind::Infer(_) | TyKind::Error => true,
        TyKind::Optional(inner) | TyKind::Slice(inner) | TyKind::OwnedSlice(inner) => {
            is_open(check, *inner)
        }
        TyKind::Result(ok, err) => is_open(check, *ok) || is_open(check, *err),
        TyKind::Tuple(elements) | TyKind::TypeSet(elements) => {
            elements.iter().any(|element| is_open(check, *element))
        }
        TyKind::Array(inner, _)
        | TyKind::Ptr(inner)
        | TyKind::NonNull(inner)
        | TyKind::Pinned(inner)
        | TyKind::AlignedPtr(inner, _)
        | TyKind::RawColumn(inner)
        | TyKind::Vector(inner, _)
        | TyKind::Matrix(inner, _, _)
        | TyKind::Simd(inner, _)
        | TyKind::Range(inner, _)
        | TyKind::RangeFrom(inner)
        | TyKind::RangeTo(inner, _)
        | TyKind::PackElement(inner, _) => is_open(check, *inner),
        TyKind::Func(signature) => {
            signature.params.iter().any(|ty| is_open(check, *ty)) || is_open(check, signature.ret)
        }
        TyKind::PackTuple { fixed, pack } => {
            fixed.iter().any(|ty| is_open(check, *ty)) || pack.is_some_and(|ty| is_open(check, ty))
        }
        _ => false,
    }
}
