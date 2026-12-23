//! Editor queries over a checked front end (LSP F0b).
//!
//! All queries are derived from the front-end data: `Resolution::uses`,
//! `CheckResult::field_accesses`, `Def::name_span`, the type map and the use
//! index. No query edits or searches source text.

use std::path::Path;

use resolve::{DefId, DefKind, UseSite};
use span::{SourceId, Span};
use ty::TyId;

use crate::frontend::{Frontend, FrontendData};

/// The declaration a position names and the declaration's source line.
#[derive(Clone, Debug)]
pub struct Hover {
    pub def: Option<DefId>,
    pub declaration_span: Option<Span>,
    pub type_name: Option<String>,
    pub declaration: Option<String>,
    /// The documentation block immediately above the declaration, when the
    /// source has one. A `//` run and a `/* ... */` block are both accepted; a
    /// blank line, a `//@`/`//~` directive or a code line ends the block.
    pub documentation: Option<String>,
}

impl Frontend {
    /// The registered source for `path`, using the same normalization the
    /// overlay uses. A client path, a relative path and a compiler path name
    /// the same source; `None` when the compilation did not read the file.
    pub fn source_id(&self, path: &Path) -> Option<SourceId> {
        let normalized = crate::overlay::normalize(path);
        self.sources
            .files()
            .filter(|file| {
                self.data
                    .as_ref()
                    .is_none_or(|data| data.reachable_sources.contains(&file.id()))
            })
            .filter(|file| {
                let name = Path::new(file.name());
                name == normalized
                    || crate::overlay::normalize(name) == normalized
                    || std::fs::canonicalize(name)
                        .ok()
                        .is_some_and(|canonical| canonical == normalized)
            })
            .min_by_key(|file| self.source_is_read_only(file.id()))
            .map(|file| file.id())
    }

    /// The declaration named at `byte` in `src`, choosing the innermost span.
    pub fn def_at(&self, src: SourceId, byte: u32) -> Option<DefId> {
        let data = self.data.as_ref()?;
        let mut best: Option<(u32, u32, DefId)> = None;
        let mut consider = |span: Span, definition: DefId| {
            if span.src != src || span.lo.0 > byte || byte >= span.hi.0 || span.is_empty() {
                return;
            }
            let length = span.hi.0 - span.lo.0;
            if best.is_none_or(|(previous, previous_lo, _)| {
                length < previous || (length == previous && span.lo.0 > previous_lo)
            }) {
                best = Some((length, span.lo.0, definition));
            }
        };
        for site in &data.resolution.uses {
            consider(site.span, site.def);
        }
        for site in &data.check.field_accesses {
            consider(site.span, site.def);
        }
        for definition in data.defs.iter() {
            consider(definition.name_span, definition.id);
        }
        let definition = best.map(|(_, _, definition)| definition)?;
        // A required interface method's synthetic `Self` generic parameter
        // shares the method's name span and is allocated first; the method
        // declaration is the one the position names (Phase 56 rev 33).
        let entry = data.defs.try_get(definition)?;
        if entry.kind == DefKind::GenericParam && entry.name.as_ref() == "Self" {
            if let Some(method) = data.defs.iter().find(|candidate| {
                candidate.kind == DefKind::Method && candidate.name_span == entry.name_span
            }) {
                return Some(method.id);
            }
        }
        Some(definition)
    }

    /// The type of the innermost expression, field access or call at `byte`.
    pub fn type_at(&self, src: SourceId, byte: u32) -> Option<TyId> {
        let data = self.data.as_ref()?;
        let mut best: Option<(u32, TyId)> = None;
        let mut consider = |span: Span, node: ast::NodeId| {
            if span.src != src || span.lo.0 > byte || byte >= span.hi.0 || span.is_empty() {
                return;
            }
            let Some(ty) = data.check.types.get(&node).copied() else {
                return;
            };
            let length = span.hi.0 - span.lo.0;
            if best.is_none_or(|(previous, _)| length < previous) {
                best = Some((length, ty));
            }
        };
        for site in &data.resolution.uses {
            consider(site.span, site.node);
        }
        for site in &data.check.field_accesses {
            consider(site.span, site.node);
        }
        for (span, node) in &data.expr_spans {
            consider(*span, *node);
        }
        best.map(|(_, ty)| ty)
    }

    /// The declaration site of a definition (`Def::name_span`).
    pub fn declaration_span(&self, definition: DefId) -> Option<Span> {
        let data = self.data.as_ref()?;
        let definition = data.defs.try_get(definition)?;
        // Builtins can carry a dummy span in the user's first file.
        if !name_span_matches(&self.sources, definition) {
            return None;
        }
        self.navigation_span(definition.name_span)
    }

    /// Every recorded use of `definition`, in deterministic order.
    pub fn references(&self, definition: DefId) -> &[UseSite] {
        self.data
            .as_ref()
            .map(|data| data.uses.uses(definition))
            .unwrap_or(&[])
    }

    /// The declaration of the nominal type of the expression or binding at
    /// `byte` (Phase 56 rev 26): wrappers (`T?`, `Slice<T>`, `[T]`, `[T; N]`,
    /// `Ptr<T>`, `Result<T, E>`, ...) are looked through to the first nominal
    /// type, and a primitive or structural type with no declaration yields
    /// `None`.
    pub fn type_definition(&self, src: SourceId, byte: u32) -> Option<DefId> {
        let data = self.data.as_ref()?;
        if let Some(definition) = self.def_at(src, byte) {
            let is_type = data.defs.try_get(definition).is_some_and(|def| {
                matches!(
                    def.kind,
                    DefKind::Struct
                        | DefKind::Enum
                        | DefKind::Class
                        | DefKind::Distinct
                        | DefKind::Interface
                        | DefKind::GenericParam
                )
            });
            if is_type {
                return Some(definition);
            }
        }
        let ty = self.type_at(src, byte).or_else(|| {
            self.def_at(src, byte)
                .and_then(|definition| declared_type(data, definition))
        })?;
        nominal_def(data, ty, 0)
    }

    /// The hover answer at `byte`, or `None` when no name is there.
    pub fn hover(&self, src: SourceId, byte: u32) -> Option<Hover> {
        let data = self.data.as_ref()?;
        for import in &data.resolution.imports {
            if let Some(span) = import.path_spans.iter().find(|span| {
                span.src == src && !span.is_empty() && span.lo.0 <= byte && byte < span.hi.0
            }) {
                let path = import
                    .path
                    .iter()
                    .map(|segment| segment.as_ref())
                    .collect::<Vec<_>>()
                    .join(".");
                let is_module = crate::members::STDLIB_MODULES.contains(&path.as_str())
                    || data
                        .module_graph
                        .as_ref()
                        .and_then(|graph| {
                            graph.by_path.keys().find(|candidate| {
                                candidate
                                    .segments()
                                    .iter()
                                    .map(|segment| segment.as_ref())
                                    .collect::<Vec<_>>()
                                    .join(".")
                                    == path
                            })
                        })
                        .is_some();
                let documentation = if is_module {
                    if path.starts_with("core.")
                        || path.starts_with("alloc.")
                        || path.starts_with("std.")
                    {
                        "Standard library module."
                    } else {
                        "Imported module."
                    }
                } else {
                    "Imported declaration."
                };
                return Some(Hover {
                    def: None,
                    declaration_span: Some(*span),
                    type_name: Some(if is_module {
                        format!("module {path}")
                    } else {
                        format!("import {path}")
                    }),
                    declaration: None,
                    documentation: Some(documentation.to_string()),
                });
            }
        }
        let attribute = crate::ast_walk::attribute_at(&data.flat_ast.items, src, byte)
            .map(|attribute| (attribute.path.as_ref(), attribute.name_span))
            .or_else(|| group_attribute_span(self, src, byte).map(|span| ("group_attr", span)));
        if let Some((name, name_span)) = attribute {
            if let Some(info) = crate::members::attribute(name) {
                return Some(Hover {
                    def: None,
                    declaration_span: Some(name_span),
                    type_name: None,
                    declaration: Some(format!("attribute `@{}{}`", info.name, info.arguments)),
                    documentation: Some(info.documentation.to_string()),
                });
            }
        }
        if let Some(access) = crate::ast_walk::member_access(&data.flat_ast.items, src, byte) {
            if let Some(def) = crate::members::type_receiver_def(data, self, src, access.base) {
                if let Some(member) =
                    crate::members::type_member(data, Some(def), access.name.as_ref())
                {
                    return Some(Hover {
                        def: None,
                        declaration_span: Some(access.name_span),
                        type_name: Some(member.signature),
                        declaration: None,
                        documentation: Some(member.documentation.to_string()),
                    });
                }
            } else if let Some(receiver) = crate::members::receiver_type(self, src, access.base) {
                if let Some(member) =
                    crate::members::value_member(data, receiver, access.name.as_ref())
                {
                    return Some(Hover {
                        def: None,
                        declaration_span: Some(access.name_span),
                        type_name: Some(member.signature),
                        declaration: None,
                        documentation: Some(member.documentation.to_string()),
                    });
                }
            }
        }
        let definition = self.def_at(src, byte);
        if let Some(definition_ref) =
            definition.and_then(|definition| data.defs.try_get(definition))
        {
            if matches!(
                definition_ref.kind,
                DefKind::BuiltinFn | DefKind::BuiltinVariant
            ) {
                if let Some(builtin) = crate::members::builtin(definition_ref.name.as_ref()) {
                    return Some(Hover {
                        def: definition,
                        declaration_span: None,
                        type_name: Some(builtin.signature.to_string()),
                        declaration: None,
                        documentation: Some(builtin.documentation.to_string()),
                    });
                }
            }
        }
        let declaration_span = definition.and_then(|definition| self.declaration_span(definition));
        let at = self.type_at(src, byte);
        let type_name = at
            .or_else(|| definition.and_then(|definition| declared_type(data, definition)))
            .map(|ty| crate::typetext::type_text(data, ty));
        let declaration =
            definition.and_then(|definition| declaration_line(&self.sources, definition, data));
        // A position with only a type has no definition to document; the
        // nominal type's own declaration is the closest documentation
        // (Phase 56 rev 33).
        let documentation = definition
            .and_then(|definition| documentation(&self.sources, definition, data))
            .or_else(|| {
                definition.is_none().then(|| {
                    at.and_then(|ty| nominal_def(data, ty, 0))
                        .and_then(|nominal| documentation(&self.sources, nominal, data))
                })?
            });
        Some(Hover {
            def: definition,
            declaration_span,
            type_name,
            declaration,
            documentation,
        })
    }
}

/// The documentation block immediately above a declaration, with the comment
/// markers removed. A contiguous `//` run and a `/* ... */` block are both
/// documentation (Phase 56 rev 33). An attribute line directly above the
/// declaration is skipped (its own comments may then be included); a blank
/// line, a directive (`//@`, `//~`) or a code line ends the block.
pub(crate) fn documentation(
    sources: &span::SourceMap,
    definition: DefId,
    data: &FrontendData,
) -> Option<String> {
    let definition = data.defs.try_get(definition)?;
    if !name_span_matches(sources, definition) {
        return None;
    }
    let file = sources.try_file(definition.name_span.src)?;
    comment_above(file, definition.name_span)
}

pub(crate) fn comment_above(file: &span::SourceFile, name: span::Span) -> Option<String> {
    let mut line = file.line_col(name.lo).line;
    while line > 1 {
        let previous = line - 1;
        let text = file.line_text(previous).trim();
        // An attribute on the preceding declaration belongs to that declaration.
        if text.starts_with('@') && !text.contains([';', '{', '}']) {
            line = previous;
            continue;
        }
        break;
    }
    if line <= 1 {
        return None;
    }
    let previous = line - 1;
    if file.line_text(previous).trim_end().ends_with("*/") {
        return block_comment(file, previous);
    }
    let mut lines: Vec<String> = Vec::new();
    while line > 1 {
        let previous = line - 1;
        let text = file.line_text(previous).trim();
        let Some(comment) = text.strip_prefix("//") else {
            break;
        };
        if comment.starts_with('@') || comment.starts_with('~') {
            break;
        }
        let comment = comment.strip_prefix('/').unwrap_or(comment);
        let comment = comment.strip_prefix('!').unwrap_or(comment);
        lines.push(comment.strip_prefix(' ').unwrap_or(comment).to_string());
        line = previous;
        if lines.len() >= 64 {
            break;
        }
    }
    if lines.is_empty() {
        return None;
    }
    lines.reverse();
    Some(lines.join("\n"))
}

/// The `/* ... */` block whose closing line is `end`, with the delimiters and
/// the usual leading `*` of each interior line removed. An unterminated block
/// is not documentation.
fn block_comment(file: &span::SourceFile, end: u32) -> Option<String> {
    let mut start = end;
    let mut found = false;
    while start >= 1 {
        let text = file.line_text(start);
        if text.contains("/*") {
            found = true;
            break;
        }
        if start == 1 {
            break;
        }
        start -= 1;
    }
    if !found {
        return None;
    }
    let mut lines: Vec<String> = Vec::new();
    for line in start..=end {
        let text = file.line_text(line);
        let mut content = text.trim().to_string();
        if line == start {
            if let Some(open) = content.find("/*") {
                content = content[open + 2..].to_string();
            }
        }
        if line == end {
            if let Some(close) = content.rfind("*/") {
                content.truncate(close);
            }
        }
        let content = content.trim().to_string();
        let content = content.strip_prefix('*').unwrap_or(&content).to_string();
        let content = content.strip_prefix(' ').unwrap_or(&content).to_string();
        lines.push(content);
    }
    while lines.first().is_some_and(|line| line.is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }
    if lines.is_empty() {
        return None;
    }
    Some(lines.join("\n"))
}

fn declaration_line(
    sources: &span::SourceMap,
    definition: DefId,
    data: &FrontendData,
) -> Option<String> {
    let definition = data.defs.try_get(definition)?;
    if !name_span_matches(sources, definition) {
        return None;
    }
    let file = sources.try_file(definition.name_span.src)?;
    if let Some(name) = file
        .name()
        .strip_prefix("<stdlib:")
        .and_then(|s| s.strip_suffix('>'))
    {
        if let Some(entry) =
            crate::stdlib_api::module(name).and_then(|m| m.at(definition.name_span.lo.0))
        {
            return Some(entry.signature.clone());
        }
    }
    let line = file.line_col(definition.name_span.lo).line;
    let text = file.line_text(line).trim_end();
    (!text.is_empty()).then(|| text.to_string())
}

/// A compiler builtin's `name_span` can be a dummy at the start of the user's
/// first source; only report a declaration line/documentation when the span
/// really spells the definition's name.
fn name_span_matches(sources: &span::SourceMap, definition: &resolve::Def) -> bool {
    let Some(file) = sources.try_file(definition.name_span.src) else {
        return false;
    };
    file.text()
        .get(definition.name_span.lo.0 as usize..definition.name_span.hi.0 as usize)
        == Some(definition.name.as_ref())
}

/// The declared type of a field or function definition, when the tables have
/// it. Used by a future hover that shows a declaration's own type.
pub fn declared_type(data: &FrontendData, definition: DefId) -> Option<TyId> {
    let definition = data.defs.try_get(definition)?;
    match definition.kind {
        DefKind::Field => {
            let owner = definition.parent?;
            if let Some(fields) = data.check.tables.struct_fields.get(&owner) {
                if let Some((_, _, ty)) =
                    fields.iter().find(|(_, field, _)| *field == definition.id)
                {
                    return Some(*ty);
                }
            }
            data.check
                .tables
                .class_layout
                .get(&owner)
                .and_then(|layout| {
                    layout
                        .iter()
                        .find(|field| field.def == definition.id)
                        .map(|field| field.ty)
                })
        }
        DefKind::Fn | DefKind::Method => data
            .check
            .tables
            .fn_sigs
            .get(&definition.id)
            .map(|sig| sig.ret),
        DefKind::Param => {
            let owner = definition.parent.or_else(|| {
                data.check
                    .tables
                    .fn_param_defs
                    .iter()
                    .find(|(_, params)| params.contains(&definition.id))
                    .map(|(owner, _)| *owner)
            })?;
            let params = data.check.tables.fn_param_defs.get(&owner)?;
            let index = params.iter().position(|param| *param == definition.id)?;
            data.check
                .tables
                .fn_sigs
                .get(&owner)?
                .params
                .get(index)
                .copied()
        }
        DefKind::Local | DefKind::Static => {
            crate::completion::local_types_by_def(data, definition.name_span.src)
                .get(&definition.id)
                .copied()
        }
        _ => None,
    }
}

/// The first nominal definition inside `ty`, looking through wrappers.
fn nominal_def(data: &FrontendData, ty: TyId, depth: u32) -> Option<DefId> {
    use ty::TyKind;
    if depth > 8 {
        return None;
    }
    let cx = &data.check.cx;
    let next = |ty| nominal_def(data, ty, depth + 1);
    match cx.kind(cx.resolve(ty)) {
        TyKind::Struct(def, _)
        | TyKind::Class(def, _)
        | TyKind::Enum(def, _)
        | TyKind::Interface(def, _)
        | TyKind::Distinct(def)
        | TyKind::Param(def) => Some(*def),
        TyKind::Optional(inner)
        | TyKind::Slice(inner)
        | TyKind::OwnedSlice(inner)
        | TyKind::Array(inner, _)
        | TyKind::Ptr(inner)
        | TyKind::NonNull(inner)
        | TyKind::Pinned(inner)
        | TyKind::AlignedPtr(inner, _)
        | TyKind::RawColumn(inner) => next(*inner),
        TyKind::Result(ok, error) => next(*ok).or_else(|| next(*error)),
        TyKind::Tuple(elements) | TyKind::TypeSet(elements) => {
            elements.iter().find_map(|ty| next(*ty))
        }
        TyKind::Range(inner, _) | TyKind::RangeFrom(inner) | TyKind::RangeTo(inner, _) => {
            next(*inner)
        }
        TyKind::PackElement(inner, _) => next(*inner),
        TyKind::Func(signature) => signature
            .params
            .iter()
            .find_map(|ty| next(*ty))
            .or_else(|| next(signature.ret)),
        TyKind::PackTuple { fixed, pack } => fixed
            .iter()
            .find_map(|ty| next(*ty))
            .or_else(|| pack.and_then(next)),
        _ => None,
    }
}

// Group wrappers are expanded away by the parser; only their source tokens remain.
fn group_attribute_span(frontend: &Frontend, src: SourceId, byte: u32) -> Option<Span> {
    let file = frontend.sources.try_file(src)?;
    let word = crate::navigation::word_span(src, file.text(), byte)?;
    if file.text().get(word.lo.to_usize()..word.hi.to_usize()) != Some("group_attr") {
        return None;
    }
    let lexed = lexer::lex(&frontend.sources, src);
    lexed.tokens.windows(2).find_map(|tokens| {
        let name = &tokens[1];
        (tokens[0].kind == lexer::TokenKind::Punct(lexer::Punct::At)
            && matches!(&name.kind, lexer::TokenKind::Ident(name) if name.as_ref() == "group_attr")
            && name.span == word)
            .then_some(name.span)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_frontend_has_no_queries() {
        let frontend = Frontend {
            sources: span::SourceMap::new(),
            diagnostics: Vec::new(),
            options: crate::AnalysisOptions::default(),
            data: None,
            actions: None,
        };
        assert!(frontend.def_at(SourceId(0), 0).is_none());
        assert!(frontend.type_at(SourceId(0), 0).is_none());
        assert!(frontend.references(DefId(0)).is_empty());
    }
}
