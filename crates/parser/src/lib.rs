//! Recursive-descent + Pratt parser producing the TypedNative AST.
//!
//! Follows `docs/plans/phase-01-lexer-parser-ast.md`:
//! - `Ok`/`Err` are prelude names, not keywords (S01);
//! - optional patterns use binding shorthand only;
//! - full ranges (`..`, `..=`), lowest precedence, non-associative;
//! - `if`/block are expressions, loops are statements, no labels;
//! - deferred constructs parse and are rejected with E0010–E0013.

pub mod expr;
pub mod item;
pub mod pat_ty;
mod serde;
pub mod stmt;

use ast::*;
use diag::Diagnostic;
use lexer::{lex, Keyword, Punct, Token, TokenKind};
use span::{SourceId, SourceMap, Span};
use symbol::{sym, Symbol};

/// The deepest tree the parser builds, in nesting levels (Phase 01 P01.5.6.2).
pub const NESTING_LIMIT: u32 = 1024;

pub struct ParseResult {
    pub ast: Crate,
    pub errors: Vec<Diagnostic>,
    /// The next free [`NodeId`], so several files can be parsed into one
    /// compilation with globally unique node ids (Phase 43 multi-module).
    pub next_node: u32,
    /// The trivia (comments) the lexer set aside, in source order. One pass now
    /// yields tokens, trivia and AST, which is what a formatter needs
    /// (CR-lexer-03); the phase-01 §4 `parse(tokens, trivia, source_map)`
    /// interface is this field.
    pub trivia: Vec<lexer::Trivia>,
}

/// Compiler feature switches that affect what the parser accepts (Phase 28
/// §13.2). These mirror driver flags; the default is the conservative
/// "reject every deferred form" state.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ParseFeatures {
    /// `--partial-moves`: accept `let move f = obj.f` (Phase 28 I2). When off,
    /// the projected-move form is rejected with **E0012** exactly as before.
    pub partial_moves: bool,
}

/// Lexes and parses a file. The returned AST is always structurally valid; any
/// problems are reported in `errors`.
pub fn parse(sm: &SourceMap, src: SourceId) -> ParseResult {
    parse_at(sm, src, 0)
}

/// Like [`parse`], but with explicit compiler feature switches.
pub fn parse_with(sm: &SourceMap, src: SourceId, features: ParseFeatures) -> ParseResult {
    parse_at_with(sm, src, 0, features)
}

/// Like [`parse`], but starts assigning [`NodeId`]s at `start`. Callers parse
/// several files into one compilation by threading each `next_node` into the
/// next call, keeping node ids globally unique across a merged crate.
pub fn parse_at(sm: &SourceMap, src: SourceId, start: u32) -> ParseResult {
    parse_at_with(sm, src, start, ParseFeatures::default())
}

/// [`parse_at`] with explicit compiler feature switches.
pub fn parse_at_with(
    sm: &SourceMap,
    src: SourceId,
    start: u32,
    features: ParseFeatures,
) -> ParseResult {
    let lexed = lex(sm, src);
    let trivia = lexed.trivia;
    let mut parser = new_parser(lexed.tokens, lexed.errors, start, features);
    let mut ast = parser.parse_crate();
    if parser.errors.is_empty() && !deferred_serde(&ast) {
        serde::expand(sm, &mut ast, &mut parser, &SerdeModules::new());
    }
    ParseResult {
        ast,
        errors: parser.errors,
        next_node: parser.next_node,
        trivia,
    }
}

fn new_parser(
    tokens: Vec<Token>,
    errors: Vec<Diagnostic>,
    start: u32,
    features: ParseFeatures,
) -> Parser {
    Parser {
        tokens,
        pos: 0,
        next_node: start,
        errors,
        pending_trusted: false,
        pending_async: false,
        pending_meta: false,
        pending_items: Vec::new(),
        pending_extern: None,
        type_dot: true,
        leading_block_expr: false,
        nesting: 0,
        recovering: false,
        features,
    }
}

pub use serde::{deferred_serde, SerdeModules};

/// Complete derives that need the declarations of imported modules.
pub fn expand_serde(
    sm: &SourceMap,
    ast: &mut Crate,
    start: u32,
    features: ParseFeatures,
    modules: &SerdeModules<'_>,
) -> (u32, Vec<Diagnostic>) {
    let mut parser = new_parser(Vec::new(), Vec::new(), start, features);
    serde::expand(sm, ast, &mut parser, modules);
    (parser.next_node, parser.errors)
}

pub(crate) struct Parser {
    pub(crate) tokens: Vec<Token>,
    pub(crate) pos: usize,
    pub(crate) next_node: u32,
    pub(crate) errors: Vec<Diagnostic>,
    /// A `trusted` modifier was consumed for the next declaration.
    pub(crate) pending_trusted: bool,
    /// True between an `async` modifier and the `function` it marks (Phase 47 §3).
    pub(crate) pending_async: bool,
    pub(crate) pending_meta: bool,
    /// Items a grouped `import a.b.{X, Y};` produced beyond the first (Phase 43 rev 13).
    pub(crate) pending_items: Vec<Item>,
    /// An `extern(ABI)` prefix was consumed for the next declaration (Phase 49).
    pub(crate) pending_extern: Option<ExternAbi>,
    /// Whether a type path may continue past a `.` (qualified `module.Type`).
    /// Disabled while parsing a `for type T of X.Domain` header.
    pub(crate) type_dot: bool,
    /// True while the *head* of an expression that a block immediately follows
    /// (`for … of/in <expr> { … }`, or a conditional binding's scrutinee)
    /// is being parsed. A shorthand struct literal (`IDENT { … }`) is not read
    /// there — the `{` opens the body block. Cleared by the first `parse_primary`,
    /// so only the head is affected.
    pub(crate) leading_block_expr: bool,
    /// Compiler feature switches (Phase 28 §13.2).
    pub(crate) features: ParseFeatures,
    /// Open nesting levels (Phase 01 P01.5.6.2); never exceeds [`NESTING_LIMIT`].
    pub(crate) nesting: u32,
    /// True from an E0015 overflow until the next top-level item starts: the
    /// diagnostics of the unwinding and of the rest of that item are suppressed
    /// (one E0015, no cascade; P01.5.6.2).
    pub(crate) recovering: bool,
}

impl Parser {
    pub(crate) fn current(&self) -> &Token {
        let idx = self.pos.min(self.tokens.len().saturating_sub(1));
        &self.tokens[idx]
    }

    pub(crate) fn kind(&self) -> &TokenKind {
        &self.current().kind
    }

    pub(crate) fn span(&self) -> Span {
        self.current().span
    }

    pub(crate) fn is_eof(&self) -> bool {
        matches!(self.kind(), TokenKind::Eof)
    }

    pub(crate) fn bump(&mut self) -> Token {
        let token = self.current().clone();
        if !self.is_eof() {
            self.pos += 1;
        }
        token
    }

    pub(crate) fn at_punct(&self, punct: Punct) -> bool {
        matches!(self.kind(), TokenKind::Punct(p) if *p == punct)
    }

    pub(crate) fn nth_at_punct(&self, n: usize, punct: Punct) -> bool {
        matches!(self.tokens.get(self.pos + n), Some(t) if matches!(&t.kind, TokenKind::Punct(p) if *p == punct))
    }

    pub(crate) fn nth_at_keyword(&self, n: usize, keyword: Keyword) -> bool {
        matches!(self.tokens.get(self.pos + n), Some(t) if matches!(&t.kind, TokenKind::Keyword(k) if *k == keyword))
    }

    pub(crate) fn at_keyword(&self, keyword: Keyword) -> bool {
        matches!(self.kind(), TokenKind::Keyword(k) if *k == keyword)
    }

    pub(crate) fn eat_punct(&mut self, punct: Punct) -> bool {
        if self.at_punct(punct) {
            self.bump();
            true
        } else {
            false
        }
    }

    pub(crate) fn eat_keyword(&mut self, keyword: Keyword) -> bool {
        if self.at_keyword(keyword) {
            self.bump();
            true
        } else {
            false
        }
    }

    pub(crate) fn next_id(&mut self) -> NodeId {
        let id = NodeId(self.next_node);
        self.next_node += 1;
        id
    }

    pub(crate) fn error(&mut self, code: &str, message: &str) {
        let diagnostic = Diagnostic::error(code, message).with_primary(self.span(), message);
        self.report(diagnostic);
    }

    /// Records a diagnostic unless recovery from an E0015 overflow is in progress
    /// (Phase 01 P01.5.6.2: no diagnostic until the next top-level item).
    ///
    /// Two further suppressions keep one mistake to one diagnostic (P01.7.0, A01-10):
    /// a diagnostic anchored at a token that already has one is dropped, and so is
    /// every diagnostic at or after an unterminated literal or comment (E0003), because
    /// that literal swallowed the rest of the input and whatever the parser then
    /// misses is a consequence of it.
    pub(crate) fn report(&mut self, diagnostic: Diagnostic) {
        if self.recovering {
            return;
        }
        if let Some(at) = diagnostic
            .labels
            .iter()
            .find(|l| l.primary)
            .map(|l| l.span.lo)
        {
            let covered = self.errors.iter().any(|e| {
                let first = e.labels.iter().find(|l| l.primary).map(|l| l.span.lo);
                first == Some(at) || (e.code == "E0003" && first.is_some_and(|f| f <= at))
            });
            if covered {
                return;
            }
        }
        self.errors.push(diagnostic);
    }

    /// An error at the current token with a note that shows the fix.
    pub(crate) fn error_with_note(&mut self, code: &str, message: &str, note: &str) {
        let diagnostic = Diagnostic::error(code, message)
            .with_primary(self.span(), message)
            .with_note(Diagnostic::note(note));
        self.report(diagnostic);
    }

    /// Opens one nesting level (Phase 01 P01.5.6.2). Returns false when the level
    /// would exceed [`NESTING_LIMIT`]: E0015 is reported once, the input is skipped
    /// to the statement sync point, and the caller must return an error placeholder
    /// without descending. A `true` result must be paired with [`Self::leave_nesting`].
    pub(crate) fn enter_nesting(&mut self) -> bool {
        if self.nesting < NESTING_LIMIT {
            self.nesting += 1;
            return true;
        }
        self.error(
            "E0015",
            &format!("nesting too deep (limit {NESTING_LIMIT})"),
        );
        self.recovering = true;
        self.skip_overflowed();
        false
    }

    /// Skips the input of a construct the parser does not descend into (P01.5.6.2).
    /// A bracketed group is skipped whole, so a `;` inside it does not end the skip.
    /// A top-level `;` is consumed. An unmatched closer is left for the enclosing
    /// construct, which consumes it as its own closing token.
    pub(crate) fn skip_overflowed(&mut self) {
        let mut depth = 0usize;
        while !self.is_eof() {
            if self.at_punct(Punct::LParen)
                || self.at_punct(Punct::LBracket)
                || self.at_punct(Punct::LBrace)
            {
                depth += 1;
            } else if self.at_punct(Punct::RParen)
                || self.at_punct(Punct::RBracket)
                || self.at_punct(Punct::RBrace)
            {
                if depth == 0 {
                    return;
                }
                depth -= 1;
            } else if depth == 0 && self.at_punct(Punct::Semi) {
                self.bump();
                return;
            }
            self.bump();
        }
    }

    pub(crate) fn leave_nesting(&mut self) {
        self.nesting -= 1;
    }

    /// Runs one recursive step one nesting level deeper (P01.5.6.2). On overflow the
    /// step is not run and `overflow` builds the error placeholder instead.
    pub(crate) fn nested<T>(
        &mut self,
        overflow: impl FnOnce(&mut Self) -> T,
        parse: impl FnOnce(&mut Self) -> T,
    ) -> T {
        if !self.enter_nesting() {
            return overflow(self);
        }
        let out = parse(self);
        self.leave_nesting();
        out
    }

    pub(crate) fn overflow_stmt(&mut self) -> Stmt {
        let expr = self.overflow_expr();
        Stmt {
            id: self.next_id(),
            span: expr.span,
            kind: StmtKind::Expr(expr),
        }
    }

    /// Error placeholders for a construct that was not descended into (P01.5.6.2).
    pub(crate) fn overflow_expr(&mut self) -> Expr {
        Expr {
            id: self.next_id(),
            span: self.span(),
            kind: ExprKind::Error,
        }
    }

    pub(crate) fn overflow_type(&mut self) -> TypeRef {
        TypeRef {
            id: self.next_id(),
            span: self.span(),
            kind: TypeRefKind::Error,
        }
    }

    pub(crate) fn overflow_pat(&mut self) -> Pat {
        Pat {
            id: self.next_id(),
            span: self.span(),
            kind: PatKind::Wild,
        }
    }

    pub(crate) fn expect_punct(&mut self, punct: Punct, what: &str) -> Span {
        if self.at_punct(punct) {
            self.bump().span
        } else {
            let message = format!("expected {what}");
            self.error("E0002", &message);
            self.span()
        }
    }

    /// Consumes the closer of a template interpolation. The lexer emits a
    /// dedicated `TemplateExprEnd` token; a bare `}` is accepted defensively.
    pub(crate) fn expect_template_expr_end(&mut self) {
        match self.kind() {
            TokenKind::TemplateExprEnd | TokenKind::Punct(Punct::RBrace) => {
                self.bump();
            }
            _ => self.error("E0002", "expected `}` to close the interpolation"),
        }
    }

    pub(crate) fn expect_ident(&mut self, what: &str) -> (Symbol, Span) {
        if let Some(name) = self.path_ident() {
            let span = self.span();
            self.bump();
            (name, span)
        } else {
            // CR-lexer-04: a hard-reserved word (`region`, `parallel`, `const`,
            // `meta`, `where`, `when`, `predicate`) in an identifier position is
            // not "missing" — say that it is reserved, so the reader does not
            // look for a typo. The policy for *which* words may name a binding
            // is a specification question; the message is not.
            let message = match self.kind() {
                TokenKind::Keyword(word) => {
                    format!("`{}` is a reserved word; expected {what}", word.as_str())
                }
                _ => format!("expected {what}"),
            };
            self.error("E0002", &message);
            let span = self.span();
            // A reserved word where a name belongs is consumed: left in place, the next
            // statement or item would start with it and the recovery would never advance
            // (A01-17: `let match = 1;` did not terminate).
            if matches!(self.kind(), TokenKind::Keyword(_)) {
                self.bump();
            }
            (sym("<error>"), span)
        }
    }

    /// An identifier in a *declared-name* or *type-path* position. `build` is a
    /// contextual keyword (Phase 42 `build input`/`build generator`), so it is
    /// admitted where a declared name (item/parameter/binding) or a type-path
    /// segment is expected — required for the Phase 44 `std.build` module path
    /// and `build.tn` entry point. It is not admitted in general expression
    /// positions (`build()` as a call, `x.build` field access, `import x as
    /// build`), which remain E0002.
    pub(crate) fn path_ident(&self) -> Option<Symbol> {
        match self.kind() {
            TokenKind::Ident(name) => Some(name.clone()),
            // Phase 01 rev (surface review K1): the words that only introduce a form in a fixed
            // position are names everywhere else.
            TokenKind::Keyword(word) if is_positional_keyword(*word) => Some(sym(word.as_str())),
            TokenKind::Keyword(Keyword::Build) => Some(sym("build")),
            TokenKind::Keyword(Keyword::Of) => Some(sym("of")),
            // Phase 47 §19: the protected-value operations are spelled
            // `shared.read(…)` / `shared.write(…)`, so the access keywords are
            // member-name tokens too (like `of`, Phase 01 rev 6). The compiler
            // owns the critical section; the parser only admits the names.
            TokenKind::Keyword(Keyword::Read) => Some(sym("read")),
            TokenKind::Keyword(Keyword::Write) => Some(sym("write")),
            _ => None,
        }
    }

    /// True when the token after `virtual`/`override` continues a method head (`function`, the
    /// other modifier, or `trusted`); otherwise the word names a member (K1).
    pub(crate) fn at_method_modifier_next(&self) -> bool {
        self.nth_at_keyword(1, Keyword::Function)
            || self.nth_at_keyword(1, Keyword::Virtual)
            || self.nth_at_keyword(1, Keyword::Override)
            || matches!(
                self.tokens.get(self.pos + 1).map(|t| &t.kind),
                Some(TokenKind::Ident(name)) if matches!(name.as_ref(), "trusted" | "async")
            )
    }

    /// True at `region {` (a region block); `region` anywhere else is a name (K1).
    pub(crate) fn at_region_block(&self) -> bool {
        self.at_keyword(Keyword::Region) && self.nth_at_punct(1, Punct::LBrace)
    }

    /// True at the start of a `parallel` region or loop: `parallel {`, `parallel for`, or
    /// `parallel (name: …) {` (K1).
    pub(crate) fn at_parallel_form(&self) -> bool {
        if !self.at_keyword(Keyword::Parallel) {
            return false;
        }
        if self.nth_at_punct(1, Punct::LBrace) || self.nth_at_keyword(1, Keyword::For) {
            return true;
        }
        self.nth_at_punct(1, Punct::LParen)
            && self.nth_is_name(2)
            && self.nth_at_punct(3, Punct::Colon)
    }

    /// True at `when (…) {` (a `when` statement); `when(x)` as a call is an expression (K1).
    pub(crate) fn at_when_statement(&self) -> bool {
        if !self.at_keyword(Keyword::When) || !self.nth_at_punct(1, Punct::LParen) {
            return false;
        }
        let mut depth = 0usize;
        let mut i = 1;
        while let Some(token) = self.tokens.get(self.pos + i) {
            match &token.kind {
                TokenKind::Punct(Punct::LParen) => depth += 1,
                TokenKind::Punct(Punct::RParen) => {
                    depth -= 1;
                    if depth == 0 {
                        return self.nth_at_punct(i + 1, Punct::LBrace);
                    }
                }
                TokenKind::Eof => return false,
                _ => {}
            }
            i += 1;
        }
        false
    }

    /// A member name: an identifier or **any** keyword (`x.move`, a field `match: i32`, a method
    /// `function in(...)`). A member is always reached through `.` or declared in a member
    /// position, so no keyword can be misread there (Phase 01 rev, surface review K1).
    pub(crate) fn member_name(&self) -> Option<Symbol> {
        match self.kind() {
            TokenKind::Ident(name) => Some(name.clone()),
            TokenKind::Keyword(word) => Some(sym(word.as_str())),
            _ => None,
        }
    }

    /// Like [`Self::expect_ident`] but accepts any keyword (see [`Self::member_name`]).
    pub(crate) fn expect_member(&mut self, what: &str) -> (Symbol, Span) {
        if let Some(name) = self.member_name() {
            let span = self.span();
            self.bump();
            (name, span)
        } else {
            self.error("E0002", &format!("expected {what}"));
            (sym("<error>"), self.span())
        }
    }

    /// True when the token `offset` ahead is a name token — an identifier, or a
    /// *contextual* keyword admitted in name positions (`build`, `of`; Phase 01
    /// rev 6). Used by lookahead that must accept the same names as
    /// [`Self::path_ident`].
    pub(crate) fn nth_is_name(&self, offset: usize) -> bool {
        is_name_token(
            &self
                .tokens
                .get(self.pos + offset)
                .map(|token| token.kind.clone())
                .unwrap_or(TokenKind::Eof),
        )
    }

    /// Skips tokens after a failed statement, stopping before `}`, just past
    /// `;`, or **before the next statement's first token** (phase-01 §5.6).
    ///
    /// The statement-keyword stop is what keeps a missing `;` from swallowing the
    /// next statement: without it, recovery ran to the *following* statement's
    /// own `;` and that statement disappeared (CR-parser-06).
    pub(crate) fn synchronize_stmt(&mut self) {
        while !self.is_eof() {
            if self.at_punct(Punct::Semi) {
                self.bump();
                return;
            }
            if self.at_punct(Punct::RBrace) {
                return;
            }
            if self.at_stmt_start() {
                return;
            }
            self.bump();
        }
    }

    /// True at a token that begins a statement — the recovery stop set of
    /// phase-01 §5.6. It mirrors `parse_stmt`'s dispatch: a statement keyword, a
    /// block, an attribute, or one of the contextual statement forms (recognized
    /// by its bracket, exactly as `parse_stmt` recognizes them).
    fn at_stmt_start(&self) -> bool {
        match self.kind() {
            TokenKind::Keyword(
                Keyword::Let
                | Keyword::Const
                | Keyword::If
                | Keyword::While
                | Keyword::For
                | Keyword::Match
                | Keyword::Break
                | Keyword::Continue
                | Keyword::Return
                | Keyword::Struct
                | Keyword::Enum
                | Keyword::Function
                | Keyword::Class
                | Keyword::Interface
                | Keyword::Extension,
            ) => true,
            TokenKind::Punct(Punct::At) | TokenKind::Punct(Punct::LBrace) => true,
            TokenKind::Keyword(Keyword::When) => self.at_when_statement(),
            TokenKind::Keyword(Keyword::Region) => self.at_region_block(),
            TokenKind::Keyword(Keyword::Parallel) => self.at_parallel_form(),
            TokenKind::Ident(name) => match name.as_ref() {
                "join" => self.nth_at_punct(1, Punct::Semi),
                "concurrent" => self.nth_at_punct(1, Punct::LBrace),
                "spawn" => {
                    self.nth_at_punct(1, Punct::LBrace)
                        || matches!(
                            self.tokens.get(self.pos + 1).map(|token| &token.kind),
                            Some(TokenKind::Ident(_))
                        )
                }
                "static" => self.nth_at_keyword(1, Keyword::Let),
                "comptime" => self.nth_at_keyword(1, Keyword::For),
                "extend" => self.at_legacy_extend(),
                _ => false,
            },
            _ => false,
        }
    }

    pub(crate) fn synchronize_item(&mut self) {
        while !self.is_eof() {
            if self.at_keyword(Keyword::Struct)
                || self.at_keyword(Keyword::Enum)
                || self.at_keyword(Keyword::Function)
                || self.at_keyword(Keyword::Class)
                || self.at_keyword(Keyword::Interface)
                || self.at_keyword(Keyword::Extension)
            {
                return;
            }
            self.bump();
        }
    }

    /// True at the retired spelling `extend` starting an extension block (S02):
    /// an identifier followed by a type, an extension name, or `<`. `extend` is
    /// an ordinary identifier everywhere else.
    pub(crate) fn at_legacy_extend(&self) -> bool {
        matches!(self.kind(), TokenKind::Ident(name) if name.as_ref() == "extend")
            && matches!(
                self.tokens.get(self.pos + 1).map(|token| &token.kind),
                Some(TokenKind::Ident(_) | TokenKind::Punct(Punct::Lt))
            )
    }

    // -- items -------------------------------------------------------------
}

/// The **E3514** diagnostic for the retired block keyword `extend` (S02): the
/// block still parses, so the migration is one error, not a cascade.
pub(crate) fn legacy_extend_error(span: Span) -> Diagnostic {
    Diagnostic::error("E3514", "`extend` was renamed to `extension`")
        .with_primary(span, "use `extension` for an extension block")
        .with_note(Diagnostic::note(
            "replace `extend` with `extension`: `extension Counter { … }` (the rest of the block is unchanged)",
        ))
}

/// A token usable as a declared name, a path segment, or a member name: an
/// identifier, or a *contextual* keyword admitted in name positions (`build` for
/// `build input`/generators, `of` for a receiver-less `Type.of<T>()`-style
/// member; Phase 01 rev 6). Keep in sync with [`Parser::path_ident`].
pub(crate) fn is_name_token(kind: &TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Ident(_)
            | TokenKind::Keyword(Keyword::Build)
            | TokenKind::Keyword(Keyword::Of)
            | TokenKind::Keyword(Keyword::Read)
            | TokenKind::Keyword(Keyword::Write)
    ) || matches!(kind, TokenKind::Keyword(word) if is_positional_keyword(*word))
}

/// The keywords that introduce a form only in a fixed position (`region {`, `meta function`,
/// `virtual function`, `where` after a signature, ...): outside that position they are names
/// (surface review K1). The words that start a statement or an expression (`let`, `if`, `match`,
/// `for`, `while`, `loop`, `return`, `break`, `continue`, `try`, `true`, `false`, `is`, `in`, `move`)
/// and the item introducers stay reserved.
pub(crate) fn is_positional_keyword(word: Keyword) -> bool {
    matches!(
        word,
        Keyword::Managed
            | Keyword::Region
            | Keyword::Parallel
            | Keyword::Meta
            | Keyword::Predicate
            | Keyword::Overload
            | Keyword::Virtual
            | Keyword::Override
            | Keyword::Where
            | Keyword::When
    )
}

pub(crate) fn item_span(item: &Item) -> Span {
    match item {
        Item::Struct(d) => d.span,
        Item::Enum(d) => d.span,
        Item::Fn(d) => d.span,
        Item::Class(d) => d.span,
        Item::Interface(d) => d.span,
        Item::Distinct(d) => d.span,
        Item::Extend(d) => d.span,
        Item::Implements(d) => d.span,
        Item::Overload(d) => d.span,
        Item::TypePredicate(d) => d.span,
        Item::TypeAlias(d) => d.span,
        Item::Const(d) => d.span,
        Item::Global(d) => d.span,
        Item::BuildInput(d) => d.span,
        Item::BuildGenerator(d) => d.span,
        Item::Import(d) => d.span,
        Item::CImport(d) => d.span,
        Item::Export(d) => d.span,
        Item::Internal(d) => d.span,
        Item::ItemWhen(d) => d.span,
        Item::ForType(d) => d.span,
    }
}

pub(crate) fn visibility_conflict(span: Span) -> Diagnostic {
    Diagnostic::error("E4431", "conflicting visibility modifiers")
        .with_primary(span, "`internal` and `export` are mutually exclusive")
}

pub(crate) fn binop_of(kind: &TokenKind) -> Option<(BinOp, u8)> {
    Some(match kind {
        TokenKind::Punct(Punct::PipePipe) => (BinOp::Or, 1),
        // Phase 01 §5.2.3 (rev 9): `??` is right-associative, weaker than
        // `||` (bp 1) and stronger than the range layer (which parses at
        // min_bp 0).
        TokenKind::Punct(Punct::QuestionQuestion) => (BinOp::Coalesce, 0),
        TokenKind::Punct(Punct::AmpAmp) => (BinOp::And, 3),
        TokenKind::Punct(Punct::EqEq) => (BinOp::Eq, 4),
        TokenKind::Punct(Punct::NotEq) => (BinOp::Ne, 4),
        TokenKind::Punct(Punct::Lt) => (BinOp::Lt, 5),
        TokenKind::Punct(Punct::Le) => (BinOp::Le, 5),
        TokenKind::Punct(Punct::Gt) => (BinOp::Gt, 5),
        TokenKind::Punct(Punct::Ge) => (BinOp::Ge, 5),
        TokenKind::Punct(Punct::Pipe) => (BinOp::BitOr, 6),
        TokenKind::Punct(Punct::Caret) => (BinOp::BitXor, 7),
        TokenKind::Punct(Punct::Amp) => (BinOp::BitAnd, 8),
        TokenKind::Punct(Punct::Shl) => (BinOp::Shl, 9),
        TokenKind::Punct(Punct::Shr) => (BinOp::Shr, 9),
        TokenKind::Punct(Punct::Plus) => (BinOp::Add, 10),
        TokenKind::Punct(Punct::Minus) => (BinOp::Sub, 10),
        TokenKind::Punct(Punct::Star) => (BinOp::Mul, 11),
        TokenKind::Punct(Punct::Slash) => (BinOp::Div, 11),
        TokenKind::Punct(Punct::Percent) => (BinOp::Rem, 11),
        _ => return None,
    })
}

/// Recognizes assignment operators. `Some(None)` is plain `=`, `Some(Some(op))`
/// is a compound assignment, and `None` means the token is not an assignment.
pub(crate) fn assign_op(kind: &TokenKind) -> Option<Option<BinOp>> {
    Some(match kind {
        TokenKind::Punct(Punct::Eq) => None,
        TokenKind::Punct(Punct::PlusEq) => Some(BinOp::Add),
        TokenKind::Punct(Punct::MinusEq) => Some(BinOp::Sub),
        TokenKind::Punct(Punct::StarEq) => Some(BinOp::Mul),
        TokenKind::Punct(Punct::SlashEq) => Some(BinOp::Div),
        TokenKind::Punct(Punct::PercentEq) => Some(BinOp::Rem),
        TokenKind::Punct(Punct::AmpEq) => Some(BinOp::BitAnd),
        TokenKind::Punct(Punct::PipeEq) => Some(BinOp::BitOr),
        TokenKind::Punct(Punct::CaretEq) => Some(BinOp::BitXor),
        TokenKind::Punct(Punct::ShlEq) => Some(BinOp::Shl),
        TokenKind::Punct(Punct::ShrEq) => Some(BinOp::Shr),
        _ => return None,
    })
}

pub(crate) fn is_expr_start(kind: &TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Ident(_)
            | TokenKind::IntLit { .. }
            | TokenKind::FloatLit(_)
            | TokenKind::StrLit(_)
            | TokenKind::CharLit(_)
            | TokenKind::TemplateStart
            | TokenKind::Punct(Punct::LParen)
            | TokenKind::Punct(Punct::LBracket)
            | TokenKind::Punct(Punct::LBrace)
            | TokenKind::Punct(Punct::Minus)
            | TokenKind::Punct(Punct::Bang)
            | TokenKind::Punct(Punct::Tilde)
            | TokenKind::Keyword(Keyword::True)
            | TokenKind::Keyword(Keyword::False)
            | TokenKind::Keyword(Keyword::If)
            | TokenKind::Keyword(Keyword::Match)
            | TokenKind::Keyword(Keyword::Try)
    )
}

pub(crate) fn is_projected(expr: &Expr) -> bool {
    matches!(expr.kind, ExprKind::Field { .. } | ExprKind::Index { .. })
}

/// A `move` expression consumes a *place*, not a value: only paths and their
/// field/element projections are move targets (Phase 01 §3.4 `call(move file)`).
pub(crate) fn is_move_target(expr: &Expr) -> bool {
    matches!(
        expr.kind,
        ExprKind::Path(_) | ExprKind::Field { .. } | ExprKind::Index { .. }
    )
}

pub(crate) fn pattern_has_move(pat: &Pat) -> bool {
    match &pat.kind {
        PatKind::Binding { access, .. } => *access == Some(Access::Move),
        PatKind::Result { sub, .. } => pattern_has_move(sub),
        PatKind::Tuple(elems) => elems.iter().any(pattern_has_move),
        PatKind::Struct { fields, .. } => fields
            .iter()
            .any(|(_, p)| p.as_ref().map(pattern_has_move).unwrap_or(false)),
        PatKind::Enum { args, .. } => args.iter().any(pattern_has_move),
        PatKind::Or(alts) => alts.iter().any(pattern_has_move),
        PatKind::Wild | PatKind::None | PatKind::Literal(_) | PatKind::Range { .. } => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_text(text: &str) -> ParseResult {
        let mut sm = SourceMap::new();
        let src = sm.add("t.tn", text);
        parse(&sm, src)
    }

    fn parse_text_with(text: &str, features: ParseFeatures) -> ParseResult {
        let mut sm = SourceMap::new();
        let src = sm.add("t.tn", text);
        parse_with(&sm, src, features)
    }

    /// The diagnostic codes of `text`, parsed on a thread with an explicit 16 MiB
    /// stack (the test threads default to 2 MiB, too small for 256 debug levels).
    fn codes_on_small_stack(text: String) -> Vec<String> {
        std::thread::Builder::new()
            // The driver's compiler stack (crates/driver COMPILER_STACK_BYTES): a debug parser
            // frame chain costs about 16 KiB per nesting level, so 1024 levels need more than
            // the default test-thread stack.
            .stack_size(256 << 20)
            .spawn(move || {
                parse_text(&text)
                    .errors
                    .iter()
                    .map(|e| e.code.clone())
                    .collect()
            })
            .expect("spawn")
            .join()
            .expect("parser thread")
    }

    fn fn_with_expr(expr: &str) -> String {
        format!(
            "function main(): void {{
    let x = {expr};
    print(1);
}}
"
        )
    }

    /// The parser's own bound: parenthesized nesting up to the limit parses, one more
    /// level is E0015 (P01.5.6.2).
    #[test]
    fn free_trusted_async_modifiers_work_in_both_orders() {
        for modifiers in ["trusted async", "async trusted"] {
            for visibility in ["", "export ", "internal "] {
                let parsed = parse_text(&format!("{visibility}{modifiers} function borrow(write x: i32): write i32 {{ return place(x); }} function plain(): void {{}}"));
                assert!(
                    parsed.errors.is_empty(),
                    "{visibility}{modifiers}: {:?}",
                    parsed.errors
                );
                let Item::Fn(decl) = parsed.ast.items[0].unexport() else {
                    panic!("function")
                };
                assert!(decl.is_async && decl.is_trusted);
                assert_eq!(decl.ret_access, Some(ast::Access::Write));
                let Item::Fn(plain) = &parsed.ast.items[1] else {
                    panic!("plain function")
                };
                assert!(
                    !plain.is_async && !plain.is_trusted,
                    "modifiers must not leak"
                );
            }
        }
        let nested =
            parse_text("function outer(): void { async trusted function inner(): void {} }");
        assert!(nested.errors.is_empty(), "{:?}", nested.errors);
        let Item::Fn(outer) = &nested.ast.items[0] else {
            panic!("outer")
        };
        let ast::StmtKind::Item(Item::Fn(inner)) = &outer.body.stmts[0].kind else {
            panic!("nested function")
        };
        assert!(inner.is_async && inner.is_trusted);
    }

    #[test]
    fn effect_ceiling_on_discarded_item_positions_is_e4722() {
        for source in [
            r#"@effect_ceiling("none") interface I {}"#,
            r#"@effect_ceiling("none") extension S {}"#,
            r#"@effect_ceiling("none") S implements I {}"#,
            r#"@effect_ceiling("none") function f = overload { a };"#,
        ] {
            let parsed = parse_text(source);
            assert!(
                parsed.errors.iter().any(|d| d.code == "E4722"),
                "{source}: {:?}",
                parsed.errors
            );
        }
    }

    #[test]
    fn async_method_modifiers_are_contextual_and_retained() {
        for head in [
            "async",
            "trusted async",
            "async trusted",
            "virtual async",
            "async virtual",
            "override async",
            "async override",
        ] {
            let parsed = parse_text(&format!("class C {{ async: i32, {head} function f(self): void {{}} function async(self): void {{}} }}"));
            assert!(parsed.errors.is_empty(), "{head}: {:?}", parsed.errors);
            let Item::Class(class) = &parsed.ast.items[0] else {
                panic!("class")
            };
            let ast::ClassMember::Method(method) = &class.members[1] else {
                panic!("method")
            };
            assert!(method.is_async, "{head}");
            assert_eq!(method.is_trusted, head.contains("trusted"));
            assert_eq!(method.is_virtual, head.contains("virtual"));
            assert_eq!(method.is_override, head.contains("override"));
            let ast::ClassMember::Method(named_async) = &class.members[2] else {
                panic!("method")
            };
            assert!(!named_async.is_async);
        }
    }

    #[test]
    fn async_foreign_methods_are_rejected_in_all_containers() {
        for source in [
            "struct S { extern(native) async function f(self): void; }",
            "class S { async extern(C) function f(self): void; }",
            "interface I { extern(native) async function f(self): void; }",
            "extension S { async extern(native) function f(self): void; }",
            "S implements I { extern(public) async function f(self): void; }",
        ] {
            assert!(
                !parse_text(source).errors.is_empty(),
                "accepted foreign async method: {source}"
            );
        }
    }

    #[test]
    fn nesting_limit_is_exact_for_parentheses() {
        let at = |n: usize| format!("{}1{}", "(".repeat(n), ")".repeat(n));
        assert!(codes_on_small_stack(fn_with_expr(&at(1022))).is_empty());
        assert_eq!(codes_on_small_stack(fn_with_expr(&at(1023))), vec!["E0015"]);
    }

    #[test]
    fn deep_nesting_is_one_e0015_and_no_stack_overflow() {
        let deep = fn_with_expr(&format!("{}1{}", "(".repeat(20_000), ")".repeat(20_000)));
        assert_eq!(codes_on_small_stack(deep), vec!["E0015"]);
        let blocks = format!(
            "function main(): void {{
{}print(1);{}
}}
",
            "{ ".repeat(5_000),
            " }".repeat(5_000)
        );
        assert_eq!(codes_on_small_stack(blocks), vec!["E0015"]);
    }

    /// Left-deep chains count one level per operator, so the flat chain of 1023
    /// operators is the first to overflow (P01.5.6.2).
    #[test]
    fn operator_chain_counts_one_level_per_operator() {
        let chain = |n: usize| fn_with_expr(&vec!["1"; n + 1].join(" + "));
        assert!(codes_on_small_stack(chain(1022)).is_empty());
        assert_eq!(codes_on_small_stack(chain(1023)), vec!["E0015"]);
    }

    /// Recovery stops at the top-level item: the errors of the rest of the same
    /// item are suppressed, and the next item is checked again.
    #[test]
    fn recovery_suppresses_the_rest_of_the_item_only() {
        let text = format!(
            "{}function other(): void {{
    let y = ;
}}
",
            fn_with_expr(&format!("{}1{}", "(".repeat(20_000), ")".repeat(20_000)))
        );
        assert_eq!(codes_on_small_stack(text), vec!["E0015", "E0002"]);
    }

    #[test]
    fn an_unterminated_literal_or_comment_is_one_diagnostic() {
        // A01-10 (P01.7.0): the literal swallows the rest of the input, so the parser's
        // follow-on errors (at EOF, or inside an open interpolation) are not reported.
        for text in [
            "function main(): void {
  let s = \"abc;
  print(1);
}
",
            "function main(): void {
  let s = `abc
  print(1);
}
",
            "function main(): void {
  let s = `abc ${1 + 2;
  print(1);
}
",
            "function main(): void {
  /* open
  print(1);
}
",
        ] {
            let result = parse_text(text);
            let codes: Vec<&str> = result.errors.iter().map(|e| e.code.as_str()).collect();
            assert_eq!(codes, vec!["E0003"], "{text}");
        }
    }

    #[test]
    fn two_parser_errors_at_one_token_report_once() {
        // P01.7.0: recovery diagnostics do not repeat for the same token.
        let result = parse_text("function f(): void { let x = ; }");
        let at: Vec<_> = result.errors.iter().map(|e| e.labels[0].span.lo).collect();
        let mut unique = at.clone();
        unique.dedup();
        assert_eq!(at, unique, "{:?}", result.errors);
    }

    #[test]
    fn parses_struct_and_function() {
        let result = parse_text(
            "struct User { name: string, age: i32 }\n\
             function greet(read user: User): string { return `Hello ${user.name}`; }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        assert_eq!(result.ast.items.len(), 2);
    }

    #[test]
    fn leading_dot_payload_form_is_one_e0307() {
        // A46-13 (P46.2.u16): a payload variant with a leading `.` and its payload is
        // E0307 once, for both the call and the braced form; no other diagnostic.
        for text in [
            "function f() { let s = .Circle(3); }",
            "function f() { let s = .Move { x: 10, y: 20 }; }",
        ] {
            let result = parse_text(text);
            let codes: Vec<&str> = result.errors.iter().map(|e| e.code.as_str()).collect();
            assert_eq!(codes, vec!["E0307"], "{text}");
        }
    }

    /// A46-03 (phase-46 invariant 7): a bare `Variant(...)` pattern is the
    /// legacy shim and is rejected with E4601; the leading-`.` form parses.
    #[test]
    fn bare_variant_pattern_requires_the_leading_dot() {
        let bare = "enum Slot {\n\
                    Filled(i32),\n\
                    Empty,\n\
                    }\n\
                    function f(read s: Slot): i32 {\n\
                    match (s) {\n\
                    Filled(v) => { return v; },\n\
                    .Empty => { return 0; },\n\
                    }\n\
                    }\n";
        let result = parse_text(bare);
        let codes: Vec<&str> = result.errors.iter().map(|e| e.code.as_str()).collect();
        assert_eq!(codes, vec!["E4601"], "{:?}", result.errors);

        let dotted = bare.replace("Filled(v) =>", ".Filled(v) =>");
        let result = parse_text(&dotted);
        assert!(result.errors.is_empty(), "{:?}", result.errors);

        // `some(x)` is the canonical Optional pattern, not a bare variant.
        let optional = "function f(read o: i32?): i32 {\n\
                        match (o) {\n\
                        some(x) => { return x; },\n\
                        none => { return 0; },\n\
                        }\n\
                        }\n";
        let result = parse_text(optional);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    /// CR-parser-06 (phase-01 §5.6): after a failed statement, recovery stops at
    /// `;`, `}` **or the next statement keyword**, so a missing `;` does not
    /// swallow the statement that follows.
    ///
    /// `@ 1` fails item parsing inside the body (two E0002), which is the path
    /// that reaches `synchronize_stmt`; the `let` on the next line has no `;`
    /// between them, so an older recovery skipped it up to `let y = 2;`'s own
    /// terminator and the statement disappeared.
    #[test]
    fn statement_recovery_stops_at_the_next_statement_keyword() {
        let result =
            parse_text("function f(): void {\n    @ 1\n    let y = 2;\n    print(y);\n}\n");
        let errors: Vec<&str> = result.errors.iter().map(|e| e.code.as_str()).collect();
        // One diagnostic: the second one anchored at the same token (A01-10, P01.7.0).
        assert_eq!(errors, vec!["E0002"], "{:?}", result.errors);
        let Item::Fn(function) = &result.ast.items[0] else {
            panic!("expected a function item");
        };
        // `let y = 2;` and `print(y);` both survive the recovery.
        assert_eq!(function.body.stmts.len(), 2, "{:#?}", function.body.stmts);
        assert!(matches!(function.body.stmts[0].kind, StmtKind::Let { .. }));
        assert!(matches!(function.body.stmts[1].kind, StmtKind::Expr(_)));
    }

    #[test]
    fn parses_struct_literal_field_shorthand() {
        // Phase 01 rev 2 decision 12: `Position { x, y }` is `x: x` / `y: y`, the
        // shorthand and the explicit form mix, and the parser synthesises the value
        // (so `FieldInit.value` is `Some(Path)` for every parsed field).
        let result = parse_text("function f() { let p = Position { x, y: 3 }; }");
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        let Item::Fn(f) = &result.ast.items[0] else {
            panic!("expected a function item");
        };
        let StmtKind::Let {
            init: Some(init), ..
        } = &f.body.stmts[0].kind
        else {
            panic!("expected a `let` with an initializer");
        };
        let ExprKind::StructLit { fields, .. } = &init.kind else {
            panic!("expected a struct literal");
        };
        assert_eq!(fields.len(), 2);
        assert_eq!(fields[0].name.as_ref(), "x");
        assert_eq!(fields[1].name.as_ref(), "y");
        assert!(
            matches!(
                fields[0].value.as_ref().map(|v| &v.kind),
                Some(ExprKind::Path(name)) if name.as_ref() == "x"
            ),
            "the shorthand `x` must lower to the path `x`"
        );
        assert!(
            matches!(
                fields[1].value.as_ref().map(|v| &v.kind),
                Some(ExprKind::Literal(Literal::Int { .. }))
            ),
            "the explicit `y: 3` must keep its value"
        );
    }

    #[test]
    fn shorthand_is_not_read_at_the_head_of_a_for_iterable() {
        // `for x in xs { y }` is a loop whose body is the block `{ y }`: the head
        // `xs` must not be read as a shorthand struct literal.
        let result = parse_text("function f() { for x in xs { y } }");
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        let Item::Fn(f) = &result.ast.items[0] else {
            panic!("expected a function item");
        };
        let StmtKind::For { iter, body, .. } = &f.body.stmts[0].kind else {
            panic!("expected a `for`");
        };
        assert!(matches!(iter.kind, ExprKind::Path(_)));
        assert_eq!(body.stmts.len(), 1);
    }

    #[test]
    fn only_builtin_dimensions_force_named_arguments_to_be_constants() {
        for (name, arity) in [
            ("Matrix", 3),
            ("Mat", 3),
            ("Vec", 2),
            ("Simd", 2),
            ("mat", 3),
            ("vec", 2),
            ("simd", 2),
            ("AlignedPtr", 2),
        ] {
            let args = if arity == 3 { "T, R, C" } else { "T, N" };
            let result = parse_text(&format!("struct Holder {{ field: {name}<{args}> }}"));
            assert!(result.errors.is_empty(), "{:?}", result.errors);
            let Item::Struct(decl) = &result.ast.items[0] else {
                panic!()
            };
            let ast::TypeRefKind::Path { segments } = &decl.fields[0].ty.kind else {
                panic!()
            };
            let args = &segments[0].args;
            assert_eq!(args.len(), arity);
            for arg in &args[1..] {
                if matches!(name, "Matrix" | "Mat" | "Vec" | "Simd") {
                    // Keep symbolic arguments resolvable against the user's declaration.
                    assert!(matches!(arg.kind, ast::TypeRefKind::Path { .. }), "{name}");
                } else {
                    assert!(matches!(arg.kind, ast::TypeRefKind::Const(_)), "{name}");
                }
            }
        }
    }

    #[test]
    fn parses_const_generic_parameters() {
        // Phase 54 §2.2: a generic list may declare `const N: usize`; a plain
        // parameter carries no const type.
        let result = parse_text("function f<T, const N: usize>(x: T) {}");
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        let Item::Fn(f) = &result.ast.items[0] else {
            panic!("expected a function item");
        };
        assert_eq!(f.generics.len(), 2);
        assert!(f.generics[0].const_ty.is_none());
        assert_eq!(f.generics[1].name.as_ref(), "N");
        assert!(f.generics[1].const_ty.is_some());
        assert!(f.generics[1].bounds.is_empty());
        assert!(!f.generics[1].is_pack);
    }

    #[test]
    fn parses_if_let_and_write() {
        let result =
            parse_text("function f() { if (let write found = maybe) { found.name = \"x\"; } }");
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn parses_while_let_and_for() {
        let result = parse_text(
            "function f() { while (let item = queue.pop()) { process(item); } \
             for value of values { print(value); } for write v of xs { v.x = 1; } for i in xs { print(i); } }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn parses_parenthesized_if_let() {
        let result =
            parse_text("function f(maybe: User?) { if (let found = maybe) { consume(found); } }");
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn parses_parenthesized_while_let() {
        let result =
            parse_text("function f() { while (let item = queue.pop()) { process(item); } }");
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn conditional_bindings_build_if_let_and_while_let() {
        // Phase 46 rev 20: the parenthesized conditional bindings build the
        // `IfLet`/`WhileLet` nodes that lowering and checking share.
        let result = parse_text(
            "function f(maybe: User?) { if (let found = maybe) { consume(found); } \
             while (let item = queue.pop()) { process(item); } }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        let Item::Fn(f) = &result.ast.items[0] else {
            panic!("expected a function item");
        };
        assert!(matches!(f.body.stmts[0].kind, StmtKind::IfLet { .. }));
        assert!(matches!(f.body.stmts[1].kind, StmtKind::WhileLet { .. }));
    }

    #[test]
    fn unparenthesized_if_let_is_e0014_once_without_a_cascade() {
        // Phase 46 rev 20: the missing parentheses are one E0014; the binding
        // is still read, so the body parses and no second error follows.
        let result =
            parse_text("function f(maybe: User?) { if let found = maybe { consume(found); } }");
        let codes: Vec<&str> = result.errors.iter().map(|e| e.code.as_str()).collect();
        assert_eq!(codes, vec!["E0014"]);
        let Item::Fn(f) = &result.ast.items[0] else {
            panic!("expected a function item");
        };
        assert!(matches!(f.body.stmts[0].kind, StmtKind::IfLet { .. }));
    }

    #[test]
    fn unparenthesized_while_let_is_e0014_once_without_a_cascade() {
        let result = parse_text("function f() { while let item = queue.pop() { process(item); } }");
        let codes: Vec<&str> = result.errors.iter().map(|e| e.code.as_str()).collect();
        assert_eq!(codes, vec!["E0014"]);
        let Item::Fn(f) = &result.ast.items[0] else {
            panic!("expected a function item");
        };
        assert!(matches!(f.body.stmts[0].kind, StmtKind::WhileLet { .. }));
    }

    #[test]
    fn malformed_parenthesized_if_let_missing_paren_is_e0002() {
        let result = parse_text("function f(maybe: User?) { if (let found = maybe { } }");
        assert!(result.errors.iter().any(|e| e.code == "E0002"));
    }

    #[test]
    fn parses_leading_dot_variant_patterns() {
        // Phase 46 rev 10: `.Variant` (fieldless) and `.Variant(sub, …)`
        // (payload) parse to the same `PatKind::Enum` the bare form produces.
        let result = parse_text(
            "function f(c: Color, t: Token) { \
             match (c) { .Red => { }, .Green => { }, } \
             match (t) { .Word(s) => { }, .Number(n) => { }, } }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        let Item::Fn(f) = &result.ast.items[0] else {
            panic!("expected a function item");
        };
        let StmtKind::Match { arms, .. } = &f.body.stmts[0].kind else {
            panic!("expected a match");
        };
        assert!(
            matches!(arms[0].pat.kind, PatKind::Enum { ref args, .. } if args.is_empty()),
            "fieldless `.Red` should be a payload-free `PatKind::Enum`"
        );
        let StmtKind::Match { arms, .. } = &f.body.stmts[1].kind else {
            panic!("expected a match");
        };
        assert!(
            matches!(arms[0].pat.kind, PatKind::Enum { ref args, .. } if args.len() == 1),
            "`.Word(s)` should be a one-payload `PatKind::Enum`"
        );
    }

    #[test]
    fn parses_leading_dot_conditional_patterns() {
        // Phase 46 rev 10: the leading-`.` forms are accepted at the target
        // parenthesized conditional positions and the legacy shim.
        let result = parse_text(
            "function f(t: Token) { if (let .Word(s) = t) { print(s); } \
             while (let .Number(n) = t) { print(n); } }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        let Item::Fn(f) = &result.ast.items[0] else {
            panic!("expected a function item");
        };
        assert!(matches!(f.body.stmts[0].kind, StmtKind::IfLet { .. }));
        assert!(matches!(f.body.stmts[1].kind, StmtKind::WhileLet { .. }));
    }

    #[test]
    fn parses_ranges_and_slicing() {
        let result = parse_text(
            "function f() { let a = 0..10; let b = 0..=10; let c = ..5; let d = a[0..n]; }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn coalesce_is_right_associative() {
        // Phase 01 §5.2.3: `a ?? b ?? c` is `a ?? (b ?? c)`.
        let result = parse_text("function f() { let x = a ?? b ?? c; }");
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        let Item::Fn(f) = &result.ast.items[0] else {
            panic!("expected a function item");
        };
        let StmtKind::Let {
            init: Some(init), ..
        } = &f.body.stmts[0].kind
        else {
            panic!("expected a `let` with an initializer");
        };
        let ExprKind::Binary {
            op: BinOp::Coalesce,
            lhs,
            rhs,
        } = &init.kind
        else {
            panic!("expected the outer `??`");
        };
        assert!(matches!(&lhs.kind, ExprKind::Path(name) if name.as_ref() == "a"));
        let ExprKind::Binary {
            op: BinOp::Coalesce,
            lhs: inner_lhs,
            rhs: inner_rhs,
        } = &rhs.kind
        else {
            panic!("expected the right-nested `??`");
        };
        assert!(matches!(&inner_lhs.kind, ExprKind::Path(name) if name.as_ref() == "b"));
        assert!(matches!(&inner_rhs.kind, ExprKind::Path(name) if name.as_ref() == "c"));
    }

    #[test]
    fn coalesce_precedence_boundaries() {
        // `??` is weaker than `||` and stronger than `..`:
        //   a || b ?? c  -> (a || b) ?? c
        //   x ?? y..z    -> (x ?? y)..z
        //   a ?? b || c  -> a ?? (b || c)
        //   a && b ?? c  -> (a && b) ?? c
        //   x ?? (y..z)  -> a coalesce whose right operand is the range
        let result = parse_text(
            "function f() {\n\
             let a1 = a || b ?? c;\n\
             let r = x ?? y..z;\n\
             let a2 = a ?? b || c;\n\
             let a3 = a && b ?? c;\n\
             let parenthesized = x ?? (y..z);\n\
             }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        let Item::Fn(f) = &result.ast.items[0] else {
            panic!("expected a function item");
        };
        let init = |index: usize| -> &Expr {
            let StmtKind::Let {
                init: Some(init), ..
            } = &f.body.stmts[index].kind
            else {
                panic!("expected a `let` with an initializer");
            };
            init
        };

        let ExprKind::Binary {
            op: BinOp::Coalesce,
            lhs,
            rhs,
        } = &init(0).kind
        else {
            panic!("`a || b ?? c` must be a coalesce at the root");
        };
        assert!(
            matches!(lhs.kind, ExprKind::Binary { op: BinOp::Or, .. }),
            "`a || b` must be the left operand of `??`"
        );
        assert!(matches!(&rhs.kind, ExprKind::Path(name) if name.as_ref() == "c"));

        let ExprKind::Range {
            start: Some(start), ..
        } = &init(1).kind
        else {
            panic!("`x ?? y..z` must be a range at the root");
        };
        assert!(
            matches!(
                start.kind,
                ExprKind::Binary {
                    op: BinOp::Coalesce,
                    ..
                }
            ),
            "`x ?? y` must be the start of the range"
        );

        let ExprKind::Binary {
            op: BinOp::Coalesce,
            rhs,
            ..
        } = &init(2).kind
        else {
            panic!("`a ?? b || c` must be a coalesce at the root");
        };
        assert!(
            matches!(rhs.kind, ExprKind::Binary { op: BinOp::Or, .. }),
            "`b || c` must be the right operand of `??`"
        );

        let ExprKind::Binary {
            op: BinOp::Coalesce,
            lhs,
            ..
        } = &init(3).kind
        else {
            panic!("`a && b ?? c` must be a coalesce at the root");
        };
        assert!(
            matches!(lhs.kind, ExprKind::Binary { op: BinOp::And, .. }),
            "`a && b` must be the left operand of `??`"
        );

        let ExprKind::Binary {
            op: BinOp::Coalesce,
            rhs,
            ..
        } = &init(4).kind
        else {
            panic!("`x ?? (y..z)` must be a coalesce at the root");
        };
        assert!(
            matches!(rhs.kind, ExprKind::Range { .. }),
            "the parenthesized range must be the right operand of `??`"
        );
    }

    #[test]
    fn chained_range_errors() {
        let result = parse_text("function f() { let a = 0..1..2; }");
        assert!(result.errors.iter().any(|e| e.code == "E0006"));
    }

    #[test]
    fn for_move_is_e0010() {
        let result = parse_text("function f() { for move x of xs { } }");
        assert!(result.errors.iter().any(|e| e.code == "E0010"));
    }

    #[test]
    fn if_let_move_is_e0011() {
        let result = parse_text("function f() { if (let move x = y) { } }");
        assert!(result.errors.iter().any(|e| e.code == "E0011"));
    }

    #[test]
    fn pattern_move_in_match_is_e0011() {
        // Phase 28 I7: a consuming pattern is gated the same way at the
        // `match`-arm position.
        let result = parse_text("function f() { match (t) { .A(move s) => { } _ => { }, } }");
        assert!(
            result.errors.iter().any(|e| e.code == "E0011"),
            "{:?}",
            result.errors
        );
    }

    #[test]
    fn pattern_move_accepted_with_the_feature() {
        // Phase 28 I7: with `--partial-moves` the match-arm and conditional
        // consuming patterns parse without a gate diagnostic.
        let result = parse_text_with(
            "function f() { match (t) { .A(move s) => { } _ => { }, } if (let move x = y) { } }",
            ParseFeatures {
                partial_moves: true,
            },
        );
        assert!(
            !result.errors.iter().any(|e| e.code == "E0011"),
            "{:?}",
            result.errors
        );
    }

    #[test]
    fn partial_move_is_e0012() {
        let result = parse_text("function f() { let move name = user.name; }");
        assert!(result.errors.iter().any(|e| e.code == "E0012"));
    }

    #[test]
    fn projected_move_expr_is_e0012() {
        for text in [
            "function f() { let x = move(user.name); }",
            "function f() { move(user.name); }",
        ] {
            let result = parse_text(text);
            assert!(
                result.errors.iter().any(|e| e.code == "E0012"),
                "{text}: {:?}",
                result.errors
            );
        }
    }

    #[test]
    fn projected_move_is_accepted_with_the_feature() {
        let result = parse_text_with(
            "function f() { let move name = user.name; let x = move(user.name); }",
            ParseFeatures {
                partial_moves: true,
            },
        );
        assert!(
            !result.errors.iter().any(|e| e.code == "E0012"),
            "{:?}",
            result.errors
        );
    }

    #[test]
    fn c_style_for_is_e0013() {
        let result = parse_text("function f() { for (;;) { } }");
        assert!(result.errors.iter().any(|e| e.code == "E0013"));
    }

    #[test]
    fn parses_result_patterns_and_ok_err() {
        let result = parse_text(
            "function f() { let x = try load() else return; if (let Ok(data) = load()) { process(data); } let y = Ok(1); let z = Err(2); }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn parses_try_else_residual_forms() {
        let result = parse_text(
            "function f(): void {\n\
             let a = try load() else return;\n\
             let b = try load() else (let error) { log(error); return; };\n\
             let c = try load() else { 0 };\n\
             let d = try load() else 1;\n\
             }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    /// CR-lexer-03: one pass yields the trivia alongside the AST, so a
    /// formatter does not have to lex the file again.
    /// CR-lexer-04: a hard-reserved word in an identifier position says so
    /// instead of the generic "expected binding name", without admitting the
    /// word (which word may name a binding is a specification question).
    #[test]
    fn a_reserved_word_in_a_binding_position_names_itself() {
        // A word that starts a statement stays reserved as a binding name (K1 made `region` and the
        // other positional words ordinary names there).
        let result = parse_text("function main(): void { let match = 1; }");
        assert!(
            result.errors.iter().any(|e| e.code == "E0002"
                && e.message.contains("reserved word")
                && e.message.contains("match")),
            "{:?}",
            result.errors
        );
        let allowed = parse_text("function main(): void { let region = 1; }");
        assert!(allowed.errors.is_empty(), "{:?}", allowed.errors);
    }

    #[test]
    fn parse_result_carries_the_trivia() {
        let mut sm = SourceMap::new();
        let src = sm.add(
            "t.tn",
            "// leading
function main(): void {
    /* inner */ print(1);
}
",
        );
        let result = parse(&sm, src);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        assert_eq!(result.trivia.len(), 2, "{:?}", result.trivia);
        assert!(matches!(
            result.trivia[0].kind,
            lexer::TriviaKind::LineComment
        ));
        assert!(matches!(
            result.trivia[1].kind,
            lexer::TriviaKind::BlockComment
        ));
    }

    #[test]
    fn bare_try_is_e0315() {
        let result = parse_text("function f() { let x = try load(); }");
        assert!(result.errors.iter().any(|e| e.code == "E0315"));
        // CR-parser-08: recovery must not fabricate `else return`; the node is an
        // error node, so a consumer that ignores `errors` cannot see a program
        // the source does not state.
        let item = &result.ast.items[0];
        let body = match item {
            ast::Item::Fn(decl) => &decl.body,
            other => panic!("expected a function, got {other:?}"),
        };
        let stmt = &body.stmts[0];
        let init = match &stmt.kind {
            ast::StmtKind::Let { init, .. } => init.as_ref().expect("init"),
            other => panic!("expected a `let`, got {other:?}"),
        };
        assert!(
            matches!(init.kind, ast::ExprKind::Error),
            "expected an error node, got {:?}",
            init.kind
        );
    }

    #[test]
    fn parses_managed_binding() {
        let result = parse_text(
            "function f() { let managed state = State(); let managed read view = state; }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn move_requires_a_place_operand() {
        // Phase 01 §3.4 (P01.3.4.3): `move` targets a place.
        let result = parse_text("function f() { let x = move 5; }");
        assert!(
            result.errors.iter().any(|e| e.code == "E0002"),
            "{:?}",
            result.errors
        );
        let result = parse_text("function f(a: i32) { let x = move a; }");
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn break_and_continue_require_their_semicolon() {
        // Phase 01 §5.3: `break ';'` / `continue ';'`; `break 1;` is not a
        // value-carrying form and the terminator is mandatory.
        let result = parse_text("function f() { while (true) { break 1; } }");
        assert!(
            result.errors.iter().any(|e| e.code == "E0002"),
            "{:?}",
            result.errors
        );
        let result = parse_text("function f() { while (true) { continue } }");
        assert!(
            result.errors.iter().any(|e| e.code == "E0002"),
            "{:?}",
            result.errors
        );
        let result = parse_text("function f() { while (true) { break; continue; } }");
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn out_of_order_managed_access_emits_n2002() {
        // Phase 20 §5.2/§7: `let read managed x` is normalized (storage before
        // access) with the transition **N2002** note, not silently.
        let result = parse_text("function f() { let read managed view = state; }");
        assert_eq!(result.errors.len(), 1, "{:?}", result.errors);
        let note = &result.errors[0];
        assert_eq!(note.code, "N2002");
        assert_eq!(note.level, diag::Level::Note);
        assert!(!note.labels.is_empty(), "{note:?}");
    }

    #[test]
    fn canonical_managed_access_does_not_emit_n2002() {
        let result = parse_text("function f() { let managed read view = state; }");
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn two_access_modifiers_are_e0002() {
        // Phase 20 §5.2: one access slot. The second modifier is a syntax
        // error (E0002), not a silent "last one wins".
        for src in [
            "function f() { let read write x = 1; }",
            "function f() { let write read x = 1; }",
            "function f() { let read move x = 1; }",
            "function f() { let managed read write x = 1; }",
            "function f(read write x: i32): i32 { return x; }",
        ] {
            let result = parse_text(src);
            assert!(
                result.errors.iter().any(|e| e.code == "E0002"),
                "{src}: {:?}",
                result.errors
            );
            assert!(
                result.errors.iter().all(|e| e.code == "E0002"),
                "{src}: {:?}",
                result.errors
            );
        }
        // A single modifier (in either order with `managed`) still parses.
        for src in [
            "function f() { let read x = a; }",
            "function f() { let move x = a; }",
            "function f() { let managed write x = a; }",
            // The out-of-order form normalizes with N2002, but is not E0002.
            "function f() { let write managed x = a; }",
        ] {
            let result = parse_text(src);
            assert!(
                result.errors.iter().all(|e| e.code == "N2002"),
                "{src}: {:?}",
                result.errors
            );
        }
    }

    #[test]
    fn parses_optional_types() {
        let result = parse_text(
            "function findUser(id: i32): User? { return none; }\n\
             function nested(x: i32??): void { }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        // `i32??` is still `Optional(Optional(i32))`: the lexer's one-token
        // `??` is read as two optional markers in a type position.
        let Item::Fn(f) = &result.ast.items[1] else {
            panic!("expected the second function");
        };
        let TypeRefKind::Optional(outer) = &f.params[0].ty.kind else {
            panic!("expected an optional parameter");
        };
        assert!(
            matches!(outer.kind, TypeRefKind::Optional(_)),
            "expected a nested optional type"
        );
        assert_eq!(outer.span.hi.0 + 1, f.params[0].ty.span.hi.0);
    }

    #[test]
    fn parses_else_if() {
        let result = parse_text("function f() { if (a) { } else if (b) { } else { } }");
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn parses_closures() {
        let result = parse_text("function f() { let g = () => { return 1; }; let h = (x) => x; }");
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn parses_nested_template() {
        let result = parse_text("function f() { let s = `a${ `b${y}` }c`; }");
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn parses_interface_with_default_method() {
        let result = parse_text(
            "interface Display {\n\
             function display(read self): string;\n\
             function print(read self): void { print(self.display()); }\n\
             }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        assert_eq!(result.ast.items.len(), 1);
    }

    #[test]
    fn parses_interface_extends() {
        let result = parse_text(
            "interface Entity extends Printable, Serializable { function id(read self): u64; }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn parses_class_with_inheritance_and_modifiers() {
        let result = parse_text(
            "class User<T> extends Object implements Entity, Printable {\n\
             id: u64, name: string,\n\
             override function typeName(read self): string { return \"User\"; }\n\
             virtual function speak(read self): void { }\n\
             }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn parses_extend_block() {
        let result = parse_text(
            "extension User { function rename(write self, name: string): void { self.name = name; } }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn parses_extend_generic_method() {
        let result = parse_text(
            "extension Box {\n\
             function id<T>(read self, read x: T): T { return x; }\n\
             }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        let ast::Item::Extend(block) = &result.ast.items[0] else {
            panic!("expected an extension block");
        };
        assert_eq!(block.methods[0].generics.len(), 1);
        assert_eq!(block.methods[0].generics[0].name.as_ref(), "T");
        assert!(block.methods[0].where_clause.is_none());
    }

    #[test]
    fn parses_extend_generic_method_where() {
        let result = parse_text(
            "extension Box {\n\
             function pick<T>(read self, read x: T): T where T.Implements(Show) { return x; }\n\
             }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        let ast::Item::Extend(block) = &result.ast.items[0] else {
            panic!("expected an extension block");
        };
        assert!(block.methods[0].where_clause.is_some());
    }

    #[test]
    fn parses_interface_generic_method() {
        // Phase 48 I1-C rev 8: generic methods (and method `where`) are
        // permitted on interface declarations (§5.1 rule 4), matching `extension`.
        let result = parse_text(
            "interface I {\n\
             function m<T>(read self, read x: T): T where T.Implements(Show);\n\
             }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        let ast::Item::Interface(decl) = &result.ast.items[0] else {
            panic!("expected an interface");
        };
        assert_eq!(decl.methods[0].generics.len(), 1);
        assert_eq!(decl.methods[0].generics[0].name.as_ref(), "T");
        assert!(decl.methods[0].where_clause.is_some());
    }

    #[test]
    fn parses_class_generic_method() {
        // Phase 48 I1-C rev 8: generic methods (and method `where`) are
        // permitted on class declarations (§5.1 rule 4), matching `extension`.
        let result = parse_text(
            "class C {\n\
             v: i32,\n\
             function m<T>(read self, read x: T): T where T.Implements(Show) { return x; }\n\
             }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        let ast::Item::Class(decl) = &result.ast.items[0] else {
            panic!("expected a class");
        };
        let ast::ClassMember::Method(method) = &decl.members[1] else {
            panic!("expected a method member");
        };
        assert_eq!(method.generics.len(), 1);
        assert_eq!(method.generics[0].name.as_ref(), "T");
        assert!(method.where_clause.is_some());
    }

    #[test]
    fn parses_extend_block_generics() {
        let result = parse_text(
            "extension<T, U> Pair<T, U> {\n\
             function first(read self): T { return self.a; }\n\
             }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        let ast::Item::Extend(block) = &result.ast.items[0] else {
            panic!("expected an extension block");
        };
        assert_eq!(block.generics.len(), 2);
        assert_eq!(block.generics[0].name.as_ref(), "T");
        assert_eq!(block.generics[1].name.as_ref(), "U");
        assert!(block.where_clause.is_none());
    }

    #[test]
    fn parses_extend_block_where() {
        let result = parse_text(
            "extension<T: Show> Wrap<T> where T.Implements(Show) {\n\
             function render(read self): T { return self.value; }\n\
             }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        let ast::Item::Extend(block) = &result.ast.items[0] else {
            panic!("expected an extension block");
        };
        assert_eq!(block.generics.len(), 1);
        assert!(block.generics[0].bounds.len() == 1);
        assert!(block.where_clause.is_some());
    }

    #[test]
    fn parses_implements_block() {
        let result = parse_text(
            "User implements Printable, Serializable { function print(read self): void { } }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn parses_overload_group() {
        let result = parse_text(
            "function print_user(read value: User): void { }\n\
             function print = overload { print_user };",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn parses_imports_and_aliases() {
        let result = parse_text(
            "import a.b.c;\nimport a.b.c as x;\nimport a.b.C;\nimport a.b.C as X;\n\
             function f(): void { }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        match &result.ast.items[0] {
            Item::Import(decl) => {
                assert_eq!(decl.path.len(), 3);
                assert_eq!(decl.path[0].as_ref(), "a");
                assert_eq!(decl.path[2].as_ref(), "c");
                assert!(decl.alias.is_none());
            }
            other => panic!("expected import, got {other:?}"),
        }
        match &result.ast.items[1] {
            Item::Import(decl) => assert_eq!(decl.alias.as_ref().map(|s| s.as_ref()), Some("x")),
            other => panic!("expected import, got {other:?}"),
        }
        match &result.ast.items[3] {
            Item::Import(decl) => assert_eq!(decl.alias.as_ref().map(|s| s.as_ref()), Some("X")),
            other => panic!("expected import, got {other:?}"),
        }
    }

    /// Phase 49 §7.1: `import c "header.h" as name;` parses to a `CImport`.
    #[test]
    fn parses_integrated_c_import() {
        let result = parse_text("import c \"sqlite3.h\" as sqlite;\nfunction f(): void { }");
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        match &result.ast.items[0] {
            Item::CImport(decl) => {
                assert_eq!(decl.header, "sqlite3.h");
                assert_eq!(decl.alias.as_ref(), "sqlite");
            }
            other => panic!("expected `import c`, got {other:?}"),
        }
        // `import c` is not confused with an ordinary path import of `c`.
        let plain = parse_text("import c;\nfunction f(): void { }");
        assert!(plain.errors.is_empty(), "{:?}", plain.errors);
        assert!(matches!(plain.ast.items[0], Item::Import(_)));
    }

    /// Phase 49 §7.1/§9: a malformed provider clause is **E4923**.
    #[test]
    fn rejects_malformed_integrated_c_import() {
        let missing_as = parse_text("import c \"sqlite3.h\";\nfunction f(): void { }");
        assert!(
            missing_as.errors.iter().any(|d| d.code == "E4923"),
            "{:?}",
            missing_as.errors
        );

        let empty_header = parse_text("import c \"\" as sqlite;\nfunction f(): void { }");
        assert!(
            empty_header.errors.iter().any(|d| d.code == "E4923"),
            "{:?}",
            empty_header.errors
        );

        let reserved = parse_text("import c \"h.h\" as std;\nfunction f(): void { }");
        assert!(
            reserved.errors.iter().any(|d| d.code == "E4923"),
            "{:?}",
            reserved.errors
        );

        let duplicate_as = parse_text("import c \"h.h\" as a as b;\nfunction f(): void { }");
        assert!(
            duplicate_as.errors.iter().any(|d| d.code == "E4923"),
            "{:?}",
            duplicate_as.errors
        );
        assert!(
            !duplicate_as.errors.iter().any(|d| d.code == "E0002"),
            "duplicate `as` must not fall through to E0002: {:?}",
            duplicate_as.errors
        );
    }

    #[test]
    fn parses_exported_item() {
        let result = parse_text("export struct User { name: string }");
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        match &result.ast.items[0] {
            Item::Export(decl) => assert!(matches!(decl.item.as_ref(), Item::Struct(_))),
            other => panic!("expected export, got {other:?}"),
        }
    }

    #[test]
    fn parses_internal_item() {
        let result = parse_text("internal function helper(): i32 { return 1; }");
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        assert_eq!(result.ast.items[0].visibility(), Visibility::Package);
        match &result.ast.items[0] {
            Item::Internal(decl) => assert!(matches!(decl.item.as_ref(), Item::Fn(_))),
            other => panic!("expected internal, got {other:?}"),
        }
    }

    #[test]
    fn rejects_conflicting_visibility_e4431() {
        for src in [
            "internal export struct S { }",
            "export internal struct S { }",
            "internal import a.b;",
        ] {
            let result = parse_text(src);
            assert!(result.errors.iter().any(|e| e.code == "E4431"), "{src}");
        }
    }

    #[test]
    fn rejects_wildcard_import_e4315() {
        let result = parse_text("import a.*;");
        assert!(result.errors.iter().any(|e| e.code == "E4315"));
    }

    #[test]
    fn rejects_relative_import_e4316() {
        for src in ["import ../x;", "import ../../x;"] {
            let result = parse_text(src);
            assert!(result.errors.iter().any(|e| e.code == "E4316"), "{src}");
        }
    }

    #[test]
    fn rejects_string_module_path_e4302() {
        let result = parse_text("import \"a/b\";");
        assert!(result.errors.iter().any(|e| e.code == "E4302"));
    }

    #[test]
    fn rejects_invalid_module_segment_e4312() {
        for src in ["import my-file;", "import a..b;", "import a.;"] {
            let result = parse_text(src);
            assert!(result.errors.iter().any(|e| e.code == "E4312"), "{src}");
        }
    }

    /// S22 (Phase 43 §5.7): `export import a.b.Name;` is a re-export - one name,
    /// no alias, no group. The parser keeps the shape and marks the declaration;
    /// the refused shapes are E4306 here, and a module target is E4306 later
    /// (only the resolver knows whether the path names a module).
    #[test]
    fn export_import_is_a_one_name_re_export() {
        let result = parse_text("export import a.b.Name;");
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        match &result.ast.items[0] {
            Item::Import(decl) => {
                assert!(decl.exported);
                assert_eq!(decl.path.len(), 3);
                assert!(decl.alias.is_none());
            }
            other => panic!("expected an import, got {other:?}"),
        }
        // A plain import is not a re-export.
        let result = parse_text("import a.b.Name;");
        match &result.ast.items[0] {
            Item::Import(decl) => assert!(!decl.exported),
            other => panic!("expected an import, got {other:?}"),
        }
        for src in ["export import a.b.Name as P;", "export import a.b.{X, Y};"] {
            let result = parse_text(src);
            assert!(
                result.errors.iter().any(|e| e.code == "E4306"),
                "{src}: {:?}",
                result.errors
            );
        }
    }

    #[test]
    fn rejects_top_level_statement_e4314() {
        for src in [
            "function init(): void { }\ninit();",
            "if (true) { }",
            "while (true) { break; }",
            "print(1);",
            "42;",
            "move(x);",
        ] {
            let result = parse_text(src);
            assert!(result.errors.iter().any(|e| e.code == "E4314"), "{src}");
        }
    }

    #[test]
    fn parses_top_level_let_as_global() {
        let result = parse_text("let counter: i32 = 0;");
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        assert!(matches!(result.ast.items[0], Item::Global(_)));
    }

    #[test]
    fn parses_exported_global() {
        let result = parse_text("export let counter = 0;");
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        assert!(matches!(result.ast.items[0], Item::Export(_)));
        assert!(matches!(result.ast.items[0].unexport(), Item::Global(_)));
    }

    #[test]
    fn top_level_statement_recovery_keeps_following_items() {
        let result = parse_text("init();\nfunction f(): void { }");
        assert!(result.errors.iter().any(|e| e.code == "E4314"));
        assert_eq!(result.ast.items.len(), 1);
        assert!(matches!(result.ast.items[0], Item::Fn(_)));
    }

    #[test]
    fn implements_block_is_not_a_top_level_statement() {
        let result = parse_text("User implements Printable { }");
        assert!(!result.errors.iter().any(|e| e.code == "E4314"));
        assert!(matches!(result.ast.items[0], Item::Implements(_)));
    }

    #[test]
    fn parses_generic_bounds() {
        let result = parse_text("function render<T: Display + Debug>(read value: T): void { }");
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn recovers_after_error() {
        let result = parse_text("function f() { let = ; }\nfunction g() { }");
        assert!(!result.errors.is_empty());
        // The second function must still parse.
        assert_eq!(result.ast.items.len(), 2);
    }

    #[test]
    fn declaration_and_import_name_spans_are_exact() {
        let text = "import math.{Vector as Vec2};\n\
                    struct Point { x: i32 }\n\
                    enum Color { Red }\n\
                    function add(read a: i32): i32 {\n\
                        let sum = a;\n\
                        let (first, second) = (sum, a);\n\
                        return first;\n\
                    }\n";
        let result = parse_text(text);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        let text_of = |span: span::Span| &text[span.lo.to_usize()..span.hi.to_usize()];

        let import = result
            .ast
            .items
            .iter()
            .find_map(|item| match item {
                ast::Item::Import(decl) => Some(decl),
                _ => None,
            })
            .expect("import");
        assert_eq!(import.path.len(), 2);
        assert_eq!(import.segment_spans.len(), 2);
        assert_eq!(text_of(import.segment_spans[0]), "math");
        assert_eq!(text_of(import.segment_spans[1]), "Vector");
        assert_eq!(text_of(import.alias_span.expect("alias span")), "Vec2");

        let structure = result
            .ast
            .items
            .iter()
            .find_map(|item| match item {
                ast::Item::Struct(decl) => Some(decl),
                _ => None,
            })
            .expect("struct");
        assert_eq!(text_of(structure.name_span), "Point");
        assert_eq!(text_of(structure.fields[0].name_span), "x");

        let enumeration = result
            .ast
            .items
            .iter()
            .find_map(|item| match item {
                ast::Item::Enum(decl) => Some(decl),
                _ => None,
            })
            .expect("enum");
        assert_eq!(text_of(enumeration.name_span), "Color");
        assert_eq!(text_of(enumeration.variants[0].name_span), "Red");

        let function = result
            .ast
            .items
            .iter()
            .find_map(|item| match item {
                ast::Item::Fn(decl) => Some(decl),
                _ => None,
            })
            .expect("function");
        assert_eq!(text_of(function.name_span), "add");
        assert_eq!(text_of(function.params[0].name_span), "a");

        let mut let_names = Vec::new();
        let mut binding_names = Vec::new();
        for stmt in &function.body.stmts {
            if let ast::StmtKind::Let {
                placeholder_name,
                name_span,
                pat,
                ..
            } = &stmt.kind
            {
                if let Some(pat) = pat {
                    fn collect_bindings(pat: &ast::Pat, out: &mut Vec<(String, span::Span)>) {
                        match &pat.kind {
                            ast::PatKind::Binding {
                                name, name_span, ..
                            } => {
                                out.push((name.to_string(), *name_span));
                            }
                            ast::PatKind::Tuple(elems) => {
                                for elem in elems {
                                    collect_bindings(elem, out);
                                }
                            }
                            _ => {}
                        }
                    }
                    collect_bindings(pat, &mut binding_names);
                } else {
                    let_names.push((placeholder_name.to_string(), *name_span));
                }
            }
        }
        let sum_span = let_names
            .iter()
            .find(|(name, _)| name == "sum")
            .map(|(_, span)| *span)
            .expect("sum span");
        assert_eq!(text_of(sum_span), "sum");
        assert_eq!(binding_names.len(), 2);
        assert_eq!(text_of(binding_names[0].1), "first");
        assert_eq!(text_of(binding_names[1].1), "second");
    }

    #[test]
    fn member_name_spans_are_exact() {
        let text = "@frobnicate\n\
                    struct S { a: i32 }\n\
                    enum E { V { x: i32 }, W }\n\
                    function main(): void {\n\
                        let s = S { a: 1 };\n\
                        let v = E.V { x: 2 };\n\
                        let c = .W;\n\
                        match (v) { .W => {} }\n\
                    }\n";
        let result = parse_text(text);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        let text_of = |span: span::Span| &text[span.lo.to_usize()..span.hi.to_usize()];

        let structure = result
            .ast
            .items
            .iter()
            .find_map(|item| match item {
                ast::Item::Struct(decl) => Some(decl),
                _ => None,
            })
            .expect("struct");
        let attribute = structure.attributes.first().expect("attribute");
        assert_eq!(text_of(attribute.name_span), "frobnicate");

        let function = result
            .ast
            .items
            .iter()
            .find_map(|item| match item {
                ast::Item::Fn(decl) => Some(decl),
                _ => None,
            })
            .expect("function");

        let mut struct_name = None;
        let mut struct_field = None;
        let mut variant_name = None;
        let mut variant_field = None;
        let mut contextual_name = None;
        let mut pattern_variant = None;
        let mut pattern_dot = None;
        for stmt in &function.body.stmts {
            match &stmt.kind {
                ast::StmtKind::Let {
                    init: Some(init), ..
                } => match &init.kind {
                    ast::ExprKind::StructLit {
                        name_span, fields, ..
                    } => {
                        struct_name = Some(*name_span);
                        struct_field = fields.first().map(|field| field.name_span);
                    }
                    ast::ExprKind::VariantStructLit {
                        variant_span,
                        fields,
                        ..
                    } => {
                        variant_name = Some(*variant_span);
                        variant_field = fields.first().map(|field| field.name_span);
                    }
                    ast::ExprKind::ContextualVariant { name_span, .. } => {
                        contextual_name = Some(*name_span);
                    }
                    _ => {}
                },
                ast::StmtKind::Match { arms, .. } => {
                    if let ast::PatKind::Enum {
                        path_span,
                        dot_span,
                        ..
                    } = &arms[0].pat.kind
                    {
                        pattern_variant = Some(*path_span);
                        pattern_dot = *dot_span;
                    }
                }
                _ => {}
            }
        }

        assert_eq!(text_of(struct_name.expect("struct literal")), "S");
        assert_eq!(text_of(struct_field.expect("struct field")), "a");
        assert_eq!(text_of(variant_name.expect("variant literal")), "V");
        assert_eq!(text_of(variant_field.expect("variant field")), "x");
        assert_eq!(text_of(contextual_name.expect("contextual variant")), "W");
        assert_eq!(text_of(pattern_variant.expect("enum pattern")), "W");
        assert_eq!(text_of(pattern_dot.expect("pattern dot")), ".");
    }

    #[test]
    fn field_and_type_segment_name_spans_are_exact() {
        let text = "struct Row { cell: i32 }\nfunction main(): void {\n    let x = Row { cell: 1 };\n    let y: Row = x;\n    let z = y.cell;\n}\n";
        let result = parse_text(text);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        let main = result
            .ast
            .items
            .iter()
            .find_map(|item| match item {
                ast::Item::Fn(f) if f.name.as_ref() == "main" => Some(f),
                _ => None,
            })
            .expect("main");
        let mut field_span = None;
        let mut segment_span = None;
        for stmt in &main.body.stmts {
            let ast::StmtKind::Let { ty, init, .. } = &stmt.kind else {
                continue;
            };
            if let Some(init) = init {
                if let ast::ExprKind::Field { name_span, .. } = &init.kind {
                    field_span = Some(*name_span);
                }
            }
            if let Some(ty) = ty {
                if let ast::TypeRefKind::Path { segments } = &ty.kind {
                    segment_span = Some(segments[0].span);
                }
            }
        }
        let field = field_span.expect("field name span");
        let segment = segment_span.expect("type segment span");
        assert_eq!(&text[field.lo.to_usize()..field.hi.to_usize()], "cell");
        assert_eq!(&text[segment.lo.to_usize()..segment.hi.to_usize()], "Row");
    }
}
