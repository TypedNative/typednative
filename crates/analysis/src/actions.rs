//! Quick-fix planning for the editor (LSP F3, Phase 56 Section 5.15).
//!
//! Every action is derived from the compiler's own diagnostic and the checked
//! AST; there is no textual search. Most fixes edit the diagnostic's file; the
//! E4305 visibility fix edits the private declaration in its own file (Phase 56
//! rev 47). The fixes are the import/qualify pair for E0201, the `write` mark
//! (W1101), the leading-dot removal (E4614), the explicit `Result` discard
//! (W0302), the attribute replacement (W3201) and the `internal`/`export`
//! insertion for a private declaration, or a direct defining-module import (E4305).

use ast::{ExprKind, Item, PatKind, StmtKind};
use diag::Diagnostic;
use resolve::modules::ModulePath;
use span::{BytePos, SourceId, Span};
use std::collections::HashSet;
use std::path::Path;

use crate::frontend::Frontend;

/// One replacement, possibly in a file other than the diagnostic's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeActionEdit {
    pub span: Span,
    pub new_text: String,
}

/// One quick fix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeActionCandidate {
    pub title: String,
    pub edits: Vec<CodeActionEdit>,
    pub preferred: bool,
}

/// The fields the quick fixes read, from a coherent front end or from the
/// action-only context kept after a resolve error.
struct ActionData<'a> {
    module_graph: Option<&'a resolve::modules::ModuleGraph>,
    flat_ast: &'a ast::Crate,
    resolution: &'a resolve::Resolution,
    package_graph: &'a pkg::graph::PackageGraph,
}

impl Frontend {
    fn action_data(&self) -> Option<ActionData<'_>> {
        if let Some(data) = &self.data {
            return Some(ActionData {
                module_graph: data.module_graph.as_ref(),
                flat_ast: &data.flat_ast,
                resolution: &data.resolution,
                package_graph: &data.package_graph,
            });
        }
        let context = self.actions.as_ref()?;
        Some(ActionData {
            module_graph: context.module_graph.as_ref(),
            flat_ast: &context.flat_ast,
            resolution: &context.resolution,
            package_graph: &context.package_graph,
        })
    }

    /// The quick fixes for a diagnostic (Phase 56 Section 5.15). `byte` is the
    /// cursor fallback when the caller has no primary span; the diagnostic's
    /// own spans are authoritative.
    pub fn code_actions(
        &self,
        src: SourceId,
        byte: u32,
        diagnostic: &Diagnostic,
        primary_span: Span,
    ) -> Vec<CodeActionCandidate> {
        let Some(data) = self.action_data() else {
            return Vec::new();
        };
        if self.sources.try_file(src).is_none() || self.source_is_read_only(src) {
            return Vec::new();
        }
        let span = if primary_span.src == src && !primary_span.is_empty() {
            primary_span
        } else {
            Span {
                src,
                lo: BytePos(byte),
                hi: BytePos(byte),
            }
        };
        let facts = FileFacts::collect(&data, src);
        let mut candidates = match diagnostic.code.as_str() {
            "E0201" => self.import_or_qualify(&data, &facts, src, span),
            "W1101" => self.write_mark(&facts, span),
            "E4614" => remove_leading_dot(&facts, span),
            "W0302" => discard_result(&facts, span),
            "W3201" => replace_unknown_attribute(&facts, span),
            "E4305" => {
                let mut fixes = self.private_declaration_visibility(&data, diagnostic, src);
                fixes.extend(self.extension_module_import(&data, diagnostic, src));
                fixes
            }
            _ => Vec::new(),
        };
        candidates.retain(|candidate| {
            !candidate.edits.is_empty()
                && candidate
                    .edits
                    .iter()
                    .all(|edit| source_path(self, edit.span.src).is_some())
                && candidate
                    .edits
                    .iter()
                    .any(|edit| text_at(self, edit.span) != edit.new_text)
        });
        let mut seen = HashSet::new();
        candidates.retain(|candidate| {
            let key = candidate_key(candidate);
            seen.insert(key)
        });
        let preferred = candidates.len() == 1;
        for candidate in &mut candidates {
            candidate.preferred = preferred;
        }
        candidates
    }

    /// E0201: import an exported name, or qualify it through an imported module
    /// (Section 5.15.2/5.15.3).
    fn import_or_qualify(
        &self,
        data: &ActionData<'_>,
        facts: &FileFacts<'_>,
        src: SourceId,
        span: Span,
    ) -> Vec<CodeActionCandidate> {
        let Some(graph) = data.module_graph.as_ref() else {
            return Vec::new();
        };
        let Some(name) = bare_path_name(self, facts, span) else {
            return Vec::new();
        };
        let Some(own_module) = module_of_source(graph, src) else {
            return Vec::new();
        };
        let Some(own_package) = package_of_source(self, data, src) else {
            return Vec::new();
        };
        let allowed = allowed_packages(data, own_package);
        let name_text = name.to_string();

        let mut candidates = Vec::new();
        // A binding with this local name already exists in the file.
        let bound = data
            .resolution
            .imports
            .iter()
            .any(|binding| binding.span.src == src && binding.local_name.as_ref() == name_text);
        if !bound {
            for module in &graph.modules {
                if module.source == src
                    || !module
                        .exports
                        .iter()
                        .any(|(symbol, _)| symbol.as_ref() == name_text)
                {
                    continue;
                }
                let Some(package) = package_of_source(self, data, module.source) else {
                    continue;
                };
                if !allowed.contains(&package) {
                    continue;
                }
                let Some((insertion, text)) = import_insertion(
                    self,
                    &data.flat_ast.items,
                    src,
                    &format!("import {}.{name_text};", module.path),
                ) else {
                    continue;
                };
                candidates.push(CodeActionCandidate {
                    title: format!("Import {}.{name_text}", module.path),
                    edits: vec![CodeActionEdit {
                        span: insertion,
                        new_text: text,
                    }],
                    preferred: false,
                });
            }
        }

        for binding in &data.resolution.imports {
            if binding.span.src != src {
                continue;
            }
            let full = ModulePath::new(binding.path.iter().cloned());
            let Some(module) = graph.module_for(&full) else {
                continue;
            };
            let module = graph.get(module);
            if module.id == own_module || module.source == src {
                continue;
            }
            if data
                .resolution
                .import_targets
                .contains_key(&(src, binding.local_name.clone()))
            {
                // A named declaration import, not a module binding.
                continue;
            }
            if !module
                .exports
                .iter()
                .any(|(symbol, _)| symbol.as_ref() == name_text)
            {
                continue;
            }
            candidates.push(CodeActionCandidate {
                title: format!("Qualify as {}.{name_text}", binding.local_name),
                edits: vec![CodeActionEdit {
                    span,
                    new_text: format!("{}.{name_text}", binding.local_name),
                }],
                preferred: false,
            });
        }
        candidates
    }

    /// The compiler's definition span identifies the module; diagnostic wording
    /// and the method's spelling are not used to guess an import path.
    fn extension_module_import(
        &self,
        data: &ActionData<'_>,
        diagnostic: &Diagnostic,
        src: SourceId,
    ) -> Vec<CodeActionCandidate> {
        let Some(graph) = data.module_graph else {
            return Vec::new();
        };
        let Some(own) = package_of_source(self, data, src) else {
            return Vec::new();
        };
        if own != data.package_graph.root() && !self.options.rename_outside_root_package {
            return Vec::new();
        }
        let Some(declaration) = diagnostic
            .children
            .iter()
            .flat_map(|note| &note.labels)
            .find(|label| {
                label.primary
                    && label.text.as_deref() == Some("add a direct `import` of this module")
            })
        else {
            return Vec::new();
        };
        let Some(target) = graph
            .modules
            .iter()
            .find(|module| module.source == declaration.span.src)
        else {
            return Vec::new();
        };
        let Some(caller) = graph.modules.iter().find(|module| module.source == src) else {
            return Vec::new();
        };
        let Some(package) = package_of_source(self, data, target.source) else {
            return Vec::new();
        };
        let Some(local_name) = target.path.last() else {
            return Vec::new();
        };
        // A direct import creates a local binding even when only its methods are used.
        fn declaration_name(item: &Item) -> Option<&str> {
            match item {
                Item::Export(decl) => declaration_name(&decl.item),
                Item::Internal(decl) => declaration_name(&decl.item),
                Item::Overload(decl) => Some(decl.name.as_ref()),
                Item::TypePredicate(decl) => Some(decl.name.as_ref()),
                Item::BuildInput(decl) => Some(decl.name.as_ref()),
                Item::Extend(decl) => decl.name.as_ref().map(|name| name.as_ref()),
                Item::CImport(decl) => Some(decl.alias.as_ref()),
                _ => item_name(item),
            }
        }
        if caller
            .imports
            .iter()
            .any(|binding| binding.local_name == *local_name)
            || data.flat_ast.items.iter().any(|item| {
                item.span().src == src && declaration_name(item) == Some(local_name.as_ref())
            })
        {
            return Vec::new();
        }
        if target.id == caller.id
            || !allowed_packages(data, own).contains(&package)
            || caller
                .imports
                .iter()
                .any(|binding| ModulePath::new(binding.path.iter().cloned()) == target.path)
        {
            return Vec::new();
        }
        let Some((span, new_text)) = import_insertion(
            self,
            &data.flat_ast.items,
            src,
            &format!("import {};", target.path),
        ) else {
            return Vec::new();
        };
        vec![CodeActionCandidate {
            title: format!("Import {}", target.path),
            edits: vec![CodeActionEdit { span, new_text }],
            preferred: true,
        }]
    }

    /// E4305: make a private declaration visible from its own file
    /// (Section 5.15.9, Phase 56 rev 47).
    ///
    /// The trigger is the compiler's "not exported" note, whose primary span is
    /// the declaration: the action inserts `internal ` when the requesting file
    /// and the declaration belong to the same package, and `export ` otherwise.
    /// The edit is in the declaring file, never the diagnostic's file. An
    /// extension-method E4305 carries a different note and is handled by
    /// `extension_module_import`.
    fn private_declaration_visibility(
        &self,
        data: &ActionData<'_>,
        diagnostic: &Diagnostic,
        src: SourceId,
    ) -> Vec<CodeActionCandidate> {
        let declaration_span = diagnostic
            .children
            .iter()
            .flat_map(|child| child.labels.iter())
            .find(|label| label.primary && label.text.as_deref() == Some("not exported"))
            .map(|label| label.span);
        let Some(declaration_span) = declaration_span else {
            return Vec::new();
        };
        let Some(item) = data.flat_ast.items.iter().find(|item| {
            let span = item.span();
            span.src == declaration_span.src && span.lo == declaration_span.lo
        }) else {
            return Vec::new();
        };
        let Some(name) = item_name(item) else {
            return Vec::new();
        };
        let Some(file) = self.sources.try_file(declaration_span.src) else {
            return Vec::new();
        };
        let text = file.text();
        let keyword = declaration_span.lo.0 as usize;
        if keyword > text.len() || !text.is_char_boundary(keyword) {
            return Vec::new();
        }
        let insertion = visibility_insertion(text, keyword);
        let same_package = self.same_package(data, src, declaration_span.src);
        let (keyword, title) = if same_package {
            ("internal ", format!("Make `{name}` `internal`"))
        } else {
            ("export ", format!("Export `{name}`"))
        };
        vec![CodeActionCandidate {
            title,
            edits: vec![CodeActionEdit {
                span: Span {
                    src: declaration_span.src,
                    lo: BytePos(insertion as u32),
                    hi: BytePos(insertion as u32),
                },
                new_text: keyword.to_string(),
            }],
            preferred: true,
        }]
    }

    /// Whether two sources belong to the same package of the package graph.
    fn same_package(&self, data: &ActionData<'_>, left: SourceId, right: SourceId) -> bool {
        let package = |src: SourceId| {
            let file = self.sources.try_file(src)?;
            let path = crate::overlay::normalize(Path::new(file.name()));
            data.package_graph.package_for_path(&path)
        };
        matches!(
            (package(left), package(right)),
            (Some(left), Some(right)) if left == right
        )
    }

    /// W1101: insert the `write` mark at the argument's start (Section 5.15.4).
    fn write_mark(&self, facts: &FileFacts<'_>, span: Span) -> Vec<CodeActionCandidate> {
        let Some(expr) = facts.smallest_expression(span) else {
            return Vec::new();
        };
        if matches!(expr.kind, ExprKind::Move(_)) {
            return Vec::new();
        }
        if text_at(self, span).starts_with("write ") {
            return Vec::new();
        }
        vec![CodeActionCandidate {
            title: "Add the `write` mark".to_string(),
            edits: vec![CodeActionEdit {
                span: Span {
                    src: span.src,
                    lo: expr.span.lo,
                    hi: expr.span.lo,
                },
                new_text: "write ".to_string(),
            }],
            preferred: true,
        }]
    }
}

/// The identifier a top-level declaration publishes, for an item that can
/// carry `export`/`internal`. An extension, an overload group and a module-local
/// `type` alias are not edited by the visibility fix.
fn item_name(item: &Item) -> Option<&str> {
    match item {
        Item::Struct(decl) => Some(decl.name.as_ref()),
        Item::Enum(decl) => Some(decl.name.as_ref()),
        Item::Fn(decl) => Some(decl.name.as_ref()),
        Item::Class(decl) => Some(decl.name.as_ref()),
        Item::Interface(decl) => Some(decl.name.as_ref()),
        Item::Distinct(decl) => Some(decl.name.as_ref()),
        Item::Const(decl) => Some(decl.name.as_ref()),
        Item::Global(decl) => Some(decl.name.as_ref()),
        _ => None,
    }
}

/// Where a visibility keyword belongs: before the declaration keyword, keeping
/// attributes where they are, or before an `extern(ABI)` modifier because the
/// parser accepts `export extern(C) function` but not `extern(C) export
/// function` (Section 5.15.9).
fn visibility_insertion(text: &str, keyword: usize) -> usize {
    let bytes = text.as_bytes();
    let mut cursor = keyword;
    while cursor > 0 && bytes[cursor - 1].is_ascii_whitespace() {
        cursor -= 1;
    }
    if cursor == 0 || bytes[cursor - 1] != b')' {
        return keyword;
    }
    let mut depth = 0usize;
    let mut index = cursor - 1;
    loop {
        match bytes[index] {
            b')' => depth += 1,
            b'(' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            _ => {}
        }
        if index == 0 {
            return keyword;
        }
        index -= 1;
    }
    let open = index;
    let mut start = open;
    while start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_') {
        start -= 1;
    }
    if &text[start..open] == "extern" {
        start
    } else {
        keyword
    }
}

/// The file's own AST facts the quick fixes need.
#[derive(Default)]
struct FileFacts<'a> {
    attributes: Vec<&'a ast::Attribute>,
    patterns: Vec<&'a ast::Pat>,
    expressions: Vec<&'a ast::Expr>,
    field_name_spans: Vec<Span>,
    trailing_expressions: HashSet<ast::NodeId>,
}

impl<'a> FileFacts<'a> {
    fn collect(data: &'a ActionData<'a>, src: SourceId) -> FileFacts<'a> {
        let mut facts = FileFacts::default();
        for item in &data.flat_ast.items {
            if item.span().src == src {
                facts.item(item);
            }
        }
        facts
    }

    fn item(&mut self, item: &'a Item) {
        match item {
            Item::Struct(decl) => {
                self.attributes.extend(&decl.attributes);
                for field in &decl.fields {
                    self.attributes.extend(&field.attributes);
                }
                for method in &decl.methods {
                    self.method(method);
                }
            }
            Item::Enum(decl) => {
                self.attributes.extend(&decl.attributes);
                for variant in &decl.variants {
                    self.attributes.extend(&variant.attributes);
                }
            }
            Item::Fn(decl) => {
                self.attributes.extend(&decl.attributes);
                self.block(&decl.body);
            }
            Item::Class(decl) => {
                self.attributes.extend(&decl.attributes);
                for member in &decl.members {
                    match member {
                        ast::ClassMember::Field(field) => {
                            self.attributes.extend(&field.attributes);
                        }
                        ast::ClassMember::Method(method) => self.method(method),
                    }
                }
            }
            Item::Interface(decl) => {
                for method in &decl.methods {
                    self.method(method);
                }
            }
            Item::Distinct(decl) => self.attributes.extend(&decl.attributes),
            Item::Extend(decl) => {
                for method in &decl.methods {
                    self.method(method);
                }
            }
            Item::Implements(decl) => {
                for method in &decl.methods {
                    self.method(method);
                }
            }
            Item::Overload(_) | Item::TypePredicate(_) | Item::TypeAlias(_) => {}
            Item::Const(decl) => {
                self.attributes.extend(&decl.attributes);
                if let Some(init) = &decl.init {
                    self.expression(init);
                }
            }
            Item::Global(decl) => {
                self.attributes.extend(&decl.attributes);
                if let Some(init) = &decl.init {
                    self.expression(init);
                }
            }
            Item::BuildInput(_) => {}
            Item::BuildGenerator(decl) => {
                for item in &decl.body {
                    self.item(item);
                }
            }
            Item::Import(_) | Item::CImport(_) => {}
            Item::Export(decl) => self.item(&decl.item),
            Item::Internal(decl) => self.item(&decl.item),
            Item::ItemWhen(decl) => {
                self.attributes.extend(&decl.attrs);
                for (_, items, _) in &decl.arms {
                    for item in items {
                        self.item(item);
                    }
                }
                if let Some((items, _)) = &decl.else_items {
                    for item in items {
                        self.item(item);
                    }
                }
            }
            Item::ForType(decl) => {
                self.attributes.extend(&decl.attrs);
                for item in &decl.body {
                    self.item(item);
                }
            }
        }
    }

    fn method(&mut self, method: &'a ast::MethodDecl) {
        self.attributes.extend(&method.attributes);
        if let Some(body) = &method.body {
            self.block(body);
        }
    }

    fn block(&mut self, block: &'a ast::Block) {
        for statement in &block.stmts {
            self.statement(statement);
        }
        if let Some(last) = block.stmts.last() {
            if let StmtKind::Expr(expression) = &last.kind {
                self.trailing_expressions.insert(expression.id);
            }
        }
    }

    fn statement(&mut self, statement: &'a ast::Stmt) {
        match &statement.kind {
            StmtKind::Let {
                attributes,
                init,
                pat,
                ..
            } => {
                self.attributes.extend(attributes);
                if let Some(pat) = pat {
                    self.pattern(pat);
                }
                if let Some(init) = init {
                    self.expression(init);
                }
            }
            StmtKind::Expr(expression) => self.expression(expression),
            StmtKind::Item(item) => self.item(item),
            StmtKind::If { cond, then, els } => {
                self.expression(cond);
                self.block(then);
                if let Some(els) = els {
                    self.statement(els);
                }
            }
            StmtKind::IfLet {
                pat,
                scrutinee,
                then,
                els,
            } => {
                self.pattern(pat);
                self.expression(scrutinee);
                self.block(then);
                if let Some(els) = els {
                    self.statement(els);
                }
            }
            StmtKind::Match { scrutinee, arms } => {
                self.expression(scrutinee);
                for arm in arms {
                    self.pattern(&arm.pat);
                    if let Some(guard) = &arm.guard {
                        self.expression(guard);
                    }
                    self.block(&arm.body);
                }
            }
            StmtKind::While { cond, body } => {
                self.expression(cond);
                self.block(body);
            }
            StmtKind::WhileLet {
                pat,
                scrutinee,
                body,
            } => {
                self.pattern(pat);
                self.expression(scrutinee);
                self.block(body);
            }
            StmtKind::Region { body }
            | StmtKind::Parallel { body, .. }
            | StmtKind::Concurrent { body }
            | StmtKind::Spawn { body }
            | StmtKind::For { body, .. }
            | StmtKind::ForType { body, .. }
            | StmtKind::ForField { body, .. }
            | StmtKind::ForItem { body, .. } => self.block(body),
            StmtKind::When { arms, else_block } => {
                for (_, body) in arms {
                    self.block(body);
                }
                if let Some(block) = else_block {
                    self.block(block);
                }
            }
            StmtKind::Join | StmtKind::Break | StmtKind::Continue => {}
            StmtKind::Return(expression) => {
                if let Some(expression) = expression {
                    self.expression(expression);
                }
            }
        }
        // A `for`/`if let` pattern is visited above; a plain `for` with a
        // destructuring pattern is not: cover the remaining pattern carriers.
        if let StmtKind::For { pat, iter, .. } = &statement.kind {
            if let Some(pat) = pat {
                self.pattern(pat);
            }
            self.expression(iter);
        }
    }

    fn expression(&mut self, expression: &'a ast::Expr) {
        self.expressions.push(expression);
        if let ExprKind::Field { name_span, .. } = &expression.kind {
            self.field_name_spans.push(*name_span);
        }
        // Block bodies and match arms are not part of `walk_expr`.
        match &expression.kind {
            ExprKind::Closure { body, .. } | ExprKind::Block(body) => self.block(body),
            ExprKind::If { then, .. } => self.block(then),
            ExprKind::Match { arms, .. } => {
                for arm in arms {
                    self.pattern(&arm.pat);
                    self.block(&arm.body);
                }
            }
            ExprKind::TryElse { residual, .. } => match residual {
                ast::ElseResidual::Return => {}
                ast::ElseResidual::Bind { body, .. } => self.block(body),
                ast::ElseResidual::Fallback(expression) => self.expression(expression),
            },
            _ => {}
        }
        for child in ast::visit::walk_expr(expression) {
            self.expression(child);
        }
    }

    fn pattern(&mut self, pattern: &'a ast::Pat) {
        self.patterns.push(pattern);
        for child in ast::visit::walk_pat(pattern) {
            self.pattern(child);
        }
    }

    /// The smallest expression whose span equals `span`, if any.
    fn smallest_expression(&self, span: Span) -> Option<&'a ast::Expr> {
        self.expressions
            .iter()
            .filter(|expression| expression.span == span)
            .min_by_key(|expression| expression.span.hi.0 - expression.span.lo.0)
            .copied()
    }

    fn has_field_name(&self, span: Span) -> bool {
        self.field_name_spans.contains(&span)
    }
}

/// The name of a bare path expression at `span` (E0201), or `None` when the
/// position is a member segment of a qualified access.
fn bare_path_name<'f>(
    frontend: &'f Frontend,
    facts: &FileFacts<'_>,
    span: Span,
) -> Option<&'f str> {
    if facts.has_field_name(span) {
        return None;
    }
    let text = text_at(frontend, span);
    let mut chars = text.chars();
    let first = chars.next()?;
    if !(first == '_' || first.is_ascii_alphabetic()) {
        return None;
    }
    if !chars.all(|ch| ch == '_' || ch.is_ascii_alphanumeric()) {
        return None;
    }
    // The span must cover a parsed path; a recovered expression is not a
    // renameable/importable name.
    if !facts
        .expressions
        .iter()
        .any(|expression| expression.span == span && matches!(expression.kind, ExprKind::Path(_)))
    {
        return None;
    }
    Some(text)
}

fn text_at(frontend: &Frontend, span: Span) -> &str {
    let Some(file) = frontend.sources.try_file(span.src) else {
        return "";
    };
    let text = file.text();
    let lo = span.lo.to_usize().min(text.len());
    let hi = span.hi.to_usize().min(text.len());
    if lo > hi {
        return "";
    }
    &text[lo..hi]
}

fn source_path(frontend: &Frontend, src: SourceId) -> Option<std::path::PathBuf> {
    if frontend.source_is_read_only(src) {
        return None;
    }
    Some(std::path::PathBuf::from(
        frontend.sources.try_file(src)?.name(),
    ))
}

fn package_of_source(
    frontend: &Frontend,
    data: &ActionData<'_>,
    src: SourceId,
) -> Option<pkg::graph::PackageId> {
    let path = source_path(frontend, src)?;
    data.package_graph.package_for_path(&path)
}

fn allowed_packages(
    data: &ActionData<'_>,
    own: pkg::graph::PackageId,
) -> HashSet<pkg::graph::PackageId> {
    let mut allowed = HashSet::new();
    allowed.insert(own);
    for dependency in &data.package_graph.get(own).dependencies {
        if let Some(id) = dependency.resolved {
            allowed.insert(id);
        }
    }
    allowed
}

/// The insertion point and text for a new `import` item: after the last
/// top-level `import`/`import c`, else before the first item, else at the end.
pub(crate) fn import_insertion(
    frontend: &Frontend,
    items: &[Item],
    src: SourceId,
    import: &str,
) -> Option<(Span, String)> {
    let items: Vec<&Item> = items.iter().filter(|item| item.span().src == src).collect();
    let empty_at = |byte: u32| Span {
        src,
        lo: BytePos(byte),
        hi: BytePos(byte),
    };
    let last_import = items
        .iter()
        .filter(|item| matches!(item, Item::Import(_) | Item::CImport(_)))
        .max_by_key(|item| item.span().hi.0);
    if let Some(item) = last_import {
        return Some((empty_at(item.span().hi.0), format!("\n{import}")));
    }
    if let Some(first) = items.first() {
        return Some((empty_at(first.span().lo.0), format!("{import}\n")));
    }
    let text = frontend.sources.try_file(src)?.text();
    let end = text.len() as u32;
    let prefix = if text.is_empty() || text.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    Some((empty_at(end), format!("{prefix}{import}\n")))
}

fn remove_leading_dot(facts: &FileFacts<'_>, span: Span) -> Vec<CodeActionCandidate> {
    let pattern = facts
        .patterns
        .iter()
        .filter(|pattern| pattern.span.lo.0 <= span.lo.0 && span.hi.0 <= pattern.span.hi.0)
        .min_by_key(|pattern| pattern.span.hi.0 - pattern.span.lo.0);
    let Some(pattern) = pattern else {
        return Vec::new();
    };
    let PatKind::Enum {
        dotted: true,
        dot_span: Some(dot),
        ..
    } = &pattern.kind
    else {
        return Vec::new();
    };
    vec![CodeActionCandidate {
        title: "Remove the leading dot".to_string(),
        edits: vec![CodeActionEdit {
            span: *dot,
            new_text: String::new(),
        }],
        preferred: true,
    }]
}

fn discard_result(facts: &FileFacts<'_>, span: Span) -> Vec<CodeActionCandidate> {
    let Some(expression) = facts.smallest_expression(span) else {
        return Vec::new();
    };
    if facts.trailing_expressions.contains(&expression.id) {
        return Vec::new();
    }
    vec![CodeActionCandidate {
        title: "Discard the Result explicitly".to_string(),
        edits: vec![CodeActionEdit {
            span: Span {
                src: expression.span.src,
                lo: expression.span.lo,
                hi: expression.span.lo,
            },
            new_text: "let _ = ".to_string(),
        }],
        preferred: true,
    }]
}

fn replace_unknown_attribute(facts: &FileFacts<'_>, span: Span) -> Vec<CodeActionCandidate> {
    let attribute = facts
        .attributes
        .iter()
        .filter(|attribute| attribute.span.lo.0 <= span.lo.0 && span.hi.0 <= attribute.span.hi.0)
        .min_by_key(|attribute| attribute.span.hi.0 - attribute.span.lo.0);
    let Some(attribute) = attribute else {
        return Vec::new();
    };
    let Some(candidate) = ty::check::attribute_near_miss(attribute.path.as_ref()) else {
        return Vec::new();
    };
    if candidate == attribute.path.as_ref() {
        return Vec::new();
    }
    vec![CodeActionCandidate {
        title: format!("Replace with @{candidate}"),
        edits: vec![CodeActionEdit {
            span: attribute.name_span,
            new_text: candidate.to_string(),
        }],
        preferred: true,
    }]
}

fn candidate_key(candidate: &CodeActionCandidate) -> String {
    let mut key = candidate.title.clone();
    for edit in &candidate.edits {
        key.push('\u{0}');
        key.push_str(&format!(
            "{}:{}:{}:{}",
            edit.span.lo.0, edit.span.hi.0, edit.span.src.0, edit.new_text
        ));
    }
    key
}

fn module_of_source(
    graph: &resolve::modules::ModuleGraph,
    src: SourceId,
) -> Option<resolve::modules::ModuleId> {
    graph
        .modules
        .iter()
        .find(|module| module.source == src)
        .map(|module| module.id)
}
