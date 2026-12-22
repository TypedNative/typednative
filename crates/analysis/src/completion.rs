//! Completion: identifier, member and keyword candidates (LSP F2).
//!
//! Identifier candidates are table-derived; the context (the token before the
//! cursor) and the replacement range of the typed prefix are read from the file
//! text, which the phase contract allows for completion only. Scope is
//! approximate: locals/parameters are offered when their declaration is inside
//! the enclosing function and before the cursor, and a shadowed name keeps the
//! nearest declaration.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use ast::{Block, ClassMember, ExprKind, Item, MethodDecl, Stmt, StmtKind};
use resolve::modules::ModulePath;
use resolve::table::{PRELUDE_BUILTIN_VALUES, PRELUDE_TYPES};
use resolve::{DefId, DefKind};
use span::{SourceId, SourceMap, Span};
use symbol::sym;
use ty::{TyId, TyKind};

use crate::frontend::{Frontend, FrontendData};

/// The kind of a completion candidate; the protocol layer maps it to LSP.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CompletionKind {
    #[default]
    Variable,
    Parameter,
    Field,
    Function,
    Method,
    Struct,
    Class,
    Interface,
    Enum,
    Constant,
    Type,
    TypeAlias,
    TypeParameter,
    Module,
    Keyword,
    /// A type-level property (`T.Size`, `T.Align`, `T.Copyable`, ...).
    Property,
    /// An enum variant offered after an enum type receiver (`Shape.`).
    EnumMember,
    /// A declaration attribute offered after `@`.
    Attribute,
    /// A snippet (a template with tab stops) offered at a line start.
    Snippet,
}

/// One completion candidate. `range` is the identifier prefix to replace.
/// `additional_edits` are extra changes in the same file (an auto-import);
/// `insert_text` overrides the label when the candidate is a snippet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CompletionCandidate {
    pub name: String,
    pub kind: CompletionKind,
    pub detail: Option<String>,
    pub range: (u32, u32),
    pub additional_edits: Vec<(u32, u32, String)>,
    pub insert_text: Option<String>,
    pub documentation: Option<String>,
}

const STATEMENT_KEYWORDS: &[&str] = &[
    "let",
    "if",
    "else",
    "while",
    "for",
    "of",
    "in",
    "match",
    "return",
    "break",
    "continue",
    "try",
    "region",
    "parallel",
    "concurrent",
    "join",
    "move",
    "read",
    "write",
];

const ITEM_KEYWORDS: &[&str] = &[
    "function",
    "struct",
    "class",
    "interface",
    "enum",
    "distinct",
    "extension",
    "implements",
    "const",
    "let",
    "type",
    "import",
    "export",
    "internal",
    "when",
    "where",
    "for",
    "build",
    "move",
    "read",
    "write",
    "async",
    "virtual",
    "override",
    "trusted",
    "extern",
    "meta",
    "static",
];

#[derive(Clone, Copy, Default)]
struct Enclosing {
    function: Option<Span>,
    owner: Option<Span>,
}

impl Frontend {
    /// The completion candidates at `byte` in `src`, using the analysed file
    /// text for the cursor context.
    pub fn completion(&self, src: SourceId, byte: u32) -> Vec<CompletionCandidate> {
        let Some(file) = self.sources.try_file(src) else {
            return Vec::new();
        };
        self.completion_with_text(src, byte, file.text())
    }

    /// Completion with an explicit context text (the unsaved buffer while a
    /// syntax error prevents a coherent front end). Definition types and
    /// imported names still come from the retained front end; `byte` is an
    /// offset into `context`.
    pub fn completion_with_text(
        &self,
        src: SourceId,
        byte: u32,
        context: &str,
    ) -> Vec<CompletionCandidate> {
        let Some(data) = self.data.as_ref() else {
            return Vec::new();
        };
        let Some(source_file) = self.sources.try_file(src) else {
            return Vec::new();
        };
        let source_text = source_file.text();
        let mut byte = (byte as usize).min(context.len());
        while byte > 0 && !context.is_char_boundary(byte) {
            byte -= 1;
        }
        let byte = byte as u32;
        let word_start = word_start(context, byte);
        let range = (word_start, byte);
        if let Some(candidates) = import_candidates(data, context, byte) {
            return candidates;
        }
        if let Some(candidates) = struct_field_candidates(data, src, context, byte, word_start) {
            return candidates;
        }
        if let Some(candidates) = variant_candidates(data, self, src, context, byte, word_start) {
            return candidates;
        }
        if let Some(dot) = member_dot(context, word_start) {
            if let Some(receiver) = previous_non_whitespace(context, dot) {
                if let Some(expr) =
                    crate::ast_walk::receiver_expr_at(&data.flat_ast.items, src, receiver).or_else(
                        || crate::ast_walk::enclosing_expr_at(&data.flat_ast.items, src, receiver),
                    )
                {
                    if let Some(defs) = crate::members::metadata_type_defs(data, expr) {
                        let mut sets = defs.into_iter().map(|(def, ty)| {
                            type_member_candidates(
                                data,
                                def,
                                Some(ty),
                                self.options.native_simd_lanes,
                                range,
                            )
                        });
                        let mut candidates = sets.next().unwrap_or_default();
                        for members in sets {
                            candidates.retain_mut(|candidate| {
                                let Some(member) = members.iter().find(|member| {
                                    member.name == candidate.name && member.kind == candidate.kind
                                }) else {
                                    return false;
                                };
                                if candidate.detail != member.detail {
                                    candidate.detail = None;
                                }
                                true
                            });
                        }
                        return candidates;
                    }
                    if let Some(members) = crate::members::metadata_members(data, expr) {
                        let mut candidates: Vec<_> = members
                            .into_iter()
                            .map(|member| CompletionCandidate {
                                name: member.name,
                                kind: matching_kind(member.kind),
                                detail: Some(member.signature),
                                range,
                                ..CompletionCandidate::default()
                            })
                            .collect();
                        candidates.sort_by(|a, b| {
                            (rank(a.kind), a.name.as_str()).cmp(&(rank(b.kind), b.name.as_str()))
                        });
                        return candidates;
                    }
                    if let Some(def) = crate::members::type_receiver_def(data, self, src, expr) {
                        return type_member_candidates(
                            data,
                            Some(def),
                            data.check.types.get(&expr.id).copied(),
                            self.options.native_simd_lanes,
                            range,
                        );
                    }
                }
                if let Some(ty) = self.type_at(src, receiver) {
                    return member_candidates(
                        data,
                        src,
                        ty,
                        crate::ast_walk::enclosing_expr_at(&data.flat_ast.items, src, receiver),
                        self.options.native_simd_lanes,
                        range,
                    );
                }
                if let Some(candidates) =
                    module_member_candidates(data, src, context, receiver, range)
                {
                    return candidates;
                }
            }
            return Vec::new();
        }

        if let Some(candidates) = attribute_argument_candidates(data, context, byte) {
            return candidates;
        }
        if let Some(candidates) = attribute_candidates(context, word_start, range) {
            return candidates;
        }

        let mut ranked: Vec<(CompletionCandidate, u32)> = Vec::new();

        let enclosing = enclosing_scope(&data.flat_ast.items, src, byte);
        let local_types = local_types_by_def(data, src);
        for definition in data.defs.iter() {
            if definition.name_span.src != src {
                continue;
            }
            let (kind, visible) = match definition.kind {
                DefKind::Local | DefKind::Static => (
                    CompletionKind::Variable,
                    enclosing.function.is_some_and(|span| {
                        contains(span, definition.name_span) && definition.name_span.lo.0 < byte
                    }),
                ),
                DefKind::Param => (
                    CompletionKind::Parameter,
                    enclosing.function.is_some_and(|span| {
                        contains(span, definition.name_span) && definition.name_span.lo.0 < byte
                    }),
                ),
                DefKind::GenericParam => (
                    CompletionKind::TypeParameter,
                    definition.name_span.lo.0 < byte
                        && (enclosing
                            .function
                            .is_some_and(|span| contains(span, definition.name_span))
                            || enclosing
                                .owner
                                .is_some_and(|span| contains(span, definition.name_span))),
                ),
                DefKind::Struct => (CompletionKind::Struct, true),
                DefKind::Class => (CompletionKind::Class, true),
                DefKind::Interface => (CompletionKind::Interface, true),
                DefKind::Enum => (CompletionKind::Enum, true),
                DefKind::Distinct => (CompletionKind::Type, true),
                DefKind::Fn => (CompletionKind::Function, true),
                DefKind::Const => (CompletionKind::Constant, true),
                DefKind::Global => (CompletionKind::Variable, true),
                DefKind::OverloadGroup => (CompletionKind::Function, true),
                DefKind::Field
                | DefKind::Method
                | DefKind::Variant
                | DefKind::Extension
                | DefKind::BuiltinType
                | DefKind::BuiltinFn
                | DefKind::BuiltinVariant
                | DefKind::Predicate
                | DefKind::BuildInput => continue,
            };
            if !visible {
                continue;
            }
            let detail = matches!(definition.kind, DefKind::Local | DefKind::Static)
                .then(|| local_types.get(&definition.id))
                .flatten()
                .map(|ty| crate::typetext::type_text(data, *ty));
            let offset = match definition.kind {
                DefKind::Local | DefKind::Static | DefKind::Param | DefKind::GenericParam => {
                    definition.name_span.lo.0
                }
                _ => 0,
            };
            ranked.push((
                CompletionCandidate {
                    name: definition.name.to_string(),
                    kind,
                    detail,
                    range,
                    ..CompletionCandidate::default()
                },
                offset,
            ));
        }

        collect_type_aliases(&data.flat_ast.items, src, source_text, range, &mut ranked);

        for import in &data.resolution.imports {
            if import.local_name_span.src != src {
                continue;
            }
            ranked.push((
                CompletionCandidate {
                    name: import.local_name.to_string(),
                    kind: import_kind(data, import),
                    detail: Some("imported".to_string()),
                    range,
                    ..CompletionCandidate::default()
                },
                0,
            ));
        }

        for name in PRELUDE_TYPES {
            let builtin = crate::members::builtin(name);
            ranked.push((
                CompletionCandidate {
                    name: (*name).to_string(),
                    kind: if builtin.is_some() {
                        CompletionKind::Function
                    } else {
                        CompletionKind::Type
                    },
                    detail: Some(
                        builtin
                            .map(|builtin| builtin.signature.to_string())
                            .unwrap_or_else(|| "prelude".to_string()),
                    ),
                    range,
                    ..CompletionCandidate::default()
                },
                0,
            ));
        }
        for name in PRELUDE_BUILTIN_VALUES {
            let detail = crate::members::builtin(name)
                .map(|builtin| builtin.signature.to_string())
                .unwrap_or_else(|| "prelude".to_string());
            ranked.push((
                CompletionCandidate {
                    name: (*name).to_string(),
                    kind: if *name == "none" {
                        CompletionKind::Constant
                    } else {
                        CompletionKind::Function
                    },
                    detail: Some(detail),
                    range,
                    ..CompletionCandidate::default()
                },
                0,
            ));
        }

        for candidate in modifier_candidates(context, word_start, byte, range) {
            ranked.push((candidate, 0));
        }
        if line_start_is_whitespace(context, word_start) {
            if enclosing.function.is_none() {
                for candidate in snippet_candidates(range) {
                    ranked.push((candidate, 0));
                }
            }
            let keywords = if enclosing.function.is_some() {
                STATEMENT_KEYWORDS
            } else {
                ITEM_KEYWORDS
            };
            for keyword in keywords {
                ranked.push((
                    CompletionCandidate {
                        name: (*keyword).to_string(),
                        kind: CompletionKind::Keyword,
                        detail: None,
                        range,
                        ..CompletionCandidate::default()
                    },
                    0,
                ));
            }
        }

        let visible: HashSet<String> = ranked
            .iter()
            .map(|(candidate, _)| candidate.name.clone())
            .collect();
        for candidate in auto_import_candidates(data, self, src, context, byte, word_start) {
            if !visible.contains(&candidate.name) {
                ranked.push((candidate, 0));
            }
        }
        let in_struct_value = crate::ast_walk::struct_literal_at(&data.flat_ast.items, src, byte)
            .is_some_and(|(expr, _)| !struct_field_position(context, expr.span, byte));
        if !in_struct_value && is_type_position(context, byte) {
            ranked.retain(|(candidate, _)| is_type_kind(candidate.kind));
        }
        ranked.sort_by(|(a, a_offset), (b, b_offset)| {
            (rank(a.kind), a.name.as_str(), std::cmp::Reverse(*a_offset)).cmp(&(
                rank(b.kind),
                b.name.as_str(),
                std::cmp::Reverse(*b_offset),
            ))
        });
        let mut seen = HashSet::new();
        ranked
            .into_iter()
            .map(|(candidate, _)| candidate)
            .filter(|candidate| seen.insert(candidate.name.clone()))
            .collect()
    }
}

/// Fields in a struct or class literal's name position (`S { | }`,
/// `S { a: 1, | }`). A value position (`S { a: | }`) returns `None`.
fn struct_field_candidates(
    data: &FrontendData,
    src: SourceId,
    context: &str,
    byte: u32,
    word_start: u32,
) -> Option<Vec<CompletionCandidate>> {
    let (expr, _) = crate::ast_walk::struct_literal_at(&data.flat_ast.items, src, byte)?;
    if !struct_field_position(context, expr.span, byte) {
        return None;
    }
    let def = data.resolution.def_of(expr.id)?;
    let entry = data.defs.get(def);
    let declared: Vec<(symbol::Symbol, DefId, TyId)> = match entry.kind {
        DefKind::Struct => data
            .check
            .tables
            .struct_fields
            .get(&def)
            .cloned()
            .unwrap_or_default(),
        DefKind::Class => data
            .check
            .tables
            .class_layout
            .get(&def)
            .map(|layout| {
                layout
                    .iter()
                    .map(|field| (field.name.clone(), field.def, field.ty))
                    .collect()
            })
            .unwrap_or_default(),
        _ => return None,
    };
    // The retained AST's field spans are from the last coherent buffer; use
    // the current text to know which entries are already written (an edit can
    // shift the old spans).
    let used = fields_in_literal_text(context, expr.span.lo.0, byte);
    let mut candidates: Vec<CompletionCandidate> = declared
        .into_iter()
        .filter(|(name, _, _)| !used.contains(name.as_ref()))
        .map(|(name, _, ty)| CompletionCandidate {
            name: name.to_string(),
            kind: CompletionKind::Field,
            detail: Some(crate::typetext::type_text(data, ty)),
            range: (word_start, byte),
            ..CompletionCandidate::default()
        })
        .collect();
    candidates.sort_by(|left, right| left.name.cmp(&right.name));
    Some(candidates)
}

/// The field names already written in the literal's text, up to `byte`.
fn fields_in_literal_text(context: &str, literal_start: u32, byte: u32) -> HashSet<String> {
    let start = literal_start as usize;
    let end = (byte as usize).min(context.len());
    let Some(open) = context[start..end].find('{').map(|index| start + index) else {
        return HashSet::new();
    };
    let bytes = context.as_bytes();
    let mut used = HashSet::new();
    let mut depth = 0u32;
    let mut string = false;
    let mut escape = false;
    let mut entry_start = open + 1;
    let mut index = open + 1;
    while index <= end {
        let ch = if index == end { b',' } else { bytes[index] };
        if string {
            if escape {
                escape = false;
            } else if ch == b'\\' {
                escape = true;
            } else if ch == b'"' {
                string = false;
            }
            index += 1;
            continue;
        }
        match ch {
            b'"' => string = true,
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                let entry = context[entry_start..index].trim();
                if let Some((name, _)) = entry.split_once(':') {
                    let name = name.trim();
                    if !name.is_empty()
                        && name
                            .chars()
                            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
                    {
                        used.insert(name.to_string());
                    }
                }
                entry_start = index + 1;
            }
            _ => {}
        }
        index += 1;
    }
    used
}

/// True when the cursor is in the name position of a struct literal: the last
/// top-level `{`/`,` after the literal start has no `:` after it.
fn struct_field_position(context: &str, literal: Span, byte: u32) -> bool {
    let start = literal.lo.0 as usize;
    let end = (byte as usize).min(context.len());
    if start >= end {
        return false;
    }
    let bytes = context.as_bytes();
    let mut index = start;
    let mut depth = 0u32;
    let mut string = false;
    let mut escape = false;
    let mut opened = false;
    let mut field_position = false;
    let mut colon = false;
    while index < end {
        let ch = bytes[index];
        if string {
            if escape {
                escape = false;
            } else if ch == b'\\' {
                escape = true;
            } else if ch == b'"' {
                string = false;
            }
            index += 1;
            continue;
        }
        match ch {
            b'"' => string = true,
            b'{' => {
                depth += 1;
                if depth == 1 {
                    opened = true;
                    field_position = true;
                    colon = false;
                }
            }
            b'}' => depth = depth.saturating_sub(1),
            b',' if opened && depth == 1 => {
                field_position = true;
                colon = false;
            }
            b':' if opened && depth == 1 => colon = true,
            _ => {}
        }
        index += 1;
    }
    opened && field_position && !colon
}

/// Enum variants after a leading `.` (`is .`, a contextual value) or in a
/// `match` arm pattern. The scrutinee type is used when the AST makes it
/// available; otherwise every enum in the compilation is offered.
fn variant_candidates(
    data: &FrontendData,
    frontend: &Frontend,
    src: SourceId,
    context: &str,
    byte: u32,
    word_start: u32,
) -> Option<Vec<CompletionCandidate>> {
    let dot = leading_dot(context, word_start);
    let match_expr = match_pattern_expr(&data.flat_ast.items, src, context, byte);
    if dot.is_none() && match_expr.is_none() {
        return None;
    }
    let mut enums: Vec<DefId> = Vec::new();
    let context_expr = if dot.is_some() {
        crate::ast_walk::enclosing_expr_at(&data.flat_ast.items, src, byte)
    } else {
        match_expr
    };
    if let Some(expr) = context_expr {
        let scrutinee = match &expr.kind {
            ExprKind::Is { scrutinee, .. } | ExprKind::Match { scrutinee, .. } => Some(scrutinee),
            _ => None,
        };
        if let Some(scrutinee) = scrutinee {
            if let Some(ty) = expr_type(data, frontend, src, scrutinee) {
                if let Some(def) = enum_def(data, ty) {
                    enums.push(def);
                }
            }
        }
    }
    if enums.is_empty() {
        enums.extend(
            data.defs
                .iter()
                .filter(|definition| definition.kind == DefKind::Enum)
                .map(|definition| definition.id),
        );
    }
    enums.sort();
    enums.dedup();
    let prefix = &context[word_start as usize..byte as usize];
    let mut candidates = Vec::new();
    for def in enums {
        let Some(variants) = data.check.tables.enum_variants.get(&def) else {
            continue;
        };
        let enum_name = data.defs.get(def).name.to_string();
        for variant in variants {
            let Some(entry) = data.defs.try_get(*variant) else {
                continue;
            };
            let name = entry.name.to_string();
            if !name.starts_with(prefix) {
                continue;
            }
            candidates.push(CompletionCandidate {
                name,
                kind: CompletionKind::EnumMember,
                detail: Some(enum_name.clone()),
                range: (word_start, byte),
                ..CompletionCandidate::default()
            });
        }
    }
    candidates.sort_by(|left, right| left.name.cmp(&right.name));
    candidates.dedup_by(|left, right| left.name == right.name);
    Some(candidates)
}

/// The dot of a leading contextual variant (not a value member access).
fn leading_dot(context: &str, word_start: u32) -> Option<u32> {
    let dot = member_dot(context, word_start)?;
    let before = context[..dot as usize].trim_end();
    if before.ends_with("is") || before.ends_with("return") {
        return Some(dot);
    }
    match before.chars().last() {
        None => Some(dot),
        Some('>') if before.ends_with("=>") => Some(dot),
        Some('(' | ',' | '{' | '=' | '|' | ':' | ';') => Some(dot),
        _ => None,
    }
}

/// When the cursor is in a `match` arm's pattern (before `=>`), return that
/// match expression.
fn match_pattern_expr<'a>(
    items: &'a [Item],
    src: SourceId,
    context: &str,
    byte: u32,
) -> Option<&'a ast::Expr> {
    let expr = crate::ast_walk::enclosing_expr_at(items, src, byte)?;
    if !matches!(expr.kind, ExprKind::Match { .. }) {
        return None;
    }
    let start = expr.span.lo.0 as usize;
    let end = (byte as usize).min(context.len());
    if start >= end || end > expr.span.hi.0 as usize {
        return None;
    }
    let text = &context[start..end];
    let open = text.rfind('{')?;
    let segment = &text[open + 1..];
    if segment.contains("=>") {
        return None;
    }
    Some(expr)
}

fn expr_type(
    data: &FrontendData,
    frontend: &Frontend,
    src: SourceId,
    expr: &ast::Expr,
) -> Option<TyId> {
    data.check
        .types
        .get(&expr.id)
        .copied()
        .or_else(|| frontend.type_at(src, expr.span.hi.0.saturating_sub(1)))
}

fn enum_def(data: &FrontendData, ty: TyId) -> Option<DefId> {
    let resolved = data.check.cx.resolve(ty);
    match data.check.cx.kind(resolved) {
        TyKind::Enum(def, _) => Some(*def),
        _ => None,
    }
}

/// Auto-import candidates for an unresolved identifier: an exported name of a
/// module the file has not imported, with an `import <module>.<name>;` edit.
///
/// Loaded modules are exact; root-package modules are parsed on demand; the
/// standard library is parsed once per process (the editor only needs names
/// and kinds). A name already visible in the file is skipped by the caller.
fn auto_import_candidates(
    data: &FrontendData,
    frontend: &Frontend,
    src: SourceId,
    context: &str,
    byte: u32,
    word_start: u32,
) -> Vec<CompletionCandidate> {
    let prefix = &context[word_start as usize..byte as usize];
    if prefix.is_empty() {
        return Vec::new();
    }
    let current_module = data.module_graph.as_ref().and_then(|graph| {
        graph
            .modules
            .iter()
            .find(|module| module.source == src)
            .map(|module| {
                module
                    .path
                    .segments()
                    .iter()
                    .map(|segment| segment.as_ref())
                    .collect::<Vec<_>>()
                    .join(".")
            })
    });
    let mut loaded = HashSet::new();
    let mut out = Vec::new();
    let mut push = |module: &str, name: String, kind: CompletionKind| {
        if !name.starts_with(prefix)
            || current_module.as_deref() == Some(module)
            || !visible_export(module, &name, prefix)
        {
            return;
        }
        let import = format!("import {module}.{name};");
        let Some((span, text)) =
            crate::actions::import_insertion(frontend, &data.flat_ast.items, src, &import)
        else {
            return;
        };
        out.push(CompletionCandidate {
            name,
            kind,
            detail: Some(format!("import from {module}")),
            range: (word_start, byte),
            additional_edits: vec![(span.lo.0, span.hi.0, text)],
            ..CompletionCandidate::default()
        });
    };
    if let Some(graph) = &data.module_graph {
        for module in &graph.modules {
            if module.source == src {
                continue;
            }
            let path = module
                .path
                .segments()
                .iter()
                .map(|segment| segment.as_ref())
                .collect::<Vec<_>>()
                .join(".");
            loaded.insert(path.clone());
            for (name, definition) in module.exports.iter() {
                let Some(entry) = data.defs.try_get(definition) else {
                    continue;
                };
                if matches!(
                    entry.kind,
                    DefKind::Field
                        | DefKind::Method
                        | DefKind::Variant
                        | DefKind::Local
                        | DefKind::Param
                        | DefKind::Extension
                ) {
                    continue;
                }
                push(&path, name.to_string(), kind_of(entry.kind));
            }
        }
    }
    for module in package_module_paths(data) {
        if loaded.contains(&module) {
            continue;
        }
        for (name, kind) in module_exports(data, &module) {
            push(&module, name, kind);
        }
    }
    for (module, name, kind) in stdlib_auto_imports() {
        if loaded.contains(module) {
            continue;
        }
        push(module, name.clone(), *kind);
    }
    out.sort_by(|left, right| {
        (rank(left.kind), left.name.as_str(), left.detail.as_deref()).cmp(&(
            rank(right.kind),
            right.name.as_str(),
            right.detail.as_deref(),
        ))
    });
    out.dedup_by(|left, right| left.name == right.name);
    out
}

/// The standard library's exported names, parsed once for auto-import.
fn stdlib_auto_imports() -> &'static [(String, String, CompletionKind)] {
    static EXPORTS: OnceLock<Vec<(String, String, CompletionKind)>> = OnceLock::new();
    EXPORTS.get_or_init(|| {
        let mut exports = Vec::new();
        for module in crate::members::STDLIB_MODULES {
            // Prefer the canonical path for generated imports.
            if *module == "std.http" {
                continue;
            }
            let path = ModulePath::new(module.split('.').map(sym));
            let Some(text) = resolve::stdlib::source(&path) else {
                continue;
            };
            for (name, kind) in stdlib_exports(module, text) {
                exports.push(((*module).to_string(), name, kind));
            }
        }
        exports
    })
}

/// The exported declarations of the module named by the receiver before a `.`
/// (Section 5.14.1). The receiver is a module import (a module path or a module
/// alias); a named-declaration import and a non-module name contribute
/// nothing. The member list is the module's `ExportMap`, in name order.
fn module_member_candidates(
    data: &FrontendData,
    src: SourceId,
    context: &str,
    receiver: u32,
    range: (u32, u32),
) -> Option<Vec<CompletionCandidate>> {
    let receiver_end = receiver as usize + 1;
    if receiver_end > context.len() {
        return None;
    }
    let path_start = qualified_path_start(context, receiver_end as u32) as usize;
    let path_text = &context[path_start..receiver_end];
    if path_text.is_empty() {
        return None;
    }
    // A receiver may be a single module name, an import alias, or a
    // multi-segment fully-qualified module path (`core.cmp.`). Resolve the
    // first segment through an import binding, then use the module's exports.
    let segments: Vec<&str> = path_text.split('.').collect();
    let module = if let Some(binding) = data.resolution.imports.iter().find(|binding| {
        binding.local_name_span.src == src && binding.local_name.as_ref() == segments[0]
    }) {
        let mut path = binding
            .path
            .iter()
            .map(|segment| segment.as_ref().to_string())
            .collect::<Vec<_>>();
        path.extend(segments[1..].iter().map(|segment| (*segment).to_string()));
        path.join(".")
    } else {
        path_text.to_string()
    };
    let prefix = &context[range.0 as usize..range.1 as usize];
    let exports = module_exports(data, &module);
    if exports.is_empty() {
        return None;
    }
    let mut candidates: Vec<CompletionCandidate> = exports
        .into_iter()
        .filter(|(name, _)| visible_export(&module, name, prefix))
        .map(|(name, kind)| CompletionCandidate {
            detail: Some(export_hint(&module, &name).to_string()),
            name,
            kind,
            range,
            ..CompletionCandidate::default()
        })
        .collect();
    sort_module_candidates(&mut candidates, &module);
    Some(candidates)
}

/// The start of the qualified path ending at `end` (inclusive): identifiers
/// separated by single dots, with no whitespace in between.
fn qualified_path_start(text: &str, end: u32) -> u32 {
    let bytes = text.as_bytes();
    let mut index = (end as usize + 1).min(bytes.len());
    while index > 0 {
        let byte = bytes[index - 1];
        if byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'.' {
            if byte == b'.' && index >= 2 && bytes[index - 2] == b'.' {
                break;
            }
            index -= 1;
        } else {
            break;
        }
    }
    index as u32
}

/// The fields and methods a call on `receiver` can select (Section 5.14.1).
fn member_candidates(
    data: &FrontendData,
    src: SourceId,
    receiver: TyId,
    receiver_expr: Option<&ast::Expr>,
    native_simd_lanes: i64,
    range: (u32, u32),
) -> Vec<CompletionCandidate> {
    let receiver = unpacked_type(&data.check.cx, receiver);
    let methods = receiver_method_defs(data, receiver);
    let visible: Vec<_> = methods
        .iter()
        .copied()
        .filter(|method| method_is_active(data, src, *method))
        .collect();
    let (cx, signatures) = ty::check::completion::completion_methods(
        &data.check,
        &data.defs,
        &data.resolution,
        receiver,
        receiver_expr,
        native_simd_lanes,
        &visible,
    );
    let mut projected = data.clone();
    projected.check.cx = cx;
    for method in &methods {
        projected.check.tables.fn_sigs.remove(method);
    }
    projected.check.tables.methods.retain(|_, method| {
        signatures.contains_key(method) || data.check.tables.method_overloads.contains_key(method)
    });
    for methods in projected.check.tables.extension_candidates.values_mut() {
        methods.retain(|method| signatures.contains_key(method));
    }
    projected.check.tables.fn_sigs.extend(signatures);
    let data = &projected;
    let kind = data.check.cx.kind(receiver).clone();
    let is_aggregate = matches!(kind, TyKind::Struct(..) | TyKind::Class(..));
    let mut candidates: Vec<CompletionCandidate> = if is_aggregate {
        ty::type_field_infos(
            &data.check.cx,
            &data.check.tables,
            &data.check.struct_instances,
            receiver,
        )
        .into_iter()
        .map(|field| CompletionCandidate {
            name: field.name.to_string(),
            kind: CompletionKind::Field,
            detail: Some(crate::typetext::type_text(data, field.ty)),
            range,
            ..CompletionCandidate::default()
        })
        .collect()
    } else {
        Vec::new()
    };
    let mut seen: HashSet<String> = candidates.iter().map(|c| c.name.clone()).collect();

    match &kind {
        TyKind::Struct(def, _) | TyKind::Class(def, _) | TyKind::Enum(def, _) => {
            collect_nominal_methods(data, src, *def, range, &mut seen, &mut candidates);
        }
        TyKind::Interface(iface, _) => {
            collect_interface_methods(data, src, *iface, range, &mut seen, &mut candidates);
        }
        TyKind::Param(param) => {
            collect_bound_methods(data, *param, range, &mut seen, &mut candidates);
        }
        TyKind::Bool | TyKind::Char | TyKind::Int(_) | TyKind::Uint(_) | TyKind::Float(_) => {
            if let Some(def) = ty::builtin_type_def(&data.defs, &kind) {
                collect_nominal_methods(data, src, def, range, &mut seen, &mut candidates);
            }
        }
        _ => {}
    }

    for member in crate::members::value_members(data, receiver) {
        if seen.insert(member.name.to_string()) {
            candidates.push(CompletionCandidate {
                name: member.name.to_string(),
                kind: matching_kind(member.kind),
                detail: Some(member.signature),
                range,
                ..CompletionCandidate::default()
            });
        }
    }

    candidates
        .sort_by(|a, b| (rank(a.kind), a.name.as_str()).cmp(&(rank(b.kind), b.name.as_str())));
    candidates
}

/// A type-pack access wrapper is erased before the member lookup; it qualifies
/// how the value is borrowed, not which members it has.
fn matching_kind(kind: crate::members::MemberKind) -> CompletionKind {
    match kind {
        crate::members::MemberKind::Method => CompletionKind::Method,
        crate::members::MemberKind::Property => CompletionKind::Property,
    }
}

/// The type-receiver candidates: type-level members/properties, the type's
/// associated functions and (for an enum) its variants. Instance fields and
/// methods are never offered here: `Type.field` is not a value member.
fn type_member_candidates(
    data: &FrontendData,
    def: Option<DefId>,
    receiver: Option<TyId>,
    native_simd_lanes: i64,
    range: (u32, u32),
) -> Vec<CompletionCandidate> {
    let mut methods: Vec<_> = data
        .check
        .tables
        .assoc_functions
        .iter()
        .chain(data.check.tables.methods.iter())
        .filter_map(|((owner, _), method)| {
            (Some(*owner) == def && data.check.tables.static_methods.contains(method))
                .then_some(*method)
        })
        .collect();
    methods.sort();
    methods.dedup();
    let projected;
    let data = if let Some(receiver) = receiver.filter(|_| !methods.is_empty()) {
        let (cx, signatures) = ty::check::completion::completion_methods(
            &data.check,
            &data.defs,
            &data.resolution,
            receiver,
            None,
            native_simd_lanes,
            &methods,
        );
        let mut copy = data.clone();
        copy.check.cx = cx;
        copy.check
            .tables
            .assoc_functions
            .retain(|(owner, _), method| Some(*owner) != def || signatures.contains_key(method));
        copy.check.tables.methods.retain(|(owner, _), method| {
            Some(*owner) != def
                || !data.check.tables.static_methods.contains(method)
                || signatures.contains_key(method)
        });
        copy.check.tables.fn_sigs.extend(signatures);
        projected = copy;
        &projected
    } else {
        data
    };
    let mut candidates: Vec<CompletionCandidate> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for member in crate::members::type_members(data, def) {
        if seen.insert(member.name.to_string()) {
            candidates.push(CompletionCandidate {
                name: member.name.to_string(),
                kind: matching_kind(member.kind),
                detail: Some(member.signature),
                range,
                ..CompletionCandidate::default()
            });
        }
    }
    let Some(def) = def else {
        candidates
            .sort_by(|a, b| (rank(a.kind), a.name.as_str()).cmp(&(rank(b.kind), b.name.as_str())));
        return candidates;
    };
    for ((owner, name), method) in &data.check.tables.assoc_functions {
        if *owner == def && seen.insert(name.to_string()) {
            candidates.push(CompletionCandidate {
                name: name.to_string(),
                kind: CompletionKind::Function,
                detail: method_detail(data, *method),
                range,
                ..CompletionCandidate::default()
            });
        }
    }
    for ((owner, name), method) in &data.check.tables.methods {
        if *owner == def
            && data.check.tables.static_methods.contains(method)
            && seen.insert(name.to_string())
        {
            candidates.push(CompletionCandidate {
                name: name.to_string(),
                kind: CompletionKind::Function,
                detail: method_detail(data, *method),
                range,
                ..CompletionCandidate::default()
            });
        }
    }
    if let Some(variants) = data.check.tables.enum_variants.get(&def) {
        for variant in variants {
            let Some(definition) = data.defs.try_get(*variant) else {
                continue;
            };
            let name = definition.name.to_string();
            if seen.insert(name.clone()) {
                let payload = data
                    .check
                    .tables
                    .variant_tys
                    .get(variant)
                    .map(|types| {
                        types
                            .iter()
                            .map(|ty| crate::typetext::type_text(data, *ty))
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
                    .unwrap_or_default();
                candidates.push(CompletionCandidate {
                    name,
                    kind: CompletionKind::EnumMember,
                    detail: (!payload.is_empty()).then(|| format!("({payload})")),
                    range,
                    ..CompletionCandidate::default()
                });
            }
        }
    }
    candidates
        .sort_by(|a, b| (rank(a.kind), a.name.as_str()).cmp(&(rank(b.kind), b.name.as_str())));
    candidates
}

/// `@` followed by an identifier prefix offers the known declaration attributes.
/// True when the cursor is in a type position: after `:` or `->`, in an
/// unclosed generic argument list, or after `where`/`when`/`is`.
fn is_type_position(context: &str, byte: u32) -> bool {
    let before = &context[..byte as usize];
    let trimmed = before.trim_end();
    if trimmed.ends_with("->") || trimmed.ends_with(':') {
        return true;
    }
    if let Some(rest) = trimmed.strip_suffix('<') {
        return rest.trim_end().chars().last().is_some_and(|ch| {
            ch.is_ascii_alphanumeric() || matches!(ch, '_' | '>' | ']' | ')' | '.')
        });
    }
    if trimmed.ends_with(',')
        && trimmed
            .rfind('<')
            .is_some_and(|lt| trimmed.rfind('>').is_none_or(|gt| gt < lt))
    {
        return true;
    }
    let word = word_start(context, byte);
    let before_word = context[..word as usize].trim_end();
    if before_word.ends_with("where")
        || before_word.ends_with("when")
        || before_word.ends_with("is")
    {
        return true;
    }
    if let Some(rest) = before_word.strip_suffix('<') {
        if rest.chars().last().is_some_and(|ch| {
            ch.is_ascii_alphanumeric() || matches!(ch, '_' | '>' | ']' | ')' | '.')
        }) {
            return true;
        }
    }
    before_word.ends_with(',')
        && before_word
            .rfind('<')
            .is_some_and(|lt| before_word.rfind('>').is_none_or(|gt| gt < lt))
}

fn is_type_kind(kind: CompletionKind) -> bool {
    matches!(
        kind,
        CompletionKind::Struct
            | CompletionKind::Class
            | CompletionKind::Interface
            | CompletionKind::Enum
            | CompletionKind::Type
            | CompletionKind::TypeAlias
            | CompletionKind::TypeParameter
            | CompletionKind::Module
    )
}

/// The identifier before the current word, for a modifier context.
fn previous_word(context: &str, word_start: u32) -> Option<&str> {
    let before = context[..word_start as usize].trim_end();
    let start = before
        .char_indices()
        .rev()
        .find(|(_, ch)| !(ch.is_ascii_alphanumeric() || *ch == '_'))
        .map(|(index, ch)| index + ch.len_utf8())
        .unwrap_or(0);
    let word = &before[start..];
    (!word.is_empty()).then_some(word)
}

/// Contextual keywords after a declaration introducer (`let`, `for`, ...).
fn modifier_candidates(
    context: &str,
    word_start: u32,
    byte: u32,
    range: (u32, u32),
) -> Vec<CompletionCandidate> {
    let Some(word) = previous_word(context, word_start) else {
        return Vec::new();
    };
    let keywords: &[&str] = match word {
        "let" | "for" => &["read", "write", "move"],
        "virtual" | "override" | "async" | "meta" | "trusted" => &["function"],
        "static" => &["let", "function"],
        _ => &[],
    };
    let prefix = &context[word_start as usize..byte as usize];
    if !prefix.is_empty() && !keywords.iter().any(|keyword| keyword.starts_with(prefix)) {
        return Vec::new();
    }
    keywords
        .iter()
        .map(|keyword| CompletionCandidate {
            name: (*keyword).to_string(),
            kind: CompletionKind::Keyword,
            detail: None,
            range,
            ..CompletionCandidate::default()
        })
        .collect()
}

/// Two small top-level snippets; the protocol sends them as `InsertTextFormat::Snippet`.
fn snippet_candidates(range: (u32, u32)) -> Vec<CompletionCandidate> {
    [
        ("main", "function main(): void {\n    $0\n}"),
        ("test", "@test\nfunction ${1:name}(): void {\n    $0\n}"),
    ]
    .into_iter()
    .map(|(name, body)| CompletionCandidate {
        name: name.to_string(),
        kind: CompletionKind::Snippet,
        detail: Some("snippet".to_string()),
        range,
        insert_text: Some(body.to_string()),
        ..CompletionCandidate::default()
    })
    .collect()
}

/// Values inside `@repr(...)` and the named `major` argument of `@abi(...)`.
fn attribute_argument_candidates(
    data: &FrontendData,
    context: &str,
    byte: u32,
) -> Option<Vec<CompletionCandidate>> {
    let at = context[..byte as usize].rfind('@')? as u32;
    let after = &context[at as usize + 1..byte as usize];
    let name_len = after
        .chars()
        .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
        .count();
    if name_len == 0 {
        return None;
    }
    let name = &after[..name_len];
    let rest = &after[name_len..];
    let open = rest.find('(')?;
    if rest[open..].contains(')') {
        return None;
    }
    let args_start = at as usize + 1 + name_len + open + 1;
    let args = &context[args_start..byte as usize];
    let current_start = args.rfind(',').map(|index| index + 1).unwrap_or(0);
    let current = args[current_start..].trim_start();
    if current.contains('"') {
        return Some(Vec::new());
    }
    let leading = args[current_start..].len() - current.len();
    let start = (args_start + current_start + leading) as u32;
    let prefix = &context[start as usize..byte as usize];
    if prefix.chars().any(char::is_whitespace) {
        return Some(Vec::new());
    }
    if name == "abi" && current_start == 0 {
        let family = data
            .package_graph
            .get(data.package_graph.root())
            .metadata
            .name
            .to_string();
        return Some(vec![CompletionCandidate {
            name: format!("\"{family}\""),
            kind: CompletionKind::Constant,
            detail: Some("package family".to_string()),
            range: (start, byte),
            ..CompletionCandidate::default()
        }]);
    }
    let values: &[&str] = match name {
        "repr" => &[
            "C",
            "packed",
            "column_major",
            "row_major",
            "public",
            "i8",
            "i16",
            "i32",
            "i64",
            "u8",
            "u16",
            "u32",
            "u64",
        ],
        "abi" if current_start > 0 => &["major"],
        "experimental_opt" => &["dynamic_loop", "owner_return_slots"],
        _ => return Some(Vec::new()),
    };
    let used: HashSet<&str> = args[..current_start]
        .split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .collect();
    let mut candidates: Vec<CompletionCandidate> = values
        .iter()
        .filter(|value| value.starts_with(prefix) && !used.contains(**value))
        .map(|value| CompletionCandidate {
            name: (*value).to_string(),
            kind: if name == "abi" {
                CompletionKind::Property
            } else {
                CompletionKind::Constant
            },
            detail: Some(if name == "abi" {
                "named argument".to_string()
            } else {
                format!("@{name} value")
            }),
            range: (start, byte),
            insert_text: (name == "abi" && *value == "major").then(|| "major = ".to_string()),
            ..CompletionCandidate::default()
        })
        .collect();
    candidates.sort_by(|left, right| left.name.cmp(&right.name));
    Some(candidates)
}

fn attribute_candidates(
    context: &str,
    word_start: u32,
    range: (u32, u32),
) -> Option<Vec<CompletionCandidate>> {
    let at = word_start.checked_sub(1)? as usize;
    if context.as_bytes().get(at) != Some(&b'@') {
        return None;
    }
    if at > 0 {
        let before = context.as_bytes()[at - 1];
        let allowed =
            before.is_ascii_whitespace() || matches!(before, b';' | b'{' | b'}' | b'(' | b',');
        if !allowed {
            return None;
        }
    }
    Some(
        crate::members::ATTRIBUTES
            .iter()
            .map(|attribute| CompletionCandidate {
                name: attribute.name.to_string(),
                kind: CompletionKind::Attribute,
                detail: Some(attribute.arguments.to_string()),
                range,
                ..CompletionCandidate::default()
            })
            .collect(),
    )
}

/// Completion for an `import` statement's module path. It offers the
/// standard-library modules and the modules the compilation already loaded;
/// a path prefix filters the full paths. The replacement range is the whole
/// path after `import`, so inserting a candidate does not duplicate a prefix.
fn import_candidates(
    data: &FrontendData,
    context: &str,
    byte: u32,
) -> Option<Vec<CompletionCandidate>> {
    let before = &context[..byte as usize];
    let line_start = before.rfind('\n').map(|index| index + 1).unwrap_or(0);
    let line = &before[line_start..];
    let trimmed = line.trim_start();
    if trimmed.starts_with("//") || trimmed.starts_with("/*") {
        return None;
    }
    let mut rest = trimmed;
    if let Some(inner) = rest.strip_prefix("export ") {
        rest = inner;
    }
    if let Some(inner) = rest.strip_prefix("internal ") {
        rest = inner;
    }
    let after_import = rest.strip_prefix("import")?;
    if !after_import.starts_with(char::is_whitespace) {
        return None;
    }
    let after_import_trimmed = after_import.trim_start();
    if after_import_trimmed.starts_with("c ") || after_import_trimmed.starts_with("c\"") {
        return None;
    }
    let leading = after_import.len() - after_import_trimmed.len();
    let path_start =
        line_start + (line.len() - trimmed.len()) + (trimmed.len() - rest.len()) + 6 + leading;
    let prefix = &context[path_start..byte as usize];
    if prefix.contains(';') || prefix.contains('"') || prefix.contains('}') {
        return None;
    }
    // `import a.b.{X, Y as Z}`: the entries after the brace are declaration
    // names, not module paths.
    if let Some(brace) = prefix.find('{') {
        return Some(group_import_candidates(
            data,
            &prefix[..brace],
            &prefix[brace + 1..],
            path_start + brace + 1,
            byte,
        ));
    }
    // `import a.b as |` / `import a.b.Name as |`: the alias is a new local
    // name. Suggest the imported item's last segment (or nothing for a typed
    // prefix that does not match it) instead of falling back to every name.
    if let Some((imported, alias_prefix, alias_start)) = alias_position(prefix) {
        let name = imported.rsplit('.').next().unwrap_or("");
        if name.is_empty() || !name.starts_with(alias_prefix) {
            return Some(Vec::new());
        }
        return Some(vec![CompletionCandidate {
            name: name.to_string(),
            kind: CompletionKind::Module,
            detail: Some("alias".to_string()),
            range: (path_start as u32 + alias_start, byte),
            ..CompletionCandidate::default()
        }]);
    }
    if prefix.chars().any(char::is_whitespace) {
        return Some(Vec::new());
    }
    let mut paths: Vec<String> = crate::members::STDLIB_MODULES
        .iter()
        .map(|path| (*path).to_string())
        .collect();
    if let Some(graph) = &data.module_graph {
        for module in &graph.modules {
            let path = module
                .path
                .segments()
                .iter()
                .map(|segment| segment.as_ref())
                .collect::<Vec<_>>()
                .join(".");
            paths.push(path);
        }
    }
    paths.extend(package_module_paths(data));
    paths.sort();
    paths.dedup();
    let mut candidates: Vec<CompletionCandidate> = paths
        .into_iter()
        .filter(|path| path.starts_with(prefix))
        .map(|path| CompletionCandidate {
            detail: Some(module_hint(&path).to_string()),
            name: path,
            kind: CompletionKind::Module,
            range: (path_start as u32, byte),
            ..CompletionCandidate::default()
        })
        .collect();
    // `import alloc.array.` (or `...Arr`) names a declaration of the module
    // before the last dot, not another module path. The replacement range is
    // only the segment after that dot, so the candidate label is `Array` and
    // selecting it completes the path instead of replacing it.
    if let Some((module, segment)) = prefix.rsplit_once('.') {
        if !module.is_empty() {
            let segment_start = path_start + prefix.len() - segment.len();
            for (name, kind) in module_exports(data, module) {
                if !name.starts_with(segment) || !visible_export(module, &name, segment) {
                    continue;
                }
                candidates.push(CompletionCandidate {
                    detail: Some(export_hint(module, &name).to_string()),
                    name,
                    kind,
                    range: (segment_start as u32, byte),
                    ..CompletionCandidate::default()
                });
            }
        }
    }
    sort_module_candidates(
        &mut candidates,
        prefix.rsplit_once('.').map_or("", |(path, _)| path),
    );
    candidates.dedup_by(|left, right| left.name == right.name && left.range == right.range);
    Some(candidates)
}

/// The alias prefix of an import (`m as |`, `m.X as |`): the imported path,
/// the alias text after `as` and the alias start relative to `prefix`.
fn alias_position(prefix: &str) -> Option<(&str, &str, u32)> {
    let at = prefix.rfind(" as")?;
    let after = &prefix[at + 3..];
    if !after.starts_with(char::is_whitespace) {
        return None;
    }
    let trimmed = after.trim_start();
    let leading = after.len() - trimmed.len();
    Some((prefix[..at].trim_end(), trimmed, (at + 3 + leading) as u32))
}

/// Exported declarations for a group import entry. `entries_start` is the byte
/// after `{`; `entries` is everything typed after it (the current entry is the
/// text after the last comma).
fn group_import_candidates(
    data: &FrontendData,
    module_part: &str,
    entries: &str,
    entries_start: usize,
    byte: u32,
) -> Vec<CompletionCandidate> {
    let module = module_part.trim().trim_end_matches('.');
    if module.is_empty() {
        return Vec::new();
    }
    let current_start = entries.rfind(',').map(|index| index + 1).unwrap_or(0);
    let current_raw = &entries[current_start..];
    let leading = current_raw.len() - current_raw.trim_start().len();
    let current = current_raw.trim_start();
    let entry_start = entries_start + current_start + leading;
    if let Some((imported, alias_prefix, alias_start)) = alias_position(current) {
        let name = imported.rsplit('.').next().unwrap_or("");
        if name.is_empty() || !name.starts_with(alias_prefix) {
            return Vec::new();
        }
        return vec![CompletionCandidate {
            name: name.to_string(),
            kind: CompletionKind::Module,
            detail: Some("alias".to_string()),
            range: ((entry_start + alias_start as usize) as u32, byte),
            ..CompletionCandidate::default()
        }];
    }
    let name_prefix = current.trim();
    if name_prefix.chars().any(char::is_whitespace) {
        return Vec::new();
    }
    let used: HashSet<&str> = entries[..current_start]
        .split(',')
        .filter_map(|entry| entry.split_whitespace().next())
        .collect();
    module_exports(data, module)
        .into_iter()
        .filter(|(name, _)| {
            name.starts_with(name_prefix)
                && !used.contains(name.as_str())
                && visible_export(module, name, name_prefix)
        })
        .map(|(name, kind)| CompletionCandidate {
            detail: Some(export_hint(module, &name).to_string()),
            name,
            kind,
            range: (entry_start as u32, byte),
            ..CompletionCandidate::default()
        })
        .collect()
}

/// The declarations a module publishes, for the named-import position.
///
/// A loaded module answers from its `ExportMap`, which is exact. A module the
/// compilation has not reached yet (or a standard-library module) is parsed on
/// demand; completion only needs its exported declaration names and kinds, not
/// a resolved instance. A module file is looked up under each package's `src`.
fn module_exports(data: &FrontendData, module: &str) -> Vec<(String, CompletionKind)> {
    let path = ModulePath::new(module.split('.').map(sym));
    if let Some(graph) = &data.module_graph {
        if let Some(id) = graph.module_for(&path) {
            let mut exports: Vec<(String, CompletionKind)> = graph
                .get(id)
                .exports
                .iter()
                .filter_map(|(name, definition)| {
                    let entry = data.defs.try_get(definition)?;
                    if matches!(
                        entry.kind,
                        DefKind::Field
                            | DefKind::Method
                            | DefKind::Variant
                            | DefKind::Local
                            | DefKind::Param
                    ) {
                        return None;
                    }
                    Some((name.to_string(), kind_of(entry.kind)))
                })
                .collect();
            exports.sort_by(|left, right| {
                (rank(left.1), left.0.as_str()).cmp(&(rank(right.1), right.0.as_str()))
            });
            exports.dedup_by(|left, right| left.0 == right.0);
            return exports;
        }
    }
    if let Some(text) = resolve::stdlib::source(&path) {
        return stdlib_exports(module, text);
    }
    if let Some(file) = package_module_file(data, module) {
        if let Ok(text) = std::fs::read_to_string(file) {
            return parsed_module_exports(&text);
        }
    }
    Vec::new()
}

/// The generated math library exports each concrete function as well as
/// its overload group. Derive membership from declarations, not name suffixes.
#[derive(Default)]
struct MathCatalog {
    exports: Vec<(String, CompletionKind)>,
    groups: HashMap<String, String>,
}

fn math_catalog() -> &'static MathCatalog {
    static CATALOG: OnceLock<MathCatalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut catalog = MathCatalog::default();
        let items = parse_export_items(&resolve::stdlib::STD_MATH);
        for item in &items {
            if let Item::Overload(group) = item.unexport() {
                for (member, _) in &group.members {
                    catalog
                        .groups
                        .insert(member.to_string(), group.name.to_string());
                }
            }
        }
        catalog.exports = item_exports(&items);
        for &name in resolve::prelude::MATH_EXPORTS {
            catalog
                .exports
                .push((name.into(), CompletionKind::Function));
        }
        catalog
    })
}

fn stdlib_exports(module: &str, text: &str) -> Vec<(String, CompletionKind)> {
    if module == "std.math" {
        return math_catalog().exports.clone();
    }
    // Library internals are not candidates for auto-import.
    let mut items = parse_export_items(text);
    items.retain(|item| matches!(item, Item::Export(_) | Item::ItemWhen(_) | Item::Import(_)));
    item_exports(&items)
}

// Rank the task entry points ahead of protocol primitives. Keep other
// modules and user-defined names in the usual kind/name order.
fn sort_module_candidates(items: &mut [CompletionCandidate], module: &str) {
    let key = |candidate: &CompletionCandidate| {
        let priority = match (module, candidate.name.as_str()) {
            (_, "std.stdio" | "std.net.http" | "std.net.http.tls")
            | ("std.net.http" | "std.http", "Client")
            | ("std.net.http.tls", "ClientTls" | "ClientSecurity")
            | ("std.stdio", "StdioAuthority")
            | ("std.csv", "decoder")
            | ("std.sync", "Channel") => 0,
            (_, "std.io" | "std.http") | ("std.csv", "limited_decoder") => 2,
            _ => 1,
        };
        (priority, rank(candidate.kind))
    };
    items.sort_by(|a, b| key(a).cmp(&key(b)).then_with(|| a.name.cmp(&b.name)));
}

fn module_hint(path: &str) -> &'static str {
    match path {
        "std.io" => "Reserved. Use std.stdio for stdin, stdout and stderr",
        "std.stdio" => "Standard streams via ctx.stdio",
        "std.http" => "Compatibility import for std.net.http",
        "std.net.http" => "HTTP requests via Client.builder(ctx.net)",
        "std.net.http.tls" => "HTTPS via ClientTls.configure and the ClientSecurity extension",
        _ => "module",
    }
}

fn export_hint(module: &str, name: &str) -> &'static str {
    match (module, name) {
        ("std.net.http" | "std.http", "Client") => {
            "Client.builder(ctx.net).build() for pooling, Client.new(ctx.net) for explicit control"
        }
        ("std.net.http.tls", "ClientSecurity") => {
            "Import to enable .tls(settings) on ClientBuilder"
        }
        ("std.net.http.tls", "ClientTls") => "ClientTls.configure(roots, verification_time)",
        ("std.stdio", "StdioAuthority") => "Access stdin(), stdout() and stderr() via ctx.stdio",
        ("std.csv", "decoder") => "decoder<T>(options) accepts optional record limits",
        ("std.csv", "limited_decoder") => "Also available as decoder<T>(limited_options)",
        ("std.sync", "Channel") => "Use send_or_closed and receive_or_closed when closure is possible",
        _ => "exported",
    }
}

fn visible_export(module: &str, name: &str, prefix: &str) -> bool {
    if module != "std.math" {
        return true;
    }
    match math_catalog().groups.get(name) {
        None => true,
        Some(group) => prefix.len() > group.len() && name.starts_with(prefix),
    }
}

/// The exports a module source declares, without resolving the module.
///
/// `export` wrappers and `export import` re-exports count; `internal` and plain
/// module-local declarations do not. Item-level `when`/`for type` bodies are
/// scanned conservatively: completion may offer a name whose target-specific
/// arm is not selected, and the compiler still decides.
fn parsed_module_exports(text: &str) -> Vec<(String, CompletionKind)> {
    item_exports(&parse_export_items(text))
}

fn parse_export_items(text: &str) -> Vec<Item> {
    let mut sources = SourceMap::new();
    let src = sources.add("<import-completion>", text.to_string());
    let parsed = parser::parse_with(
        &sources,
        src,
        parser::ParseFeatures {
            partial_moves: true,
        },
    );
    if !parsed.errors.is_empty() {
        return Vec::new();
    }
    parsed.ast.items
}

fn item_exports(items: &[Item]) -> Vec<(String, CompletionKind)> {
    let mut exports = Vec::new();
    for item in items {
        collect_exported_item(item, &mut exports);
    }
    exports.sort_by(|left, right| {
        (rank(left.1), left.0.as_str()).cmp(&(rank(right.1), right.0.as_str()))
    });
    exports.dedup_by(|left, right| left.0 == right.0);
    exports
}

fn collect_exported_item(item: &Item, exports: &mut Vec<(String, CompletionKind)>) {
    match item {
        Item::Export(decl) => match &*decl.item {
            Item::Extend(ext) => {
                if let Some(name) = &ext.name {
                    exports.push((name.to_string(), CompletionKind::Module));
                }
            }
            item => collect_exported_item(item, exports),
        },
        Item::Internal(_) => {}
        Item::Struct(decl) => exports.push((decl.name.to_string(), CompletionKind::Struct)),
        Item::Class(decl) => exports.push((decl.name.to_string(), CompletionKind::Class)),
        Item::Interface(decl) => exports.push((decl.name.to_string(), CompletionKind::Interface)),
        Item::Enum(decl) => exports.push((decl.name.to_string(), CompletionKind::Enum)),
        Item::Distinct(decl) => exports.push((decl.name.to_string(), CompletionKind::Type)),
        Item::TypeAlias(decl) => exports.push((decl.name.to_string(), CompletionKind::TypeAlias)),
        Item::TypePredicate(decl) => exports.push((decl.name.to_string(), CompletionKind::Type)),
        Item::Fn(decl) => exports.push((decl.name.to_string(), CompletionKind::Function)),
        Item::Overload(decl) => exports.push((decl.name.to_string(), CompletionKind::Function)),
        Item::Const(decl) => exports.push((decl.name.to_string(), CompletionKind::Constant)),
        Item::Global(decl) => exports.push((decl.name.to_string(), CompletionKind::Variable)),
        Item::Import(decl) if decl.exported => {
            if let Some(name) = decl.path.last() {
                exports.push((name.to_string(), CompletionKind::Type));
            }
        }
        Item::ItemWhen(decl) => {
            for (_, items, _) in &decl.arms {
                for item in items {
                    collect_exported_item(item, exports);
                }
            }
            if let Some((items, _)) = &decl.else_items {
                for item in items {
                    collect_exported_item(item, exports);
                }
            }
        }
        Item::ForType(decl) => {
            for item in &decl.body {
                collect_exported_item(item, exports);
            }
        }
        _ => {}
    }
}

fn package_module_file(data: &FrontendData, module: &str) -> Option<std::path::PathBuf> {
    let mut relative = std::path::PathBuf::new();
    for segment in module.split('.') {
        relative.push(segment);
    }
    relative.set_extension("tn");
    for package in data.package_graph.iter() {
        if package.manifest.is_none() {
            continue;
        }
        let path = package.root.join("src").join(&relative);
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

/// The `.tn` files under a real package's `src` directory, as module paths.
/// The compilation only loads modules reached by imports or qualified paths;
/// import completion still offers every source module of the root package.
fn package_module_paths(data: &FrontendData) -> Vec<String> {
    let mut paths = Vec::new();
    for package in data.package_graph.iter() {
        if package.manifest.is_none() {
            continue;
        }
        let root = package.root.join("src");
        collect_module_files(&root, &root, &mut paths);
    }
    paths
}

fn collect_module_files(
    root: &std::path::Path,
    directory: &std::path::Path,
    out: &mut Vec<String>,
) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            if name != "target" && !name.starts_with('.') {
                collect_module_files(root, &path, out);
            }
        } else if path.extension().and_then(|extension| extension.to_str()) == Some("tn") {
            let Ok(relative) = path.strip_prefix(root) else {
                continue;
            };
            let mut segments: Vec<String> = relative
                .components()
                .filter_map(|component| component.as_os_str().to_str())
                .map(str::to_string)
                .collect();
            let Some(last) = segments.last_mut() else {
                continue;
            };
            let Some(stem) = last.strip_suffix(".tn") else {
                continue;
            };
            *last = stem.to_string();
            out.push(segments.join("."));
        }
    }
}

/// A type-pack access wrapper is erased before the member lookup; it qualifies
/// how the value is borrowed, not which members it has.
fn unpacked_type(cx: &ty::TyCtx, ty: TyId) -> TyId {
    let mut current = cx.resolve(ty);
    loop {
        match cx.kind(current).clone() {
            TyKind::PackElement(inner, _) => current = cx.resolve(inner),
            _ => return current,
        }
    }
}

/// Inherent and `implements` methods and the active extensions of each class in
/// the base chain, then the extensions of a directly implemented interface,
/// then the unoverridden interface defaults.
fn collect_nominal_methods(
    data: &FrontendData,
    src: SourceId,
    def: DefId,
    range: (u32, u32),
    seen: &mut HashSet<String>,
    out: &mut Vec<CompletionCandidate>,
) {
    let mut current = Some(def);
    while let Some(class) = current {
        for ((owner, _name), method) in &data.check.tables.methods {
            if *owner == class && !data.check.tables.method_extension.contains_key(method) {
                push_method(data, *method, range, seen, out);
            }
        }
        collect_extension_methods(data, src, class, range, seen, out);
        current = data.check.tables.class_base.get(&class).copied();
    }
    if let Some(interfaces) = data.check.tables.impls.get(&def) {
        let mut visited = HashSet::new();
        for (iface, _) in interfaces {
            for candidate in ty::interface_closure(&data.check.tables, *iface) {
                if visited.insert(candidate) {
                    collect_extension_methods(data, src, candidate, range, seen, out);
                }
            }
        }
    }
    collect_default_methods(data, def, range, seen, out);
}

/// An interface value's contract methods (own and super-interfaces) first, then
/// the active extensions declared on those interfaces; a contract method keeps
/// its precedence over a same-named extension, as at a call site.
fn collect_interface_methods(
    data: &FrontendData,
    src: SourceId,
    iface: DefId,
    range: (u32, u32),
    seen: &mut HashSet<String>,
    out: &mut Vec<CompletionCandidate>,
) {
    let closure = ty::interface_closure(&data.check.tables, iface);
    for candidate in &closure {
        if let Some(info) = data.check.tables.interfaces.get(candidate) {
            for method in &info.methods {
                push_method(data, method.def, range, seen, out);
            }
        }
    }
    for candidate in &closure {
        collect_extension_methods(data, src, *candidate, range, seen, out);
    }
}

/// A type parameter's contract methods: every bound and its transitive
/// super-interfaces. A bound receiver does not reach interface extensions.
fn collect_bound_methods(
    data: &FrontendData,
    param: DefId,
    range: (u32, u32),
    seen: &mut HashSet<String>,
    out: &mut Vec<CompletionCandidate>,
) {
    let Some(bounds) = data.check.tables.param_bounds.get(&param) else {
        return;
    };
    let mut visited = HashSet::new();
    for bound in bounds {
        for iface in ty::interface_closure(&data.check.tables, *bound) {
            if !visited.insert(iface) {
                continue;
            }
            if let Some(info) = data.check.tables.interfaces.get(&iface) {
                for method in &info.methods {
                    push_method(data, method.def, range, seen, out);
                }
            }
        }
    }
}

/// The default methods of the interfaces `def` implements, after every
/// same-named method or extension (the call-site precedence).
fn collect_default_methods(
    data: &FrontendData,
    def: DefId,
    range: (u32, u32),
    seen: &mut HashSet<String>,
    out: &mut Vec<CompletionCandidate>,
) {
    let Some(interfaces) = data.check.tables.impls.get(&def) else {
        return;
    };
    let mut visited = HashSet::new();
    for (iface, _) in interfaces {
        for candidate in ty::interface_closure(&data.check.tables, *iface) {
            if !visited.insert(candidate) {
                continue;
            }
            if let Some(info) = data.check.tables.interfaces.get(&candidate) {
                for method in &info.methods {
                    if method.has_default {
                        push_method(data, method.def, range, seen, out);
                    }
                }
            }
        }
    }
}

/// Extension methods whose receiver pattern is `def` and whose block is active
/// at `src` (the call-site rule of Phase 48 Section 5.6).
fn collect_extension_methods(
    data: &FrontendData,
    src: SourceId,
    def: DefId,
    range: (u32, u32),
    seen: &mut HashSet<String>,
    out: &mut Vec<CompletionCandidate>,
) {
    for ((target, _name), candidates) in &data.check.tables.extension_candidates {
        if *target != def {
            continue;
        }
        for method in candidates {
            if method_is_active(data, src, *method) {
                push_method(data, *method, range, seen, out);
            }
        }
    }
}

fn method_is_active(data: &FrontendData, src: SourceId, method: DefId) -> bool {
    if let Some(graph) = &data.module_graph {
        let handler = diag::Handler::new();
        let node = ast::NodeId(0);
        let span = Span::new(src, span::BytePos(0), span::BytePos(0));
        resolve::modules::check_extension_visibility(
            graph,
            &data.defs,
            &data.resolution,
            &[(node, method)],
            &HashMap::from([(node, span)]),
            &handler,
        );
        if handler.error_count() != 0 {
            return false;
        }
    }
    let Some(&extension) = data.check.tables.method_extension.get(&method) else {
        return true;
    };
    data.resolution.global_extensions.contains(&extension)
        || data
            .resolution
            .active_extensions
            .get(&src)
            .is_some_and(|active| active.contains(&extension))
}

fn push_method(
    data: &FrontendData,
    method: DefId,
    range: (u32, u32),
    seen: &mut HashSet<String>,
    out: &mut Vec<CompletionCandidate>,
) {
    if data.check.tables.static_methods.contains(&method)
        || (!data.check.tables.fn_sigs.contains_key(&method)
            && !data.check.tables.method_overloads.contains_key(&method))
    {
        return;
    }
    let Some(definition) = data.defs.try_get(method) else {
        return;
    };
    let name = definition.name.to_string();
    if !seen.insert(name.clone()) {
        return;
    }
    out.push(CompletionCandidate {
        name,
        kind: CompletionKind::Method,
        detail: method_detail(data, method),
        range,
        ..CompletionCandidate::default()
    });
}

fn receiver_method_defs(data: &FrontendData, receiver: TyId) -> Vec<DefId> {
    let kind = data.check.cx.kind(receiver);
    let mut owners = HashSet::new();
    match kind {
        TyKind::Struct(def, _)
        | TyKind::Class(def, _)
        | TyKind::Enum(def, _)
        | TyKind::Interface(def, _) => {
            owners.insert(*def);
        }
        TyKind::Param(param) => {
            owners.extend(
                data.check
                    .tables
                    .param_bounds
                    .get(param)
                    .into_iter()
                    .flatten()
                    .copied(),
            );
        }
        _ => {
            owners.extend(ty::builtin_type_def(&data.defs, kind));
        }
    }
    let mut pending: Vec<_> = owners.iter().copied().collect();
    while let Some(owner) = pending.pop() {
        let mut related = Vec::new();
        related.extend(data.check.tables.class_base.get(&owner).copied());
        if let Some(interfaces) = data.check.tables.impls.get(&owner) {
            related.extend(interfaces.iter().map(|(iface, _)| *iface));
        }
        related.extend(ty::interface_closure(&data.check.tables, owner));
        for related in related {
            if owners.insert(related) {
                pending.push(related);
            }
        }
    }
    let mut methods = HashSet::new();
    for ((owner, _), method) in &data.check.tables.methods {
        if owners.contains(owner) {
            methods.insert(*method);
        }
    }
    for ((owner, _), candidates) in &data.check.tables.extension_candidates {
        if owners.contains(owner) {
            methods.extend(candidates);
        }
    }
    for owner in owners {
        if let Some(info) = data.check.tables.interfaces.get(&owner) {
            methods.extend(info.methods.iter().map(|method| method.def));
        }
    }
    let mut methods: Vec<_> = methods.into_iter().collect();
    methods.sort();
    methods
}

/// `function(<name: type, ...>): <return>` with the receiver omitted. The
/// signature has already received the receiver instance's substitution.
fn method_detail(data: &FrontendData, method: DefId) -> Option<String> {
    if let Some(members) = data.check.tables.method_overloads.get(&method) {
        let signatures: Vec<_> = members
            .iter()
            .filter_map(|id| signature_detail(data, *id))
            .collect();
        return (!signatures.is_empty()).then(|| signatures.join(" | "));
    }
    signature_detail(data, method)
}

fn signature_detail(data: &FrontendData, method: DefId) -> Option<String> {
    let signature = data.check.tables.fn_sigs.get(&method)?;
    let parameter_defs = data.check.tables.fn_param_defs.get(&method);
    let mut parameters = Vec::new();
    let receiver_count = usize::from(!data.check.tables.static_methods.contains(&method));
    for (index, ty) in signature.params.iter().enumerate().skip(receiver_count) {
        let ty = crate::typetext::type_text(data, *ty);
        let name = parameter_defs
            .and_then(|defs| defs.get(index))
            .and_then(|def| data.defs.try_get(*def))
            .map(|definition| definition.name.to_string());
        parameters.push(match name {
            Some(name) => format!("{name}: {ty}"),
            None => ty,
        });
    }
    Some(format!(
        "function({}): {}",
        parameters.join(", "),
        crate::typetext::type_text(data, signature.ret)
    ))
}

/// The compiler-builtin methods of Section 5.14.1 are projected from
/// `crate::members`; this module keeps only the nominal tables.
fn word_start(text: &str, byte: u32) -> u32 {
    let bytes = text.as_bytes();
    let mut index = byte as usize;
    while index > 0 && (bytes[index - 1].is_ascii_alphanumeric() || bytes[index - 1] == b'_') {
        index -= 1;
    }
    index as u32
}

/// The dot byte when the cursor follows a single `.` (not `..` and not a
/// numeric literal).
fn member_dot(text: &str, word_start: u32) -> Option<u32> {
    let bytes = text.as_bytes();
    let mut index = word_start as usize;
    while index > 0 && bytes[index - 1].is_ascii_whitespace() {
        index -= 1;
    }
    if index == 0 || bytes[index - 1] != b'.' {
        return None;
    }
    if index >= 2 && bytes[index - 2] == b'.' {
        return None;
    }
    // A numeric literal receiver (`1.`) is not a member access. A type name may
    // end in digits (`i32.`), so test the whole token, not its last byte.
    let mut start = index - 1;
    while start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_') {
        start -= 1;
    }
    if start < index - 1
        && text[start..index - 1]
            .chars()
            .all(|ch| ch.is_ascii_digit() || ch == '_')
    {
        return None;
    }
    Some((index - 1) as u32)
}

fn previous_non_whitespace(text: &str, before: u32) -> Option<u32> {
    let bytes = text.as_bytes();
    let mut index = before as usize;
    while index > 0 && bytes[index - 1].is_ascii_whitespace() {
        index -= 1;
    }
    index.checked_sub(1).map(|index| index as u32)
}

fn line_start_is_whitespace(text: &str, word_start: u32) -> bool {
    let before = &text[..word_start as usize];
    let line = before.rsplit('\n').next().unwrap_or("");
    line.trim().is_empty()
}

fn rank(kind: CompletionKind) -> u8 {
    match kind {
        CompletionKind::Variable | CompletionKind::Parameter | CompletionKind::TypeParameter => 0,
        CompletionKind::Field | CompletionKind::Property => 1,
        CompletionKind::Function
        | CompletionKind::Method
        | CompletionKind::Struct
        | CompletionKind::Class
        | CompletionKind::Interface
        | CompletionKind::Enum
        | CompletionKind::EnumMember
        | CompletionKind::Constant
        | CompletionKind::Type
        | CompletionKind::TypeAlias => 2,
        CompletionKind::Module => 3,
        CompletionKind::Keyword | CompletionKind::Attribute => 4,
        CompletionKind::Snippet => 0,
    }
}

fn enclosing_scope(items: &[Item], src: SourceId, byte: u32) -> Enclosing {
    let mut enclosing = Enclosing::default();
    for item in items {
        visit_item_scope(item, src, byte, &mut enclosing);
    }
    enclosing
}

fn visit_item_scope(item: &Item, src: SourceId, byte: u32, enclosing: &mut Enclosing) {
    match item {
        Item::Export(decl) => visit_item_scope(&decl.item, src, byte, enclosing),
        Item::Internal(decl) => visit_item_scope(&decl.item, src, byte, enclosing),
        Item::ItemWhen(decl) => {
            for (_, items, _) in &decl.arms {
                for item in items {
                    visit_item_scope(item, src, byte, enclosing);
                }
            }
            if let Some((items, _)) = &decl.else_items {
                for item in items {
                    visit_item_scope(item, src, byte, enclosing);
                }
            }
        }
        Item::ForType(decl) => {
            for item in &decl.body {
                visit_item_scope(item, src, byte, enclosing);
            }
        }
        Item::Fn(decl) => consider(&mut enclosing.function, decl.span, src, byte),
        Item::Struct(decl) => {
            consider(&mut enclosing.owner, decl.span, src, byte);
            for method in &decl.methods {
                consider_method(method, src, byte, enclosing);
            }
        }
        Item::Class(decl) => {
            consider(&mut enclosing.owner, decl.span, src, byte);
            for member in &decl.members {
                if let ClassMember::Method(method) = member {
                    consider_method(method, src, byte, enclosing);
                }
            }
        }
        Item::Interface(decl) => {
            consider(&mut enclosing.owner, decl.span, src, byte);
            for method in &decl.methods {
                consider_method(method, src, byte, enclosing);
            }
        }
        Item::Extend(decl) => {
            consider(&mut enclosing.owner, decl.span, src, byte);
            for method in &decl.methods {
                consider_method(method, src, byte, enclosing);
            }
        }
        Item::Implements(decl) => {
            consider(&mut enclosing.owner, decl.span, src, byte);
            for method in &decl.methods {
                consider_method(method, src, byte, enclosing);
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

fn consider_method(method: &MethodDecl, src: SourceId, byte: u32, enclosing: &mut Enclosing) {
    if method.body.is_some() {
        consider(&mut enclosing.function, method.span, src, byte);
    }
}

fn consider(slot: &mut Option<Span>, span: Span, src: SourceId, byte: u32) {
    if span.src != src || span.lo.0 > byte || byte >= span.hi.0 {
        return;
    }
    if slot.is_none_or(|current| span.hi.0 - span.lo.0 < current.hi.0 - current.lo.0) {
        *slot = Some(span);
    }
}

fn contains(outer: Span, inner: Span) -> bool {
    inner.src == outer.src && outer.lo.0 <= inner.lo.0 && inner.hi.0 <= outer.hi.0
}

fn collect_type_aliases(
    items: &[Item],
    src: SourceId,
    text: &str,
    range: (u32, u32),
    out: &mut Vec<(CompletionCandidate, u32)>,
) {
    for item in items {
        match item {
            Item::Export(decl) => collect_type_aliases(
                std::slice::from_ref(decl.item.as_ref()),
                src,
                text,
                range,
                out,
            ),
            Item::Internal(decl) => collect_type_aliases(
                std::slice::from_ref(decl.item.as_ref()),
                src,
                text,
                range,
                out,
            ),
            Item::ItemWhen(decl) => {
                for (_, items, _) in &decl.arms {
                    collect_type_aliases(items, src, text, range, out);
                }
                if let Some((items, _)) = &decl.else_items {
                    collect_type_aliases(items, src, text, range, out);
                }
            }
            Item::ForType(decl) => collect_type_aliases(&decl.body, src, text, range, out),
            Item::TypeAlias(decl) if decl.span.src == src => {
                let detail = text
                    .get(decl.ty.span.lo.0 as usize..decl.ty.span.hi.0 as usize)
                    .map(str::to_string);
                out.push((
                    CompletionCandidate {
                        name: decl.name.to_string(),
                        kind: CompletionKind::TypeAlias,
                        detail,
                        range,
                        ..CompletionCandidate::default()
                    },
                    0,
                ));
            }
            _ => {}
        }
    }
}

fn import_kind(data: &FrontendData, import: &resolve::ImportBinding) -> CompletionKind {
    let target_name = import
        .path
        .last()
        .map(|name| name.as_ref())
        .unwrap_or_default();
    let wanted = import
        .path
        .iter()
        .map(|name| name.as_ref())
        .collect::<Vec<_>>()
        .join("::");
    let mut fallback = None;
    let mut matches = 0;
    for definition in data.defs.iter() {
        if definition.name.as_ref() != target_name {
            continue;
        }
        if matches!(
            definition.kind,
            DefKind::Local
                | DefKind::Param
                | DefKind::Static
                | DefKind::Field
                | DefKind::Method
                | DefKind::Variant
                | DefKind::GenericParam
        ) {
            continue;
        }
        if let Some(qualified) = data.resolution.def_qualified.get(&definition.id) {
            if qualified.ends_with(&wanted) {
                return kind_of(definition.kind);
            }
        }
        matches += 1;
        fallback = Some(kind_of(definition.kind));
    }
    if matches == 1 {
        fallback.unwrap_or(CompletionKind::Module)
    } else {
        CompletionKind::Module
    }
}

fn kind_of(kind: DefKind) -> CompletionKind {
    match kind {
        DefKind::Struct => CompletionKind::Struct,
        DefKind::Class => CompletionKind::Class,
        DefKind::Interface => CompletionKind::Interface,
        DefKind::Enum | DefKind::BuiltinVariant => CompletionKind::Enum,
        DefKind::Distinct | DefKind::BuiltinType | DefKind::Predicate => CompletionKind::Type,
        DefKind::Fn | DefKind::BuiltinFn | DefKind::OverloadGroup => CompletionKind::Function,
        DefKind::Method => CompletionKind::Method,
        DefKind::Field => CompletionKind::Field,
        DefKind::Param => CompletionKind::Parameter,
        DefKind::Local | DefKind::Static | DefKind::Global => CompletionKind::Variable,
        DefKind::Const | DefKind::BuildInput => CompletionKind::Constant,
        DefKind::Variant => CompletionKind::Enum,
        DefKind::GenericParam => CompletionKind::TypeParameter,
        DefKind::Extension => CompletionKind::Module,
    }
}

pub(crate) fn local_types_by_def(data: &FrontendData, src: SourceId) -> HashMap<DefId, TyId> {
    let mut types = HashMap::new();
    for item in &data.flat_ast.items {
        if item.span().src == src {
            collect_item_local_types(item, data, &mut types);
        }
    }
    types
}

fn collect_item_local_types(item: &Item, data: &FrontendData, types: &mut HashMap<DefId, TyId>) {
    match item {
        Item::Export(decl) => collect_item_local_types(&decl.item, data, types),
        Item::Internal(decl) => collect_item_local_types(&decl.item, data, types),
        Item::ItemWhen(decl) => {
            for (_, items, _) in &decl.arms {
                for item in items {
                    collect_item_local_types(item, data, types);
                }
            }
            if let Some((items, _)) = &decl.else_items {
                for item in items {
                    collect_item_local_types(item, data, types);
                }
            }
        }
        Item::ForType(decl) => {
            for item in &decl.body {
                collect_item_local_types(item, data, types);
            }
        }
        Item::Fn(decl) => collect_block_local_types(&decl.body, data, types),
        Item::Struct(decl) => {
            for method in &decl.methods {
                collect_method_local_types(method, data, types);
            }
        }
        Item::Class(decl) => {
            for member in &decl.members {
                if let ClassMember::Method(method) = member {
                    collect_method_local_types(method, data, types);
                }
            }
        }
        Item::Interface(decl) => {
            for method in &decl.methods {
                collect_method_local_types(method, data, types);
            }
        }
        Item::Extend(decl) => {
            for method in &decl.methods {
                collect_method_local_types(method, data, types);
            }
        }
        Item::Implements(decl) => {
            for method in &decl.methods {
                collect_method_local_types(method, data, types);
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

fn collect_method_local_types(
    method: &MethodDecl,
    data: &FrontendData,
    types: &mut HashMap<DefId, TyId>,
) {
    if let Some(body) = &method.body {
        collect_block_local_types(body, data, types);
    }
}

fn collect_block_local_types(block: &Block, data: &FrontendData, types: &mut HashMap<DefId, TyId>) {
    for stmt in &block.stmts {
        collect_stmt_local_types(stmt, data, types);
    }
}

fn collect_stmt_local_types(stmt: &Stmt, data: &FrontendData, types: &mut HashMap<DefId, TyId>) {
    if matches!(&stmt.kind, StmtKind::Let { .. }) {
        if let Some(definition) = data.resolution.def_of(stmt.id) {
            if let Some(ty) = data.check.types.get(&stmt.id) {
                types.insert(definition, *ty);
            }
        }
    }
    if let StmtKind::Item(item) = &stmt.kind {
        collect_item_local_types(item, data, types);
    }
    for child in ast::visit::walk_stmt(stmt) {
        collect_stmt_local_types(child, data, types);
    }
}
