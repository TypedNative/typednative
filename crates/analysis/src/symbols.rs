//! Document symbols: the declaration outline of one file (LSP F2).
//!
//! The outline is derived from the AST; the selection range of every symbol is
//! the declared identifier's `name_span`, so an editor can reveal the exact
//! name. No symbol is invented for a declaration the parser did not produce.

use ast::{ClassMember, Item, MethodDecl};
use span::{SourceId, Span};

use crate::frontend::Frontend;

/// The kind of a document symbol. The protocol layer maps it to `SymbolKind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SymbolKind {
    Struct,
    Class,
    Interface,
    Enum,
    EnumMember,
    Function,
    Method,
    Field,
    Constant,
    Variable,
    TypeAlias,
    Distinct,
    Extension,
    Implements,
    Overload,
}

/// One node of the outline. `range` covers the declaration (including its
/// body); `selection` covers the declared identifier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentSymbol {
    pub name: String,
    pub detail: Option<String>,
    pub kind: SymbolKind,
    pub range: Span,
    pub selection: Span,
    pub children: Vec<DocumentSymbol>,
}

impl Frontend {
    /// The declaration outline of `src`, in source order.
    pub fn document_symbols(&self, src: SourceId) -> Vec<DocumentSymbol> {
        let Some(data) = self.data.as_ref() else {
            return Vec::new();
        };
        let text = self
            .sources
            .try_file(src)
            .map(|file| file.text().to_string())
            .unwrap_or_default();
        let mut symbols = Vec::new();
        collect_items(&data.flat_ast.items, src, &text, &mut symbols);
        symbols
    }

    /// The declarations of every real source file whose name fuzzy-matches
    /// `query` (a case-insensitive subsequence). An empty query returns every
    /// declaration. The outline of each file is flattened, so a field or
    /// method carries its parent's name as `container`. Synthetic sources (the
    /// standard library) are not workspace symbols.
    ///
    /// The results are ranked: an exact (case-insensitive) name first, then a
    /// prefix, then a run or abbreviation at a word boundary (a `_` or a
    /// camel-case hump), then a substring, then a gap-tolerant subsequence;
    /// ties prefer fewer skipped characters, a shorter name, then path and
    /// position. An empty query keeps path/position order.
    pub fn workspace_symbols(&self, query: &str) -> Vec<WorkspaceSymbol> {
        let Some(data) = self.data.as_ref() else {
            return Vec::new();
        };
        let mut paths = std::collections::HashMap::new();
        let mut scored: Vec<ScoredSymbol> = Vec::new();
        for file in self.sources.files() {
            if self.source_is_read_only(file.id()) || !data.reachable_sources.contains(&file.id()) {
                continue;
            }
            paths.insert(file.id().0, file.name().to_string());
            for symbol in self.document_symbols(file.id()) {
                flatten_symbol(symbol, None, query, &mut scored);
            }
        }
        scored.sort_by(|left, right| {
            let order = left.rank.cmp(&right.rank).then(left.gaps.cmp(&right.gaps));
            let order = if query.is_empty() {
                order
            } else {
                order.then(left.symbol.name.len().cmp(&right.symbol.name.len()))
            };
            order
                .then_with(|| {
                    paths
                        .get(&left.symbol.span.src.0)
                        .cmp(&paths.get(&right.symbol.span.src.0))
                })
                .then(left.symbol.span.lo.0.cmp(&right.symbol.span.lo.0))
        });
        scored.into_iter().map(|scored| scored.symbol).collect()
    }
}

/// One workspace-symbol answer: a declaration's name, class, parent name and
/// the exact identifier span.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceSymbol {
    pub name: String,
    pub kind: SymbolKind,
    pub container: Option<String>,
    pub span: Span,
}

/// A workspace symbol plus its match quality (lower rank and fewer gaps win).
struct ScoredSymbol {
    rank: u8,
    gaps: usize,
    symbol: WorkspaceSymbol,
}

fn flatten_symbol(
    symbol: DocumentSymbol,
    container: Option<&str>,
    query: &str,
    out: &mut Vec<ScoredSymbol>,
) {
    let DocumentSymbol {
        name,
        kind,
        selection,
        children,
        ..
    } = symbol;
    if let Some((rank, gaps)) = match_score(&name, query) {
        out.push(ScoredSymbol {
            rank,
            gaps,
            symbol: WorkspaceSymbol {
                name: name.clone(),
                kind,
                container: container.map(str::to_string),
                span: selection,
            },
        });
    }
    for child in children {
        flatten_symbol(child, Some(&name), query, out);
    }
}

/// How well `name` matches `query`: `0` exact, `1` prefix, `2` a run or
/// abbreviation at a word boundary, `3` a substring and `4` a gap-tolerant
/// subsequence. `None` means no match (some query character is missing or out
/// of order). The second value is the number of skipped characters, used to
/// rank two matches of the same class.
fn match_score(name: &str, query: &str) -> Option<(u8, usize)> {
    if query.is_empty() {
        return Some((0, 0));
    }
    let lower = name.to_ascii_lowercase();
    let needle = query.to_ascii_lowercase();
    let gaps = subsequence_gaps(&lower, &needle)?;
    if lower == needle {
        return Some((0, gaps));
    }
    if lower.starts_with(&needle) {
        return Some((1, gaps));
    }
    if let Some(gaps) = word_start_gaps(name, &lower, &needle) {
        return Some((2, gaps));
    }
    if lower.contains(&needle) {
        return Some((3, gaps));
    }
    Some((4, gaps))
}

/// The skipped-character count of the greedy leftmost subsequence match, or
/// `None` when some query character does not occur in order.
fn subsequence_gaps(lower: &str, needle: &str) -> Option<usize> {
    let mut cursor = 0;
    let mut gaps = 0;
    let mut last: Option<usize> = None;
    for byte in needle.bytes() {
        let found = lower[cursor..].find(byte as char)? + cursor;
        if let Some(previous) = last {
            gaps += found - previous - 1;
        }
        last = Some(found);
        cursor = found + 1;
    }
    Some(gaps)
}

/// A match at a word boundary: a contiguous run that starts a word scores no
/// gaps, and an abbreviation whose characters each start a word scores the
/// skipped characters between its first and last match.
fn word_start_gaps(name: &str, lower: &str, needle: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(found) = lower[from..].find(needle) {
        let index = from + found;
        if is_word_start(name, index) {
            return Some(0);
        }
        from = index + 1;
    }
    let mut cursor = 0;
    let mut first: Option<usize> = None;
    let mut last = 0;
    for byte in needle.bytes() {
        let mut found = None;
        for (index, candidate) in name.bytes().enumerate().skip(cursor) {
            if candidate.to_ascii_lowercase() == byte && is_word_start(name, index) {
                found = Some(index);
                break;
            }
        }
        let index = found?;
        if first.is_none() {
            first = Some(index);
        }
        last = index;
        cursor = index + 1;
    }
    first.map(|first| last - first + 1 - needle.len())
}

/// A word starts at the first character, after `_`, at a lower-to-upper
/// camel-case transition, after a digit, or at the last capital of an acronym
/// run followed by a lowercase letter.
fn is_word_start(name: &str, index: usize) -> bool {
    let bytes = name.as_bytes();
    if index == 0 {
        return true;
    }
    let previous = bytes[index - 1];
    if previous == b'_' {
        return true;
    }
    let current = bytes[index];
    if !current.is_ascii_uppercase() {
        return false;
    }
    previous.is_ascii_lowercase()
        || previous.is_ascii_digit()
        || (previous.is_ascii_uppercase()
            && bytes
                .get(index + 1)
                .is_some_and(|next| next.is_ascii_lowercase()))
}

fn collect_items(items: &[Item], src: SourceId, text: &str, out: &mut Vec<DocumentSymbol>) {
    for item in items {
        if item.span().src != src {
            continue;
        }
        match item {
            Item::Export(decl) => {
                collect_items(std::slice::from_ref(decl.item.as_ref()), src, text, out)
            }
            Item::Internal(decl) => {
                collect_items(std::slice::from_ref(decl.item.as_ref()), src, text, out)
            }
            Item::ItemWhen(decl) => {
                for (_, items, _) in &decl.arms {
                    collect_items(items, src, text, out);
                }
                if let Some((items, _)) = &decl.else_items {
                    collect_items(items, src, text, out);
                }
            }
            Item::ForType(decl) => collect_items(&decl.body, src, text, out),
            Item::Struct(decl) => out.push(DocumentSymbol {
                name: decl.name.to_string(),
                detail: None,
                kind: SymbolKind::Struct,
                range: decl.span,
                selection: decl.name_span,
                children: decl
                    .fields
                    .iter()
                    .map(|field| DocumentSymbol {
                        name: field.name.to_string(),
                        detail: None,
                        kind: SymbolKind::Field,
                        range: field.span,
                        selection: field.name_span,
                        children: Vec::new(),
                    })
                    .chain(decl.methods.iter().map(method_symbol))
                    .collect(),
            }),
            Item::Class(decl) => out.push(DocumentSymbol {
                name: decl.name.to_string(),
                detail: None,
                kind: SymbolKind::Class,
                range: decl.span,
                selection: decl.name_span,
                children: decl
                    .members
                    .iter()
                    .map(|member| match member {
                        ClassMember::Field(field) => DocumentSymbol {
                            name: field.name.to_string(),
                            detail: None,
                            kind: SymbolKind::Field,
                            range: field.span,
                            selection: field.name_span,
                            children: Vec::new(),
                        },
                        ClassMember::Method(method) => method_symbol(method),
                    })
                    .collect(),
            }),
            Item::Interface(decl) => out.push(DocumentSymbol {
                name: decl.name.to_string(),
                detail: None,
                kind: SymbolKind::Interface,
                range: decl.span,
                selection: decl.name_span,
                children: decl.methods.iter().map(method_symbol).collect(),
            }),
            Item::Enum(decl) => out.push(DocumentSymbol {
                name: decl.name.to_string(),
                detail: None,
                kind: SymbolKind::Enum,
                range: decl.span,
                selection: decl.name_span,
                children: decl
                    .variants
                    .iter()
                    .map(|variant| DocumentSymbol {
                        name: variant.name.to_string(),
                        detail: None,
                        kind: SymbolKind::EnumMember,
                        range: variant.span,
                        selection: variant.name_span,
                        children: Vec::new(),
                    })
                    .collect(),
            }),
            Item::Extend(decl) => out.push(DocumentSymbol {
                name: decl
                    .name
                    .as_ref()
                    .map(|name| name.to_string())
                    .unwrap_or_else(|| "extension".to_string()),
                detail: Some(span_text(text, decl.target.span)),
                kind: SymbolKind::Extension,
                range: decl.span,
                selection: decl.name_span,
                children: decl.methods.iter().map(method_symbol).collect(),
            }),
            Item::Implements(decl) => out.push(DocumentSymbol {
                name: format!("implements {}", span_text(text, decl.ty.span)),
                detail: None,
                kind: SymbolKind::Implements,
                range: decl.span,
                selection: decl.ty.span,
                children: decl.methods.iter().map(method_symbol).collect(),
            }),
            Item::Overload(decl) => out.push(DocumentSymbol {
                name: decl.name.to_string(),
                detail: None,
                kind: SymbolKind::Overload,
                range: decl.span,
                selection: decl.name_span,
                children: Vec::new(),
            }),
            Item::TypeAlias(decl) => out.push(DocumentSymbol {
                name: decl.name.to_string(),
                detail: None,
                kind: SymbolKind::TypeAlias,
                range: decl.span,
                selection: decl.name_span,
                children: Vec::new(),
            }),
            Item::Distinct(decl) => out.push(DocumentSymbol {
                name: decl.name.to_string(),
                detail: None,
                kind: SymbolKind::Distinct,
                range: decl.span,
                selection: decl.name_span,
                children: Vec::new(),
            }),
            Item::Const(decl) => out.push(DocumentSymbol {
                name: decl.name.to_string(),
                detail: None,
                kind: SymbolKind::Constant,
                range: decl.span,
                selection: decl.name_span,
                children: Vec::new(),
            }),
            Item::Global(decl) => out.push(DocumentSymbol {
                name: decl.name.to_string(),
                detail: None,
                kind: SymbolKind::Variable,
                range: decl.span,
                selection: decl.name_span,
                children: Vec::new(),
            }),
            Item::Fn(decl) => out.push(DocumentSymbol {
                name: decl.name.to_string(),
                detail: None,
                kind: SymbolKind::Function,
                range: decl.span,
                selection: decl.name_span,
                children: Vec::new(),
            }),
            Item::TypePredicate(_)
            | Item::BuildInput(_)
            | Item::BuildGenerator(_)
            | Item::Import(_)
            | Item::CImport(_) => {}
        }
    }
}

fn method_symbol(method: &MethodDecl) -> DocumentSymbol {
    DocumentSymbol {
        name: method.name.to_string(),
        detail: None,
        kind: SymbolKind::Method,
        range: method.span,
        selection: method.name_span,
        children: Vec::new(),
    }
}

fn span_text(text: &str, span: Span) -> String {
    text.get(span.lo.0 as usize..span.hi.0 as usize)
        .unwrap_or_default()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::{is_word_start, match_score};

    #[test]
    fn match_classes_are_ordered_exact_prefix_word_substring_subsequence() {
        assert_eq!(match_score("Widget", "widget").unwrap().0, 0);
        assert_eq!(match_score("Widget", "wid").unwrap().0, 1);
        assert_eq!(match_score("MyWidget", "wid").unwrap().0, 2);
        assert_eq!(match_score("rebuild", "build").unwrap().0, 3);
        assert_eq!(match_score("Widget", "wgt").unwrap().0, 4);
        assert_eq!(match_score("Widget", "gwd"), None);
        assert_eq!(match_score("Widget", ""), Some((0, 0)));
    }

    #[test]
    fn a_camel_or_snake_abbreviation_matches_word_starts() {
        let camel = match_score("makeWidget", "mw").unwrap();
        let snake = match_score("make_widget", "mw").unwrap();
        assert_eq!(camel.0, 2);
        assert_eq!(snake.0, 2);
        assert!(
            camel.1 < snake.1,
            "the camel boundary skips fewer characters: {camel:?} {snake:?}"
        );
        assert_eq!(match_score("MyWidget", "mw").unwrap(), (2, 1));
    }

    #[test]
    fn word_starts_cover_the_first_character_underscores_and_camel_humps() {
        assert!(is_word_start("Widget", 0));
        assert!(is_word_start("make_widget", 5));
        assert!(is_word_start("makeWidget", 4));
        assert!(is_word_start("HTTPServer", 4));
        assert!(!is_word_start("Widget", 2));
    }
}
