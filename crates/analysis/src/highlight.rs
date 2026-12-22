//! Reference ranges and document-highlight access modes (Phase 56 rev 15).
//!
//! References include a coarse use at its enclosing span when no exact span was
//! recorded (the same node keeps the exact record when both exist). A document
//! highlight classifies a use as Read or Write from the enclosing assignment
//! target: the assignment node set is derived from the AST, so no compiler
//! analysis changes and no language rule is involved.

use std::collections::{BTreeMap, HashSet};

use ast::{Block, ClassMember, Expr, ExprKind, Item, MatchArm, Stmt, StmtKind};
use resolve::{DefId, UseKind, UseSite};
use span::Span;

use crate::frontend::Frontend;

/// The LSP document-highlight kind (`Text`, `Read`, `Write`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HighlightKind {
    Text,
    Read,
    Write,
}

/// One highlighted range in the requested file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Highlight {
    pub span: Span,
    pub kind: HighlightKind,
}

impl Frontend {
    /// The spans of every reference to `definition`, including a coarse use at
    /// its enclosing span. The declaration is added when requested. When the
    /// same node has both an exact and a coarse record, the exact one wins.
    pub fn reference_spans(&self, definition: DefId, include_declaration: bool) -> Vec<Span> {
        let Some(data) = self.data.as_ref() else {
            return Vec::new();
        };
        let Some(entry) = data.defs.try_get(definition) else {
            return Vec::new();
        };
        let mut spans = Vec::new();
        if include_declaration {
            spans.push(entry.name_span);
        }
        for site in best_uses(self.references(definition)) {
            spans.push(site.span);
        }
        spans.sort_by_key(|span| (span.src.0, span.lo.0, span.hi.0));
        spans.dedup();
        spans
    }

    /// The highlights for the symbol at `byte` in `src`: the declaration and
    /// every use in that file, with coarse uses at their enclosing span. A
    /// name used as an assignment target is `Write`; a value/field/storage use
    /// is `Read`; a method, type, variant or const is `Text`.
    pub fn document_highlights(&self, src: span::SourceId, byte: u32) -> Vec<Highlight> {
        let Some(data) = self.data.as_ref() else {
            return Vec::new();
        };
        let Some(definition) = self.def_at(src, byte) else {
            return Vec::new();
        };
        let writes = write_nodes(&data.flat_ast);
        let mut highlights = Vec::new();
        if let Some(span) = self.declaration_span(definition) {
            if span.src == src && !span.is_empty() {
                highlights.push(Highlight {
                    span,
                    kind: HighlightKind::Text,
                });
            }
        }
        for site in best_uses(self.references(definition)) {
            if site.span.src != src || site.span.is_empty() {
                continue;
            }
            let kind = match site.kind {
                UseKind::Method
                | UseKind::Type
                | UseKind::Variant
                | UseKind::Const
                | UseKind::OverloadCall => HighlightKind::Text,
                UseKind::Value | UseKind::Field | UseKind::Storage => {
                    if writes.contains(&site.node) {
                        HighlightKind::Write
                    } else {
                        HighlightKind::Read
                    }
                }
            };
            highlights.push(Highlight {
                span: site.span,
                kind,
            });
        }
        highlights.sort_by_key(|highlight| (highlight.span.lo.0, highlight.span.hi.0));
        highlights.dedup_by_key(|highlight| (highlight.span.lo.0, highlight.span.hi.0));
        highlights
    }
}

/// One use per node, preferring the exact record.
fn best_uses<'a>(sites: &'a [UseSite]) -> Vec<&'a UseSite> {
    let mut best: BTreeMap<u32, &'a UseSite> = BTreeMap::new();
    for site in sites {
        match best.get(&site.node.0) {
            Some(previous) if previous.exact || !site.exact => {}
            _ => {
                best.insert(site.node.0, site);
            }
        }
    }
    best.into_values().collect()
}

/// The node ids that are the target of a plain or compound assignment.
fn write_nodes(krate: &ast::Crate) -> HashSet<ast::NodeId> {
    let mut writes = HashSet::new();
    walk_items(&krate.items, &mut writes);
    writes
}

fn walk_items(items: &[Item], writes: &mut HashSet<ast::NodeId>) {
    for item in items {
        match item {
            Item::Export(decl) => walk_items(std::slice::from_ref(decl.item.as_ref()), writes),
            Item::Internal(decl) => walk_items(std::slice::from_ref(decl.item.as_ref()), writes),
            Item::ItemWhen(decl) => {
                for (_, items, _) in &decl.arms {
                    walk_items(items, writes);
                }
                if let Some((items, _)) = &decl.else_items {
                    walk_items(items, writes);
                }
            }
            Item::ForType(decl) => walk_items(&decl.body, writes),
            Item::Fn(decl) => walk_block(&decl.body, writes),
            Item::Struct(decl) => {
                for method in &decl.methods {
                    if let Some(body) = &method.body {
                        walk_block(body, writes);
                    }
                }
            }
            Item::Class(decl) => {
                for member in &decl.members {
                    if let ClassMember::Method(method) = member {
                        if let Some(body) = &method.body {
                            walk_block(body, writes);
                        }
                    }
                }
            }
            Item::Interface(decl) => {
                for method in &decl.methods {
                    if let Some(body) = &method.body {
                        walk_block(body, writes);
                    }
                }
            }
            Item::Extend(decl) => {
                for method in &decl.methods {
                    if let Some(body) = &method.body {
                        walk_block(body, writes);
                    }
                }
            }
            Item::Implements(decl) => {
                for method in &decl.methods {
                    if let Some(body) = &method.body {
                        walk_block(body, writes);
                    }
                }
            }
            Item::Const(decl) => {
                if let Some(init) = &decl.init {
                    walk_expr(init, writes);
                }
            }
            Item::Global(decl) => {
                if let Some(init) = &decl.init {
                    walk_expr(init, writes);
                }
            }
            _ => {}
        }
    }
}

fn walk_block(block: &Block, writes: &mut HashSet<ast::NodeId>) {
    for stmt in &block.stmts {
        walk_stmt(stmt, writes);
    }
}

fn walk_stmt(stmt: &Stmt, writes: &mut HashSet<ast::NodeId>) {
    match &stmt.kind {
        StmtKind::Let { init, .. } => {
            if let Some(init) = init {
                walk_expr(init, writes);
            }
        }
        StmtKind::Expr(expr) => walk_expr(expr, writes),
        StmtKind::Item(item) => walk_items(std::slice::from_ref(item), writes),
        StmtKind::If { cond, then, els } => {
            walk_expr(cond, writes);
            walk_block(then, writes);
            if let Some(els) = els {
                walk_stmt(els, writes);
            }
        }
        StmtKind::IfLet {
            scrutinee,
            then,
            els,
            ..
        } => {
            walk_expr(scrutinee, writes);
            walk_block(then, writes);
            if let Some(els) = els {
                walk_stmt(els, writes);
            }
        }
        StmtKind::Match { scrutinee, arms } => {
            walk_expr(scrutinee, writes);
            walk_arms(arms, writes);
        }
        StmtKind::While { cond, body } => {
            walk_expr(cond, writes);
            walk_block(body, writes);
        }
        StmtKind::WhileLet {
            scrutinee, body, ..
        } => {
            walk_expr(scrutinee, writes);
            walk_block(body, writes);
        }
        StmtKind::Region { body }
        | StmtKind::Parallel { body, .. }
        | StmtKind::Concurrent { body }
        | StmtKind::Spawn { body }
        | StmtKind::ForType { body, .. }
        | StmtKind::ForField { body, .. } => walk_block(body, writes),
        StmtKind::For { iter, body, .. } => {
            walk_expr(iter, writes);
            walk_block(body, writes);
        }
        StmtKind::ForItem { of, body, .. } => {
            walk_expr(of, writes);
            walk_block(body, writes);
        }
        StmtKind::Return(Some(expr)) => walk_expr(expr, writes),
        StmtKind::When { arms, else_block } => {
            for (_, body) in arms {
                walk_block(body, writes);
            }
            if let Some(body) = else_block {
                walk_block(body, writes);
            }
        }
        StmtKind::Join | StmtKind::Break | StmtKind::Continue | StmtKind::Return(None) => {}
    }
}

fn walk_arms(arms: &[MatchArm], writes: &mut HashSet<ast::NodeId>) {
    for arm in arms {
        if let Some(guard) = &arm.guard {
            walk_expr(guard, writes);
        }
        walk_block(&arm.body, writes);
    }
}

fn walk_expr(expr: &Expr, writes: &mut HashSet<ast::NodeId>) {
    match &expr.kind {
        ExprKind::Assign { target, value, .. } => {
            writes.insert(target.id);
            walk_expr(target, writes);
            walk_expr(value, writes);
        }
        ExprKind::Closure { body, .. } => walk_block(body, writes),
        ExprKind::Block(block) => walk_block(block, writes),
        ExprKind::If { cond, then, els } => {
            walk_expr(cond, writes);
            walk_block(then, writes);
            if let Some(els) = els {
                walk_expr(els, writes);
            }
        }
        ExprKind::Match { scrutinee, arms } => {
            walk_expr(scrutinee, writes);
            walk_arms(arms, writes);
        }
        ExprKind::TryElse { operand, residual } => {
            walk_expr(operand, writes);
            match residual {
                ast::ElseResidual::Return => {}
                ast::ElseResidual::Fallback(expr) => walk_expr(expr, writes),
                ast::ElseResidual::Bind { body, .. } => walk_block(body, writes),
            }
        }
        _ => {
            for child in ast::visit::walk_expr(expr) {
                walk_expr(child, writes);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::best_uses;
    use resolve::{DefId, UseKind, UseSite};
    use span::{BytePos, SourceId, Span};

    fn site(node: u32, exact: bool, lo: u32, hi: u32) -> UseSite {
        UseSite {
            def: DefId(1),
            node: ast::NodeId(node),
            span: Span::new(SourceId(0), BytePos(lo), BytePos(hi)),
            exact,
            kind: UseKind::Value,
            via_alias: false,
        }
    }

    #[test]
    fn a_coarse_use_is_kept_when_the_node_has_no_exact_record() {
        let coarse = site(7, false, 10, 20);
        let uses = [coarse];
        let best = best_uses(&uses);
        assert_eq!(best.len(), 1);
        assert_eq!(best[0].span, coarse.span);
        assert!(!best[0].exact);
    }

    #[test]
    fn an_exact_record_replaces_a_coarse_record_for_the_same_node() {
        let exact = site(7, true, 12, 18);
        let coarse = site(7, false, 10, 20);
        let uses = [coarse, exact];
        let best = best_uses(&uses);
        assert_eq!(best.len(), 1);
        assert_eq!(best[0].span, exact.span);
        assert!(best[0].exact);
    }
}
