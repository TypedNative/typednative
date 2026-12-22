//! Semantic tokens: lexer spans colored by resolved definitions (LSP F2).
//!
//! Identifiers are classified only when the compiler recorded an exact span
//! (a declaration, a resolved use, a field access or an import binding); a name
//! with no recorded resolution is skipped rather than guessed from spelling.
//!
//! Phase 56 rev 35 adds the token modifiers (`declaration`, `readonly`,
//! `static`, `defaultLibrary`, `async`), the import-path segments and the
//! compiler-known members (native members, type properties and structural
//! handles), the type-alias uses and the compound-assignment operators. The
//! full, range and delta requests share one sorted, non-overlapping list.

use std::collections::{HashMap, HashSet};

use ast::Item;
use lexer::{Punct, TokenKind};
use resolve::DefKind;
use span::{SourceId, Span};

use crate::frontend::{Frontend, FrontendData};

/// The fixed token legend (Phase 56 section 5.12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SemanticKind {
    Namespace,
    Type,
    Class,
    Enum,
    Interface,
    Struct,
    TypeParameter,
    Parameter,
    Variable,
    Property,
    Function,
    Method,
    EnumMember,
    Keyword,
    Comment,
    String,
    Number,
    Operator,
    Decorator,
}

/// The fixed modifier legend (Phase 56 rev 35). The declaration order is the
/// bitset order the protocol layer advertises.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SemanticModifier {
    Declaration,
    Readonly,
    Static,
    DefaultLibrary,
    Async,
}

impl SemanticModifier {
    /// The modifier's bit in [`SemanticToken::modifiers`].
    pub fn bit(self) -> u32 {
        1 << (self as u32)
    }

    /// The modifier names in legend order.
    pub const NAMES: [&'static str; 5] = [
        "declaration",
        "readonly",
        "static",
        "defaultLibrary",
        "async",
    ];
}

/// One semantic token. A token may cover several lines; the protocol layer
/// splits it per line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SemanticToken {
    pub span: Span,
    pub kind: SemanticKind,
    /// A bitset of [`SemanticModifier`] values.
    pub modifiers: u32,
}

const OPERATORS: &[&str] = &[
    "+", "-", "*", "/", "%", "=", "==", "!=", "<", "<=", ">", ">=", "&&", "||", "!", "&", "|", "^",
    "~", "?", "??", "->", "=>", "..", "..=", "...", "<<", ">>", "+=", "-=", "*=", "/=", "%=", "&=",
    "|=", "^=", "<<=", ">>=",
];

/// `(span) -> (kind, modifiers)` for every resolved name.
type Names = HashMap<(u32, u32), (SemanticKind, u32)>;

impl Frontend {
    /// The semantic tokens of `src`, sorted and non-overlapping.
    pub fn semantic_tokens(&self, src: SourceId) -> Vec<SemanticToken> {
        self.semantic_tokens_in(src, None)
    }

    /// The semantic tokens of `src` that intersect the byte range (Phase 56
    /// rev 35, `textDocument/semanticTokens/range`).
    pub fn semantic_tokens_in(
        &self,
        src: SourceId,
        range: Option<(u32, u32)>,
    ) -> Vec<SemanticToken> {
        let Some(data) = self.data.as_ref() else {
            return Vec::new();
        };
        let Some(file) = self.sources.try_file(src) else {
            return Vec::new();
        };
        let text = file.text();

        let mut names: Names = HashMap::new();
        let span_to_def = self.span_to_def(data, src);
        let readonly: HashSet<resolve::DefId> = crate::ast_walk::read_names(&data.flat_ast.items)
            .iter()
            .filter_map(|span| span_to_def.get(&(span.lo.0, span.hi.0)).copied())
            .collect();
        let context = UseContext {
            frontend: self,
            data,
            readonly: &readonly,
        };
        let asyncs: HashSet<(u32, u32)> = crate::ast_walk::async_names(&data.flat_ast.items)
            .iter()
            .map(|span| (span.lo.0, span.hi.0))
            .collect();

        for definition in data.defs.iter() {
            let span = definition.name_span;
            if span.src != src || span.is_empty() {
                continue;
            }
            let mut modifiers = SemanticModifier::Declaration.bit();
            if readonly.contains(&definition.id) {
                modifiers |= SemanticModifier::Readonly.bit();
            }
            if definition.kind == DefKind::Static {
                modifiers |= SemanticModifier::Static.bit();
            }
            if self.is_library_source(span.src) {
                modifiers |= SemanticModifier::DefaultLibrary.bit();
            }
            if asyncs.contains(&(span.lo.0, span.hi.0)) {
                modifiers |= SemanticModifier::Async.bit();
            }
            names.insert(
                (span.lo.0, span.hi.0),
                (kind_of(definition.kind), modifiers),
            );
        }
        for site in &data.resolution.uses {
            record_use(
                &mut names,
                &context,
                site.span.src,
                site.span,
                site.exact,
                site.def,
            );
        }
        for site in &data.check.field_accesses {
            record_use(
                &mut names,
                &context,
                site.span.src,
                site.span,
                site.exact,
                site.def,
            );
        }
        for import in &data.resolution.imports {
            let target = data
                .resolution
                .import_targets
                .get(&(import.span.src, import.local_name.clone()))
                .and_then(|def| data.defs.try_get(*def))
                .map(|definition| kind_of(definition.kind));
            let last = import.path_spans.len().saturating_sub(1);
            for (index, span) in import.path_spans.iter().enumerate() {
                if span.src != src || span.is_empty() {
                    continue;
                }
                let kind = if index == last && import.alias.is_none() {
                    target.unwrap_or(SemanticKind::Namespace)
                } else {
                    SemanticKind::Namespace
                };
                names.insert((span.lo.0, span.hi.0), (kind, 0));
            }
            let local = import.local_name_span;
            if local.src == src
                && !local.is_empty()
                && !import
                    .path_spans
                    .iter()
                    .any(|span| span.lo == local.lo && span.hi == local.hi)
            {
                let kind = if import.alias.is_some() {
                    SemanticKind::Namespace
                } else {
                    target.unwrap_or(SemanticKind::Namespace)
                };
                names.insert((local.lo.0, local.hi.0), (kind, 0));
            }
        }
        collect_type_alias_names(&data.flat_ast.items, src, &mut names);
        for ((source, _), spans) in &data.resolution.module_alias_uses {
            if *source != src {
                continue;
            }
            for span in spans {
                if !span.is_empty() {
                    names.insert((span.lo.0, span.hi.0), (SemanticKind::Namespace, 0));
                }
            }
        }
        for target in data.resolution.type_alias_uses.values() {
            if target.span.src == src && !target.span.is_empty() {
                names
                    .entry((target.span.lo.0, target.span.hi.0))
                    .or_insert((SemanticKind::Type, 0));
            }
        }
        for access in crate::ast_walk::members(&data.flat_ast.items) {
            if access.name_span.src != src || access.name_span.is_empty() {
                continue;
            }
            let key = (access.name_span.lo.0, access.name_span.hi.0);
            if names.contains_key(&key) {
                continue;
            }
            if let Some((kind, modifiers)) = self.classify_member(data, src, &access) {
                names.insert(key, (kind, modifiers));
            }
        }

        // The parser records each type argument list's `<...>` span; the
        // opening `<` and closing `>` are operator delimiters, and a nested
        // `>>` is split back into one token per closing delimiter (rev 43).
        let mut generic_delimiters: HashSet<u32> = HashSet::new();
        for ty in crate::ast_walk::type_refs(&data.flat_ast.items) {
            let ast::TypeRefKind::Path { segments } = &ty.kind else {
                continue;
            };
            for segment in segments {
                let Some(span) = segment.args_span else {
                    continue;
                };
                if span.src == src && span.hi.0 > span.lo.0 {
                    generic_delimiters.insert(span.lo.0);
                    generic_delimiters.insert(span.hi.0 - 1);
                }
            }
        }

        let lexed = lexer::lex(&self.sources, src);
        let mut tokens: Vec<SemanticToken> = Vec::new();
        for trivia in &lexed.trivia {
            tokens.push(SemanticToken {
                span: trivia.span,
                kind: SemanticKind::Comment,
                modifiers: 0,
            });
        }
        let mut decorated_at: Option<u32> = None;
        for token in &lexed.tokens {
            let span = token.span;
            let kind = match &token.kind {
                TokenKind::Keyword(_) => names
                    .get(&(span.lo.0, span.hi.0))
                    .map(|(kind, _)| *kind)
                    .or(Some(SemanticKind::Keyword)),
                TokenKind::IntLit { .. } | TokenKind::FloatLit(_) => Some(SemanticKind::Number),
                TokenKind::StrLit(_) | TokenKind::CharLit(_) => Some(SemanticKind::String),
                TokenKind::TemplateStart | TokenKind::TemplateText(_) | TokenKind::TemplateEnd => {
                    Some(SemanticKind::String)
                }
                TokenKind::TemplateExprStart | TokenKind::TemplateExprEnd => {
                    Some(SemanticKind::Operator)
                }
                TokenKind::Ident(_) => {
                    if decorated_at == Some(span.lo.0) {
                        Some(SemanticKind::Decorator)
                    } else {
                        names.get(&(span.lo.0, span.hi.0)).map(|(kind, _)| *kind)
                    }
                }
                TokenKind::Punct(punct) => {
                    if *punct == Punct::At {
                        Some(SemanticKind::Decorator)
                    } else if is_operator(&text[span.lo.0 as usize..span.hi.0 as usize]) {
                        Some(SemanticKind::Operator)
                    } else {
                        None
                    }
                }
                TokenKind::Eof | TokenKind::Invalid => None,
            };
            decorated_at = matches!(&token.kind, TokenKind::Punct(Punct::At)).then_some(span.hi.0);
            if let Some(kind) = kind {
                if !span.is_empty() {
                    let modifiers = names
                        .get(&(span.lo.0, span.hi.0))
                        .map(|(_, modifiers)| *modifiers)
                        .unwrap_or(0);
                    tokens.push(SemanticToken {
                        span,
                        kind,
                        modifiers,
                    });
                }
            }
        }

        tokens.sort_by_key(|token| (token.span.lo.0, token.span.hi.0));
        let mut result: Vec<SemanticToken> = Vec::with_capacity(tokens.len());
        let mut end = 0;
        for token in tokens {
            if token.span.lo.0 < end {
                continue;
            }
            if token.kind == SemanticKind::Operator
                && generic_delimiters.contains(&token.span.lo.0)
                && text[token.span.lo.0 as usize..token.span.hi.0 as usize]
                    .bytes()
                    .all(|byte| byte == b'>' || byte == b'<')
                && text[token.span.lo.0 as usize..token.span.hi.0 as usize]
                    .bytes()
                    .enumerate()
                    .all(|(index, _)| {
                        generic_delimiters.contains(&(token.span.lo.0 + index as u32))
                    })
            {
                for index in 0..(token.span.hi.0 - token.span.lo.0) {
                    let lo = token.span.lo.0 + index;
                    if let Some((range_lo, range_hi)) = range {
                        if lo < range_lo || lo >= range_hi {
                            continue;
                        }
                    }
                    result.push(SemanticToken {
                        span: Span::new(token.span.src, span::BytePos(lo), span::BytePos(lo + 1)),
                        kind: token.kind,
                        modifiers: token.modifiers,
                    });
                }
                end = token.span.hi.0;
                continue;
            }
            end = token.span.hi.0;
            if let Some((lo, hi)) = range {
                if token.span.hi.0 <= lo || token.span.lo.0 >= hi {
                    continue;
                }
            }
            result.push(token);
        }
        result
    }

    /// `(lo, hi) -> DefId` for the definitions declared in `src`.
    fn span_to_def(
        &self,
        data: &FrontendData,
        src: SourceId,
    ) -> HashMap<(u32, u32), resolve::DefId> {
        let mut map = HashMap::new();
        for definition in data.defs.iter() {
            let span = definition.name_span;
            if span.src == src && !span.is_empty() {
                map.insert((span.lo.0, span.hi.0), definition.id);
            }
        }
        map
    }

    /// True when `src` is an embedded or generated standard-library source.
    fn is_library_source(&self, src: SourceId) -> bool {
        self.sources
            .try_file(src)
            .map(|file| file.name().starts_with("<stdlib:"))
            .unwrap_or(false)
    }

    /// The kind of a compiler-known member access (native member, type
    /// property or structural-handle member), or `None` when the base is not a
    /// receiver the member table knows.
    fn classify_member(
        &self,
        data: &FrontendData,
        src: SourceId,
        access: &crate::ast_walk::MemberAccess<'_>,
    ) -> Option<(SemanticKind, u32)> {
        let name = access.name.as_ref();
        if let Some(def) = base_def(self, data, src, access.base) {
            if data.resolution.field_handles.contains(&def) {
                return Some(match name {
                    "Type" => (SemanticKind::Type, 0),
                    "has_attr" => (SemanticKind::Method, 0),
                    _ => (SemanticKind::Property, 0),
                });
            }
            if data.resolution.item_handles.contains(&def) {
                return Some(match name {
                    "Type" => (SemanticKind::Type, 0),
                    _ => (SemanticKind::Property, 0),
                });
            }
        }
        if let Some(def) = crate::members::type_receiver_def(data, self, src, access.base) {
            if let Some(member) = crate::members::type_member(data, Some(def), name) {
                return Some(match member.kind {
                    crate::members::MemberKind::Method => {
                        (SemanticKind::Function, SemanticModifier::Static.bit())
                    }
                    crate::members::MemberKind::Property => (SemanticKind::Property, 0),
                });
            }
        }
        if let Some(receiver) = crate::members::receiver_type(self, src, access.base) {
            if let Some(member) = crate::members::value_member(data, receiver, name) {
                return Some(match member.kind {
                    crate::members::MemberKind::Method => (SemanticKind::Method, 0),
                    crate::members::MemberKind::Property => (SemanticKind::Property, 0),
                });
            }
        }
        None
    }
}

/// The definition a member base names: the resolver's node mapping first, then
/// the identifier at the base's last byte.
fn base_def(
    frontend: &Frontend,
    data: &FrontendData,
    src: SourceId,
    base: &ast::Expr,
) -> Option<resolve::DefId> {
    if let Some(def) = data.resolution.node_def.get(&base.id) {
        return Some(*def);
    }
    let end = base.span.hi.0.checked_sub(1)?;
    frontend.def_at(src, end)
}

fn collect_type_alias_names(items: &[Item], src: SourceId, names: &mut Names) {
    for item in items {
        match item {
            Item::Export(decl) => {
                collect_type_alias_names(std::slice::from_ref(decl.item.as_ref()), src, names)
            }
            Item::Internal(decl) => {
                collect_type_alias_names(std::slice::from_ref(decl.item.as_ref()), src, names)
            }
            Item::ItemWhen(decl) => {
                for (_, items, _) in &decl.arms {
                    collect_type_alias_names(items, src, names);
                }
                if let Some((items, _)) = &decl.else_items {
                    collect_type_alias_names(items, src, names);
                }
            }
            Item::ForType(decl) => collect_type_alias_names(&decl.body, src, names),
            Item::TypeAlias(decl) if decl.span.src == src && !decl.name_span.is_empty() => {
                names.insert(
                    (decl.name_span.lo.0, decl.name_span.hi.0),
                    (SemanticKind::Type, SemanticModifier::Declaration.bit()),
                );
            }
            _ => {}
        }
    }
}

/// The state a use classification needs: the front end (for source names), the
/// checked data (for definitions) and the read bindings.
struct UseContext<'a> {
    frontend: &'a Frontend,
    data: &'a FrontendData,
    readonly: &'a HashSet<resolve::DefId>,
}

fn record_use(
    names: &mut Names,
    context: &UseContext<'_>,
    src: SourceId,
    span: Span,
    exact: bool,
    def: resolve::DefId,
) {
    if span.src != src || !exact || span.is_empty() {
        return;
    }
    if let Some(definition) = context.data.defs.try_get(def) {
        let mut modifiers = 0;
        if context.frontend.is_library_source(definition.name_span.src) {
            modifiers |= SemanticModifier::DefaultLibrary.bit();
        }
        if context.readonly.contains(&def) {
            modifiers |= SemanticModifier::Readonly.bit();
        }
        names
            .entry((span.lo.0, span.hi.0))
            .and_modify(|(_, bits)| *bits |= modifiers)
            .or_insert((kind_of(definition.kind), modifiers));
    }
}

fn is_operator(text: &str) -> bool {
    OPERATORS.contains(&text)
}

fn kind_of(kind: DefKind) -> SemanticKind {
    match kind {
        DefKind::Struct => SemanticKind::Struct,
        DefKind::Enum => SemanticKind::Enum,
        DefKind::Class => SemanticKind::Class,
        DefKind::Interface => SemanticKind::Interface,
        DefKind::Distinct | DefKind::BuiltinType | DefKind::Predicate => SemanticKind::Type,
        DefKind::Fn | DefKind::BuiltinFn | DefKind::OverloadGroup => SemanticKind::Function,
        DefKind::Method => SemanticKind::Method,
        DefKind::Extension => SemanticKind::Type,
        DefKind::Field => SemanticKind::Property,
        DefKind::Param => SemanticKind::Parameter,
        DefKind::Local
        | DefKind::Static
        | DefKind::Global
        | DefKind::Const
        | DefKind::BuildInput => SemanticKind::Variable,
        DefKind::Variant | DefKind::BuiltinVariant => SemanticKind::EnumMember,
        DefKind::GenericParam => SemanticKind::TypeParameter,
    }
}
