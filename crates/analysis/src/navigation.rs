//! Navigation queries beyond the basic definition: implementations, the type
//! hierarchy, selection ranges, document links and the synthetic
//! standard-library document (Phase 56 rev 33).
//!
//! Every answer is a projection of the checked front end: the definition,
//! conformance, inheritance and interface tables, and the AST spans. No second
//! index and no textual search.

use std::path::{Path, PathBuf};

use ast::{Block, ClassMember, Expr, ExprKind, Item, Param, Pat, Stmt, StmtKind, TypeRef};
use resolve::{DefId, DefKind};
use span::{SourceId, Span};
use symbol::sym;

use crate::frontend::{Frontend, FrontendData};
use crate::symbols::SymbolKind;

/// One node of the type hierarchy. `data` is the definition key the client
/// echoes in the follow-up requests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeHierarchyEntry {
    pub definition: DefId,
    pub name: String,
    pub kind: SymbolKind,
    pub detail: Option<String>,
    /// The declaration's whole span.
    pub span: Span,
    /// The declared identifier.
    pub name_span: Span,
    pub data: String,
}

/// Where a document link points.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    File(PathBuf),
    /// A read-only standard-library or generated-source document.
    Virtual(String),
}

/// One link in a source file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentLink {
    pub span: Span,
    pub target: Option<LinkTarget>,
    pub tooltip: Option<String>,
}

impl Frontend {
    /// The readable target of a source in this checked compilation. This is
    /// navigation-only: virtual targets must never be used as edit paths.
    pub fn navigation_source(&self, src: SourceId) -> Option<LinkTarget> {
        let data = self.data.as_ref()?;
        // Parse caches can retain sources that are no longer in the graph.
        // The injected prelude is added after discovery, but is in the AST.
        if !data.reachable_sources.contains(&src)
            && !data
                .flat_ast
                .items
                .iter()
                .any(|item| item.span().src == src)
        {
            return None;
        }
        link_target(
            self.sources.try_file(src)?.name(),
            src,
            self.source_is_read_only(src),
        )
    }

    /// Synthetic and product-provided sources are navigable but never editable,
    /// including products whose backing filename looks like an ordinary file.
    pub fn source_is_read_only(&self, src: SourceId) -> bool {
        let Some(file) = self.sources.try_file(src) else {
            return true;
        };
        if file.name().is_empty()
            || file.name().starts_with('<')
            || Path::new(file.name())
                .components()
                .any(|component| component.as_os_str() == ".tn-generated")
        {
            return true;
        }
        let graph = self
            .data
            .as_ref()
            .and_then(|data| data.module_graph.as_ref())
            .or_else(|| {
                self.actions
                    .as_ref()
                    .and_then(|actions| actions.module_graph.as_ref())
            });
        if let Some(graph) = graph {
            if graph.is_generated_source(src) {
                return true;
            }
            match graph.source_owner(src) {
                Some(resolve::loader::SourceOwner::Product { .. }) => return true,
                Some(resolve::loader::SourceOwner::Package(_)) => return false,
                None => {}
            }
        }
        false
    }

    /// Resolves a virtual URI only within this compilation's readable sources.
    /// The caller must route the URI to its owning project/generation first.
    pub fn navigation_source_id(&self, uri: &str) -> Option<SourceId> {
        self.sources.files().find_map(|file| {
            matches!(self.navigation_source(file.id()), Some(LinkTarget::Virtual(target)) if target == uri)
                .then_some(file.id())
        })
    }

    /// Exact checked text for a read-only virtual document. Generated content
    /// comes from the SourceMap, never from a URI-derived filesystem path.
    pub fn virtual_source(&self, uri: &str) -> Option<String> {
        if let Some(src) = self.navigation_source_id(uri) {
            return Some(self.sources.file(src).text().to_string());
        }
        self.stdlib_source(uri)
    }

    /// Validates a nonempty navigation range against its own source text.
    pub fn navigation_span(&self, span: Span) -> Option<Span> {
        self.navigation_source(span.src)?;
        let text = self.sources.try_file(span.src)?.text();
        (!span.is_empty() && text.get(span.lo.to_usize()..span.hi.to_usize()).is_some())
            .then_some(span)
    }

    /// The declarations that implement `definition`: a type's subtypes or
    /// implementers, or a method's concrete implementations/overrides.
    pub fn implementation_spans(&self, definition: DefId) -> Vec<Span> {
        let Some(data) = self.data.as_ref() else {
            return Vec::new();
        };
        let Some(def) = data.defs.try_get(definition) else {
            return Vec::new();
        };
        let tables = &data.check.tables;
        let mut spans = Vec::new();
        match def.kind {
            DefKind::Interface => {
                for candidate in tables.impls.keys() {
                    if ty::implements_interface(tables, *candidate, definition) {
                        if let Some(candidate) = data.defs.try_get(*candidate) {
                            spans.push(candidate.name_span);
                        }
                    }
                }
                for candidate in tables.interfaces.keys() {
                    if *candidate != definition
                        && ty::interface_closure(tables, *candidate).contains(&definition)
                    {
                        if let Some(candidate) = data.defs.try_get(*candidate) {
                            spans.push(candidate.name_span);
                        }
                    }
                }
            }
            DefKind::Class => {
                for candidate in tables.class_tys.keys() {
                    if *candidate != definition && ty::is_subclass(tables, *candidate, definition) {
                        if let Some(candidate) = data.defs.try_get(*candidate) {
                            spans.push(candidate.name_span);
                        }
                    }
                }
            }
            DefKind::Method => {
                for member in crate::rename::slot_members(data, definition) {
                    if member == definition {
                        continue;
                    }
                    if let Some(member) = data.defs.try_get(member) {
                        spans.push(member.name_span);
                    }
                }
            }
            _ => {}
        }
        spans.sort_by_key(|span| (span.lo.0, span.hi.0));
        spans.dedup();
        spans
    }

    /// The type hierarchy item at `byte`, when the position names (or has the
    /// type of) a nominal type.
    pub fn prepare_type_hierarchy(&self, src: SourceId, byte: u32) -> Option<TypeHierarchyEntry> {
        let data = self.data.as_ref()?;
        let definition = self
            .def_at(src, byte)
            .filter(|definition| is_type(data, *definition))
            .or_else(|| self.type_definition(src, byte))?;
        hierarchy_entry(data, definition)
    }

    /// The direct supertypes of a hierarchy item: a class's base and the
    /// interfaces it names, an interface's super-interfaces, and the
    /// interfaces a struct, enum or distinct type implements.
    pub fn type_hierarchy_supertypes(&self, definition: DefId) -> Vec<TypeHierarchyEntry> {
        let Some(data) = self.data.as_ref() else {
            return Vec::new();
        };
        let tables = &data.check.tables;
        let Some(def) = data.defs.try_get(definition) else {
            return Vec::new();
        };
        let mut supers: Vec<DefId> = Vec::new();
        match def.kind {
            DefKind::Class => {
                if let Some(base) = tables.class_base.get(&definition) {
                    supers.push(*base);
                }
                if let Some(interfaces) = tables.impls.get(&definition) {
                    supers.extend(interfaces.iter().map(|(interface, _)| *interface));
                }
            }
            DefKind::Interface => {
                if let Some(info) = tables.interfaces.get(&definition) {
                    supers.extend(info.supers.iter().copied());
                }
            }
            DefKind::Struct | DefKind::Enum | DefKind::Distinct => {
                if let Some(interfaces) = tables.impls.get(&definition) {
                    supers.extend(interfaces.iter().map(|(interface, _)| *interface));
                }
            }
            _ => {}
        }
        supers.sort_by_key(|definition| definition.0);
        supers.dedup();
        supers
            .into_iter()
            .filter_map(|definition| hierarchy_entry(data, definition))
            .collect()
    }

    /// The direct subtypes of a hierarchy item: a class's immediate subclasses,
    /// an interface's sub-interfaces and the types that name it in an
    /// `implements` clause.
    pub fn type_hierarchy_subtypes(&self, definition: DefId) -> Vec<TypeHierarchyEntry> {
        let Some(data) = self.data.as_ref() else {
            return Vec::new();
        };
        let tables = &data.check.tables;
        let Some(def) = data.defs.try_get(definition) else {
            return Vec::new();
        };
        let mut subtypes: Vec<DefId> = Vec::new();
        match def.kind {
            DefKind::Class => {
                for (candidate, base) in &tables.class_base {
                    if *base == definition {
                        subtypes.push(*candidate);
                    }
                }
            }
            DefKind::Interface => {
                for (candidate, interfaces) in &tables.impls {
                    if interfaces
                        .iter()
                        .any(|(interface, _)| *interface == definition)
                    {
                        subtypes.push(*candidate);
                    }
                }
                for (candidate, info) in &tables.interfaces {
                    if info.supers.contains(&definition) {
                        subtypes.push(*candidate);
                    }
                }
            }
            _ => {}
        }
        subtypes.sort_by_key(|definition| definition.0);
        subtypes.dedup();
        subtypes
            .into_iter()
            .filter_map(|definition| hierarchy_entry(data, definition))
            .collect()
    }

    /// Nested selection ranges at `byte`: the innermost node first, then the
    /// smallest containing node, up to the whole file.
    pub fn selection_ranges(&self, src: SourceId, byte: u32) -> Vec<Span> {
        let Some(file) = self.sources.try_file(src) else {
            return Vec::new();
        };
        let mut spans = Vec::new();
        if let Some(data) = self.data.as_ref() {
            for item in &data.flat_ast.items {
                collect_item(item, byte, &mut spans);
            }
        }
        let text = file.text();
        if let Some(word) = word_span(src, text, byte) {
            spans.push(word);
        }
        spans.push(Span::new(
            src,
            span::BytePos(0),
            span::BytePos(text.len() as u32),
        ));
        spans.retain(|span| {
            !span.is_empty() && span.src == src && span.lo.0 <= byte && byte <= span.hi.0
        });
        spans.sort_by_key(|span| (span.len(), std::cmp::Reverse(span.lo.0)));
        spans.dedup();
        let mut chain: Vec<Span> = Vec::new();
        for span in spans {
            match chain.last() {
                Some(current) if contains(span, *current) && *current != span => chain.push(span),
                Some(_) => {}
                None => chain.push(span),
            }
        }
        chain
    }

    /// Document links in `src`: a C import's header and a module import's
    /// source (a standard-library module is a virtual document).
    pub fn document_links(&self, src: SourceId) -> Vec<DocumentLink> {
        let Some(data) = self.data.as_ref() else {
            return Vec::new();
        };
        let Some(file) = self.sources.try_file(src) else {
            return Vec::new();
        };
        let text = file.text();
        let mut links = Vec::new();
        for item in &data.flat_ast.items {
            // The flat crate also carries the injected prelude extension (and
            // any other module of the compilation); a link belongs to the
            // requested source only.
            if item.span().src != src {
                continue;
            }
            match item.unexport() {
                Item::CImport(decl) => {
                    if let Some((lo, hi)) = quoted_span(text, decl.span) {
                        let target = resolve_header(
                            data,
                            &self.options.c_include_paths,
                            file.name(),
                            &decl.header,
                        );
                        let found = target.is_some();
                        links.push(DocumentLink {
                            span: Span::new(src, span::BytePos(lo), span::BytePos(hi)),
                            target,
                            tooltip: Some(if found {
                                format!("header `{}`", decl.header)
                            } else {
                                format!("header `{}` (not found)", decl.header)
                            }),
                        });
                    }
                }
                Item::Import(decl) => {
                    let path = resolve::modules::ModulePath::new(decl.path.iter().cloned());
                    let target = module_target(self, data, &path);
                    let lo = decl
                        .segment_spans
                        .first()
                        .map(|span| span.lo.0)
                        .unwrap_or(decl.span.lo.0);
                    let hi = decl
                        .segment_spans
                        .last()
                        .map(|span| span.hi.0)
                        .unwrap_or(decl.span.hi.0);
                    links.push(DocumentLink {
                        span: Span::new(src, span::BytePos(lo), span::BytePos(hi)),
                        target,
                        tooltip: Some(format!("module `{path}`")),
                    });
                }
                _ => {}
            }
        }
        links.sort_by_key(|link| (link.span.lo.0, link.span.hi.0));
        links
    }

    /// The text of a synthetic standard-library document URI
    /// (`typednative-stdlib:/core.cmp`). A module the compilation did not load
    /// is read from the embedded standard-library table.
    pub fn stdlib_source(&self, uri: &str) -> Option<String> {
        let path = uri.strip_prefix("typednative-stdlib:/")?;
        let path = path.trim_start_matches('/').trim_end_matches('/');
        if path.is_empty() {
            return None;
        }
        let path = path.replace('/', ".");
        if let Some(file) = self
            .sources
            .files()
            .find(|file| file.name() == format!("<stdlib:{path}>"))
        {
            return Some(file.text().to_string());
        }
        let module =
            resolve::modules::ModulePath::new(path.split('.').map(sym).collect::<Vec<_>>());
        resolve::stdlib::source(&module).map(|source| source.to_string())
    }
}

fn hierarchy_entry(data: &FrontendData, definition: DefId) -> Option<TypeHierarchyEntry> {
    let def = data.defs.try_get(definition)?;
    let kind = match def.kind {
        DefKind::Struct => SymbolKind::Struct,
        DefKind::Class => SymbolKind::Class,
        DefKind::Interface => SymbolKind::Interface,
        DefKind::Enum => SymbolKind::Enum,
        DefKind::Distinct => SymbolKind::Distinct,
        _ => return None,
    };
    Some(TypeHierarchyEntry {
        definition,
        name: def.name.to_string(),
        kind,
        detail: Some(kind_detail(def.kind).to_string()),
        span: def.span,
        name_span: def.name_span,
        data: definition.0.to_string(),
    })
}

fn kind_detail(kind: DefKind) -> &'static str {
    match kind {
        DefKind::Struct => "struct",
        DefKind::Class => "class",
        DefKind::Interface => "interface",
        DefKind::Enum => "enum",
        DefKind::Distinct => "distinct",
        _ => "type",
    }
}

fn is_type(data: &FrontendData, definition: DefId) -> bool {
    data.defs.try_get(definition).is_some_and(|def| {
        matches!(
            def.kind,
            DefKind::Struct
                | DefKind::Class
                | DefKind::Interface
                | DefKind::Enum
                | DefKind::Distinct
        )
    })
}

fn contains(outer: Span, inner: Span) -> bool {
    outer.src == inner.src && outer.lo.0 <= inner.lo.0 && inner.hi.0 <= outer.hi.0
}

fn collect_item(item: &Item, byte: u32, out: &mut Vec<Span>) {
    let span = item.span();
    if !(span.lo.0 <= byte && byte <= span.hi.0) {
        return;
    }
    out.push(span);
    for attribute in item_attributes(item) {
        collect_span(attribute.span, byte, out);
        collect_span(attribute.name_span, byte, out);
    }
    match item {
        Item::Export(decl) => collect_item(&decl.item, byte, out),
        Item::Internal(decl) => collect_item(&decl.item, byte, out),
        Item::BuildGenerator(decl) => {
            for item in &decl.body {
                collect_item(item, byte, out);
            }
        }
        Item::ItemWhen(decl) => {
            for (_, items, _) in &decl.arms {
                for item in items {
                    collect_item(item, byte, out);
                }
            }
            if let Some((items, _)) = &decl.else_items {
                for item in items {
                    collect_item(item, byte, out);
                }
            }
        }
        Item::ForType(decl) => {
            for item in &decl.body {
                collect_item(item, byte, out);
            }
        }
        Item::Fn(decl) => {
            for param in &decl.params {
                collect_param(param, byte, out);
            }
            if let Some(ret) = &decl.ret {
                collect_type(ret, byte, out);
            }
            collect_block(&decl.body, byte, out);
        }
        Item::Struct(decl) => {
            for field in &decl.fields {
                collect_span(field.span, byte, out);
                collect_type(&field.ty, byte, out);
            }
            for method in &decl.methods {
                collect_method(method, byte, out);
            }
        }
        Item::Enum(decl) => {
            for variant in &decl.variants {
                collect_span(variant.span, byte, out);
            }
        }
        Item::Class(decl) => {
            if let Some(base) = &decl.base {
                collect_type(base, byte, out);
            }
            for interface in &decl.interfaces {
                collect_type(interface, byte, out);
            }
            for member in &decl.members {
                match member {
                    ClassMember::Field(field) => {
                        collect_span(field.span, byte, out);
                        collect_type(&field.ty, byte, out);
                    }
                    ClassMember::Method(method) => collect_method(method, byte, out),
                }
            }
        }
        Item::Interface(decl) => {
            for sup in &decl.supers {
                collect_type(sup, byte, out);
            }
            for method in &decl.methods {
                collect_method(method, byte, out);
            }
        }
        Item::Extend(decl) => {
            for method in &decl.methods {
                collect_method(method, byte, out);
            }
        }
        Item::Implements(decl) => {
            for method in &decl.methods {
                collect_method(method, byte, out);
            }
        }
        Item::Const(decl) => {
            if let Some(init) = &decl.init {
                collect_expr(init, byte, out);
            }
        }
        Item::Global(decl) => {
            if let Some(init) = &decl.init {
                collect_expr(init, byte, out);
            }
        }
        Item::TypeAlias(decl) => collect_type(&decl.ty, byte, out),
        _ => {}
    }
}

fn item_attributes(item: &Item) -> &[ast::Attribute] {
    match item {
        Item::Struct(decl) => &decl.attributes,
        Item::Enum(decl) => &decl.attributes,
        Item::Fn(decl) => &decl.attributes,
        Item::Class(decl) => &decl.attributes,
        Item::Const(decl) => &decl.attributes,
        Item::Global(decl) => &decl.attributes,
        Item::Distinct(decl) => &decl.attributes,
        _ => &[],
    }
}

fn collect_method(method: &ast::MethodDecl, byte: u32, out: &mut Vec<Span>) {
    collect_span(method.span, byte, out);
    collect_span(method.name_span, byte, out);
    for attribute in &method.attributes {
        collect_span(attribute.span, byte, out);
    }
    for param in &method.params {
        collect_param(param, byte, out);
    }
    if let Some(ret) = &method.ret {
        collect_type(ret, byte, out);
    }
    if let Some(body) = &method.body {
        collect_block(body, byte, out);
    }
}

fn collect_param(param: &Param, byte: u32, out: &mut Vec<Span>) {
    collect_span(param.span, byte, out);
    collect_type(&param.ty, byte, out);
}

fn collect_block(block: &Block, byte: u32, out: &mut Vec<Span>) {
    collect_span(block.span, byte, out);
    for stmt in &block.stmts {
        collect_stmt(stmt, byte, out);
    }
}

fn collect_stmt(stmt: &Stmt, byte: u32, out: &mut Vec<Span>) {
    collect_span(stmt.span, byte, out);
    match &stmt.kind {
        StmtKind::Let {
            ty,
            init,
            pat,
            attributes,
            ..
        } => {
            for attribute in attributes {
                collect_span(attribute.span, byte, out);
            }
            if let Some(ty) = ty {
                collect_type(ty, byte, out);
            }
            if let Some(pat) = pat {
                collect_pat(pat, byte, out);
            }
            if let Some(init) = init {
                collect_expr(init, byte, out);
            }
        }
        StmtKind::Expr(expression) => collect_expr(expression, byte, out),
        StmtKind::Item(item) => collect_item(item, byte, out),
        StmtKind::If { cond, then, els } => {
            collect_expr(cond, byte, out);
            collect_block(then, byte, out);
            if let Some(els) = els {
                collect_stmt(els, byte, out);
            }
        }
        StmtKind::IfLet {
            pat,
            scrutinee,
            then,
            els,
        } => {
            collect_pat(pat, byte, out);
            collect_expr(scrutinee, byte, out);
            collect_block(then, byte, out);
            if let Some(els) = els {
                collect_stmt(els, byte, out);
            }
        }
        StmtKind::Match { scrutinee, arms } => {
            collect_expr(scrutinee, byte, out);
            for arm in arms {
                collect_pat(&arm.pat, byte, out);
                collect_block(&arm.body, byte, out);
            }
        }
        StmtKind::While { cond, body } => {
            collect_expr(cond, byte, out);
            collect_block(body, byte, out);
        }
        StmtKind::WhileLet {
            pat,
            scrutinee,
            body,
        } => {
            collect_pat(pat, byte, out);
            collect_expr(scrutinee, byte, out);
            collect_block(body, byte, out);
        }
        StmtKind::Region { body }
        | StmtKind::Parallel { body, .. }
        | StmtKind::Concurrent { body }
        | StmtKind::Spawn { body } => collect_block(body, byte, out),
        StmtKind::For {
            iter, body, pat, ..
        } => {
            collect_expr(iter, byte, out);
            if let Some(pat) = pat {
                collect_pat(pat, byte, out);
            }
            collect_block(body, byte, out);
        }
        StmtKind::ForType { types, body, .. } => {
            for ty in types {
                collect_type(ty, byte, out);
            }
            collect_block(body, byte, out);
        }
        StmtKind::ForField { of, body, .. } => {
            collect_type(of, byte, out);
            collect_block(body, byte, out);
        }
        StmtKind::ForItem { of, body, .. } => {
            collect_expr(of, byte, out);
            collect_block(body, byte, out);
        }
        StmtKind::Return(Some(value)) => collect_expr(value, byte, out),
        StmtKind::When { arms, else_block } => {
            for (_, body) in arms {
                collect_block(body, byte, out);
            }
            if let Some(block) = else_block {
                collect_block(block, byte, out);
            }
        }
        _ => {}
    }
}

fn collect_expr(expression: &Expr, byte: u32, out: &mut Vec<Span>) {
    collect_span(expression.span, byte, out);
    match &expression.kind {
        ExprKind::Closure { params, ret, body } => {
            for param in params {
                collect_param(param, byte, out);
            }
            if let Some(ret) = ret {
                collect_type(ret, byte, out);
            }
            collect_block(body, byte, out);
        }
        ExprKind::Block(body) => collect_block(body, byte, out),
        ExprKind::If { then, els, .. } => {
            collect_block(then, byte, out);
            if let Some(els) = els {
                collect_expr(els, byte, out);
            }
        }
        ExprKind::Match { arms, .. } => {
            for arm in arms {
                collect_pat(&arm.pat, byte, out);
                collect_block(&arm.body, byte, out);
            }
        }
        ExprKind::TryElse { residual, .. } => match residual {
            ast::ElseResidual::Return => {}
            ast::ElseResidual::Fallback(expr) => collect_expr(expr, byte, out),
            ast::ElseResidual::Bind {
                body, name_span, ..
            } => {
                collect_span(*name_span, byte, out);
                collect_block(body, byte, out);
            }
        },
        _ => {}
    }
    for child in ast::visit::walk_expr(expression) {
        collect_expr(child, byte, out);
    }
}

fn collect_type(ty: &TypeRef, byte: u32, out: &mut Vec<Span>) {
    collect_span(ty.span, byte, out);
    for child in ast::visit::walk_ty(ty) {
        collect_type(child, byte, out);
    }
}

fn collect_pat(pat: &Pat, byte: u32, out: &mut Vec<Span>) {
    collect_span(pat.span, byte, out);
    for child in ast::visit::walk_pat(pat) {
        collect_pat(child, byte, out);
    }
}

fn collect_span(span: Span, byte: u32, out: &mut Vec<Span>) {
    if !span.is_empty() && span.lo.0 <= byte && byte <= span.hi.0 {
        out.push(span);
    }
}

pub(crate) fn word_span(src: SourceId, text: &str, byte: u32) -> Option<Span> {
    let position = byte as usize;
    let bytes = text.as_bytes();
    if position >= bytes.len() {
        return None;
    }
    let is_word = |byte: u8| byte == b'_' || byte.is_ascii_alphanumeric();
    if !is_word(bytes[position]) {
        return None;
    }
    let mut lo = position;
    while lo > 0 && is_word(bytes[lo - 1]) {
        lo -= 1;
    }
    let mut hi = position + 1;
    while hi < bytes.len() && is_word(bytes[hi]) {
        hi += 1;
    }
    Some(Span::new(
        src,
        span::BytePos(lo as u32),
        span::BytePos(hi as u32),
    ))
}

fn quoted_span(text: &str, span: Span) -> Option<(u32, u32)> {
    let body = text.get(span.lo.0 as usize..span.hi.0 as usize)?;
    let open = body.find('"')?;
    let rest = &body[open + 1..];
    let close = rest.find('"')?;
    Some((
        span.lo.0 + open as u32 + 1,
        span.lo.0 + open as u32 + 1 + close as u32,
    ))
}

fn module_target(
    frontend: &Frontend,
    data: &FrontendData,
    path: &resolve::modules::ModulePath,
) -> Option<LinkTarget> {
    if let Some(graph) = &data.module_graph {
        if let Some(module) = graph.module_for(path) {
            let source = graph.get(module).source;
            return frontend.navigation_source(source);
        }
    }
    let name = path
        .segments()
        .iter()
        .map(|segment| segment.as_ref())
        .collect::<Vec<_>>()
        .join(".");
    if crate::members::STDLIB_MODULES.contains(&name.as_str()) {
        return Some(LinkTarget::Virtual(format!("typednative-stdlib:/{name}")));
    }
    for package in data.package_graph.iter() {
        for root in [package.root.join("src"), package.root.clone()] {
            let candidate = root.join(format!("{}.tn", name.replace('.', "/")));
            if candidate.is_file() {
                return Some(LinkTarget::File(candidate));
            }
        }
    }
    None
}

fn link_target(name: &str, src: SourceId, read_only: bool) -> Option<LinkTarget> {
    if let Some(path) = name.strip_prefix("<stdlib:") {
        let path = path.strip_suffix('>')?;
        return Some(LinkTarget::Virtual(format!("typednative-stdlib:/{path}")));
    }
    let path = Path::new(name);
    if read_only && !name.is_empty() {
        // Provider-owned sources can share a filename. The SourceId is local
        // to the compilation; the LSP adds its origin/generation scope.
        // Hex keeps the source name unambiguous without URI path escaping.
        use std::fmt::Write;
        let mut uri = format!("typednative-generated:/{}/", src.0);
        for byte in name.as_bytes() {
            write!(&mut uri, "{byte:02x}").expect("writing to a String");
        }
        return Some(LinkTarget::Virtual(uri));
    }
    path.is_absolute()
        .then(|| LinkTarget::File(path.to_path_buf()))
}

fn resolve_header(
    data: &FrontendData,
    include_paths: &[String],
    file: &str,
    header: &str,
) -> Option<LinkTarget> {
    let header = Path::new(header);
    if header.is_absolute() {
        return header
            .is_file()
            .then(|| LinkTarget::File(header.to_path_buf()));
    }
    let mut roots = Vec::new();
    if let Some(parent) = Path::new(file).parent() {
        roots.push(parent.to_path_buf());
    }
    roots.extend(include_paths.iter().map(PathBuf::from));
    if let Some(id) = data.package_graph.package_for_path(Path::new(file)) {
        let package = data.package_graph.get(id);
        roots.push(package.root.join("src"));
        roots.push(package.root.clone());
    }
    for package in data.package_graph.iter() {
        roots.push(package.root.clone());
    }
    for root in roots {
        let candidate = root.join(header);
        if candidate.is_file() {
            return Some(LinkTarget::File(candidate));
        }
    }
    None
}
