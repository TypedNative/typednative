//! Call hierarchy: the function or method at a position and its incoming and
//! outgoing calls (Phase 56 section 5.20).
//!
//! The index is built once per front end (Phase 56 rev 58): it records every
//! declaration, each function's outgoing calls and the reverse edges, so a
//! session answers `prepare`, `incoming` and `outgoing` from the cached graph
//! instead of walking the AST again. A call's selected declaration is the same
//! `call_definition` signature help and inlay hints use, so a dynamic
//! interface call, a UFCS rewrite, an overload member and an ordinary
//! function call all name the declaration the checker accepted.

use std::collections::{BTreeMap, HashMap};

use ast::{Block, ClassMember, Expr, ExprKind, Item, MethodDecl, Stmt, StmtKind};
use resolve::DefId;
use span::{SourceId, Span};

use crate::frontend::{Frontend, FrontendData};
use crate::signature::call_definition;
use crate::symbols::SymbolKind;

/// One function or method in the call hierarchy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallHierarchyEntry {
    pub name: String,
    pub kind: SymbolKind,
    pub detail: Option<String>,
    /// The whole declaration.
    pub range: Span,
    /// The declared identifier.
    pub selection: Span,
    /// The definition, encoded for the follow-up requests.
    pub data: String,
}

/// A caller or callee and the call sites in the other function.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallConnection {
    pub entry: CallHierarchyEntry,
    /// The call expressions in the connected function.
    pub call_sites: Vec<Span>,
}

/// A function/method declaration with its body.
struct Function<'a> {
    entry: CallHierarchyEntry,
    body: Option<&'a Block>,
}

impl Function<'_> {
    fn def(&self) -> Option<DefId> {
        self.entry.data.parse::<u32>().ok().map(DefId)
    }
}

/// A call-hierarchy index for one complete front end (Phase 56 rev 58).
///
/// Built once per analysis generation, it owns the entries and the call graph
/// (each function's outgoing calls and the reverse edges), so `prepare`,
/// `incoming` and `outgoing` do not walk the AST again. The answers are the
/// same as the direct `Frontend` queries, which build a temporary index.
#[derive(Clone, Debug, Default)]
pub struct CallHierarchyIndex {
    functions: Vec<IndexedFunction>,
    by_def: HashMap<DefId, Vec<usize>>,
    incoming: HashMap<DefId, Vec<(DefId, Span)>>,
}

#[derive(Clone, Debug)]
struct IndexedFunction {
    entry: CallHierarchyEntry,
    def: DefId,
    calls: Vec<(Span, DefId)>,
}

impl CallHierarchyIndex {
    /// Builds the index from a complete front end. `data` must have its
    /// resolution and checker tables (the front-end stage does).
    pub fn build(data: &FrontendData) -> CallHierarchyIndex {
        let collected = functions(data);
        let mut index = CallHierarchyIndex::default();
        for function in collected {
            let Some(def) = function.def() else {
                continue;
            };
            let mut calls = Vec::new();
            if let Some(body) = function.body {
                collect_calls(body, data, &mut calls);
            }
            calls.sort_by_key(|(span, target)| (span.lo.0, span.hi.0, target.0));
            calls.dedup();
            index
                .by_def
                .entry(def)
                .or_default()
                .push(index.functions.len());
            index.functions.push(IndexedFunction {
                entry: function.entry,
                def,
                calls,
            });
        }
        for function in &index.functions {
            for (span, target) in &function.calls {
                index
                    .incoming
                    .entry(*target)
                    .or_default()
                    .push((function.def, *span));
            }
        }
        for sites in index.incoming.values_mut() {
            sites.sort_by_key(|(caller, span)| (caller.0, span.lo.0, span.hi.0));
            sites.dedup();
        }
        index
    }

    /// The entry whose declared identifier covers `byte`.
    pub fn entry_at(&self, src: SourceId, byte: u32) -> Option<&CallHierarchyEntry> {
        self.functions
            .iter()
            .find(|function| covers(function.entry.selection, src, byte))
            .map(|function| &function.entry)
    }

    /// Every declaration entry for `definition`, in declaration order.
    pub fn entries_for(&self, definition: DefId) -> Vec<CallHierarchyEntry> {
        self.by_def
            .get(&definition)
            .map(|indices| {
                indices
                    .iter()
                    .map(|index| self.functions[*index].entry.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The functions that call the definition named by `key`, with their call
    /// sites. The callers are ordered by definition and each site by source
    /// position, as the direct query does.
    pub fn incoming(&self, key: &str) -> Vec<CallConnection> {
        let Ok(target) = key.parse::<u32>().map(DefId) else {
            return Vec::new();
        };
        let Some(sites) = self.incoming.get(&target) else {
            return Vec::new();
        };
        let mut by_caller: BTreeMap<u32, (CallHierarchyEntry, Vec<Span>)> = BTreeMap::new();
        for (caller, span) in sites {
            let Some(first) = self.by_def.get(caller).and_then(|indices| indices.first()) else {
                continue;
            };
            let entry = &self.functions[*first].entry;
            let slot = by_caller
                .entry(caller.0)
                .or_insert_with(|| (entry.clone(), Vec::new()));
            slot.1.push(*span);
        }
        by_caller
            .into_values()
            .map(|(entry, mut call_sites)| {
                call_sites.sort_by_key(|span| (span.lo.0, span.hi.0));
                call_sites.dedup();
                CallConnection { entry, call_sites }
            })
            .collect()
    }

    /// The functions the definition named by `key` calls, with their call
    /// sites. A callee outside the index (a builtin or a value with no
    /// declaration) is omitted.
    pub fn outgoing(&self, key: &str) -> Vec<CallConnection> {
        let Ok(target) = key.parse::<u32>().map(DefId) else {
            return Vec::new();
        };
        let Some(first) = self.by_def.get(&target).and_then(|indices| indices.first()) else {
            return Vec::new();
        };
        let function = &self.functions[*first];
        let mut by_target: BTreeMap<u32, (CallHierarchyEntry, Vec<Span>)> = BTreeMap::new();
        for (span, callee) in &function.calls {
            let Some(entry_index) = self.by_def.get(callee).and_then(|indices| indices.first())
            else {
                continue;
            };
            let entry = &self.functions[*entry_index].entry;
            let slot = by_target
                .entry(callee.0)
                .or_insert_with(|| (entry.clone(), Vec::new()));
            slot.1.push(*span);
        }
        by_target
            .into_values()
            .map(|(entry, mut call_sites)| {
                call_sites.sort_by_key(|span| (span.lo.0, span.hi.0));
                call_sites.dedup();
                CallConnection { entry, call_sites }
            })
            .collect()
    }
}

impl Frontend {
    /// The call-hierarchy item at `byte`, or an empty list when the position
    /// does not name a function or method. This convenience form builds a
    /// temporary index; a session caches one index per generation and calls
    /// [`Frontend::prepare_call_hierarchy_with`].
    pub fn prepare_call_hierarchy(&self, src: SourceId, byte: u32) -> Vec<CallHierarchyEntry> {
        let Some(data) = self.data.as_ref() else {
            return Vec::new();
        };
        let index = CallHierarchyIndex::build(data);
        self.prepare_call_hierarchy_with(&index, src, byte)
    }

    /// [`Frontend::prepare_call_hierarchy`] over a prebuilt index.
    pub fn prepare_call_hierarchy_with(
        &self,
        index: &CallHierarchyIndex,
        src: SourceId,
        byte: u32,
    ) -> Vec<CallHierarchyEntry> {
        // A declaration's name is authoritative even when `def_at` resolves a
        // synthetic parameter that shares its span (an interface method's
        // `Self`).
        if let Some(entry) = index.entry_at(src, byte) {
            return vec![entry.clone()];
        }
        let Some(definition) = self.def_at(src, byte) else {
            return Vec::new();
        };
        index.entries_for(definition)
    }

    /// The functions that call the definition named by `key`, with their call
    /// sites, sorted by declaration position.
    pub fn incoming_calls(&self, key: &str) -> Vec<CallConnection> {
        let Some(data) = self.data.as_ref() else {
            return Vec::new();
        };
        CallHierarchyIndex::build(data).incoming(key)
    }

    /// The functions the definition named by `key` calls, with their call
    /// sites, sorted by declaration position.
    pub fn outgoing_calls(&self, key: &str) -> Vec<CallConnection> {
        let Some(data) = self.data.as_ref() else {
            return Vec::new();
        };
        CallHierarchyIndex::build(data).outgoing(key)
    }
}

fn entry(
    def: DefId,
    name: String,
    kind: SymbolKind,
    range: Span,
    selection: Span,
) -> CallHierarchyEntry {
    CallHierarchyEntry {
        name,
        kind,
        detail: None,
        range,
        selection,
        data: def.0.to_string(),
    }
}

fn covers(span: Span, src: SourceId, byte: u32) -> bool {
    span.src == src && span.lo.0 <= byte && byte < span.hi.0
}

fn functions(data: &FrontendData) -> Vec<Function<'_>> {
    let mut out = Vec::new();
    for item in &data.flat_ast.items {
        collect_item(item, data, &mut out);
    }
    out
}

fn collect_item<'a>(item: &'a Item, data: &'a FrontendData, out: &mut Vec<Function<'a>>) {
    match item {
        Item::Export(decl) => collect_item(&decl.item, data, out),
        Item::Internal(decl) => collect_item(&decl.item, data, out),
        Item::ItemWhen(decl) => {
            for (_, items, _) in &decl.arms {
                for item in items {
                    collect_item(item, data, out);
                }
            }
            if let Some((items, _)) = &decl.else_items {
                for item in items {
                    collect_item(item, data, out);
                }
            }
        }
        Item::ForType(decl) => {
            for item in &decl.body {
                collect_item(item, data, out);
            }
        }
        Item::Fn(decl) => {
            if let Some(def) = data.resolution.def_of(decl.id) {
                out.push(Function {
                    entry: entry(
                        def,
                        decl.name.to_string(),
                        SymbolKind::Function,
                        decl.span,
                        decl.name_span,
                    ),
                    body: Some(&decl.body),
                });
            }
        }
        Item::Struct(decl) => {
            for method in &decl.methods {
                collect_method(method, data, out);
            }
        }
        Item::Class(decl) => {
            for member in &decl.members {
                if let ClassMember::Method(method) = member {
                    collect_method(method, data, out);
                }
            }
        }
        Item::Interface(decl) => {
            for method in &decl.methods {
                collect_method(method, data, out);
            }
        }
        Item::Extend(decl) => {
            for method in &decl.methods {
                collect_method(method, data, out);
            }
        }
        Item::Implements(decl) => {
            for method in &decl.methods {
                collect_method(method, data, out);
            }
        }
        Item::TypePredicate(_)
        | Item::TypeAlias(_)
        | Item::Distinct(_)
        | Item::Enum(_)
        | Item::Overload(_)
        | Item::Const(_)
        | Item::Global(_)
        | Item::BuildInput(_)
        | Item::BuildGenerator(_)
        | Item::Import(_)
        | Item::CImport(_) => {}
    }
}

fn collect_method<'a>(method: &'a MethodDecl, data: &'a FrontendData, out: &mut Vec<Function<'a>>) {
    let Some(def) = data.resolution.def_of(method.id) else {
        return;
    };
    out.push(Function {
        entry: entry(
            def,
            method.name.to_string(),
            SymbolKind::Method,
            method.span,
            method.name_span,
        ),
        body: method.body.as_ref(),
    });
}

fn collect_calls(body: &Block, data: &FrontendData, out: &mut Vec<(Span, DefId)>) {
    for stmt in &body.stmts {
        collect_stmt(stmt, data, out);
    }
}

fn collect_stmt(stmt: &Stmt, data: &FrontendData, out: &mut Vec<(Span, DefId)>) {
    for expression in statement_expressions(stmt) {
        collect_expr(expression, data, out);
    }
    if let StmtKind::Item(item) = &stmt.kind {
        collect_item_calls(item, data, out);
    }
    for child in ast::visit::walk_stmt(stmt) {
        collect_stmt(child, data, out);
    }
}

fn collect_item_calls(item: &Item, data: &FrontendData, out: &mut Vec<(Span, DefId)>) {
    match item {
        Item::Export(decl) => collect_item_calls(&decl.item, data, out),
        Item::Internal(decl) => collect_item_calls(&decl.item, data, out),
        Item::Fn(decl) => collect_calls(&decl.body, data, out),
        Item::Struct(decl) => {
            for method in &decl.methods {
                if let Some(body) = &method.body {
                    collect_calls(body, data, out);
                }
            }
        }
        Item::Class(decl) => {
            for member in &decl.members {
                if let ClassMember::Method(method) = member {
                    if let Some(body) = &method.body {
                        collect_calls(body, data, out);
                    }
                }
            }
        }
        _ => {}
    }
}

fn collect_expr(expr: &Expr, data: &FrontendData, out: &mut Vec<(Span, DefId)>) {
    if matches!(expr.kind, ExprKind::Call { .. }) {
        if let Some(definition) = call_definition(data, expr) {
            out.push((expr.span, definition));
        }
    }
    // `walk_expr` exposes the operands but not the blocks a closure, a block
    // expression, an `if` arm or a `match` arm contains.
    match &expr.kind {
        ExprKind::Closure { body, .. } => collect_calls(body, data, out),
        ExprKind::Block(block) => collect_calls(block, data, out),
        ExprKind::If { then, els, .. } => {
            collect_calls(then, data, out);
            if let Some(els) = els {
                collect_expr(els, data, out);
            }
        }
        ExprKind::Match { arms, .. } => {
            for arm in arms {
                collect_calls(&arm.body, data, out);
            }
        }
        ExprKind::TryElse { residual, .. } => match residual {
            ast::ElseResidual::Return => {}
            ast::ElseResidual::Fallback(expr) => collect_expr(expr, data, out),
            ast::ElseResidual::Bind { body, .. } => collect_calls(body, data, out),
        },
        _ => {}
    }
    for child in ast::visit::walk_expr(expr) {
        collect_expr(child, data, out);
    }
}

/// The expressions a statement evaluates directly (the same walk the inlay
/// hints use).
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
