//! Tokenizer cursor: token vocabulary and the scanning lexer (pure move from `lib.rs`).

use diag::Diagnostic;
use span::{BytePos, SourceId, SourceMap, Span};
use symbol::{sym, Symbol};

/// Reserved words. `Ok`/`Err` are not keywords: they are prelude constructor names (S01).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Keyword {
    Let,
    Read,
    Write,
    Move,
    Managed,
    Region,
    Parallel,
    Struct,
    Enum,
    Function,
    Match,
    Class,
    Interface,
    Extension,
    Extends,
    Implements,
    Virtual,
    Override,
    Overload,
    If,
    Else,
    Is,
    While,
    For,
    Of,
    In,
    Break,
    Continue,
    Return,
    Try,
    True,
    False,
    Where,
    When,
    Predicate,
    Const,
    Meta,
    Build,
    Import,
    Export,
}

impl Keyword {
    pub fn from_spelling(text: &str) -> Option<Keyword> {
        Some(match text {
            "let" => Keyword::Let,
            "read" => Keyword::Read,
            "write" => Keyword::Write,
            "move" => Keyword::Move,
            "managed" => Keyword::Managed,
            "region" => Keyword::Region,
            "parallel" => Keyword::Parallel,
            "struct" => Keyword::Struct,
            "enum" => Keyword::Enum,
            "function" => Keyword::Function,
            "match" => Keyword::Match,
            "class" => Keyword::Class,
            "interface" => Keyword::Interface,
            "extension" => Keyword::Extension,
            "extends" => Keyword::Extends,
            "implements" => Keyword::Implements,
            "virtual" => Keyword::Virtual,
            "override" => Keyword::Override,
            "overload" => Keyword::Overload,
            "if" => Keyword::If,
            "else" => Keyword::Else,
            "is" => Keyword::Is,
            "while" => Keyword::While,
            "for" => Keyword::For,
            "of" => Keyword::Of,
            "in" => Keyword::In,
            "break" => Keyword::Break,
            "continue" => Keyword::Continue,
            "return" => Keyword::Return,
            "try" => Keyword::Try,
            "true" => Keyword::True,
            "false" => Keyword::False,
            "where" => Keyword::Where,
            "when" => Keyword::When,
            "predicate" => Keyword::Predicate,
            "const" => Keyword::Const,
            "meta" => Keyword::Meta,
            "build" => Keyword::Build,
            "import" => Keyword::Import,
            "export" => Keyword::Export,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Keyword::Let => "let",
            Keyword::Read => "read",
            Keyword::Write => "write",
            Keyword::Move => "move",
            Keyword::Managed => "managed",
            Keyword::Region => "region",
            Keyword::Parallel => "parallel",
            Keyword::Struct => "struct",
            Keyword::Enum => "enum",
            Keyword::Function => "function",
            Keyword::Match => "match",
            Keyword::Class => "class",
            Keyword::Interface => "interface",
            Keyword::Extension => "extension",
            Keyword::Extends => "extends",
            Keyword::Implements => "implements",
            Keyword::Virtual => "virtual",
            Keyword::Override => "override",
            Keyword::Overload => "overload",
            Keyword::If => "if",
            Keyword::Else => "else",
            Keyword::Is => "is",
            Keyword::While => "while",
            Keyword::For => "for",
            Keyword::Of => "of",
            Keyword::In => "in",
            Keyword::Break => "break",
            Keyword::Continue => "continue",
            Keyword::Return => "return",
            Keyword::Try => "try",
            Keyword::True => "true",
            Keyword::False => "false",
            Keyword::Where => "where",
            Keyword::When => "when",
            Keyword::Predicate => "predicate",
            Keyword::Const => "const",
            Keyword::Meta => "meta",
            Keyword::Build => "build",
            Keyword::Import => "import",
            Keyword::Export => "export",
        }
    }
}

/// Punctuation (including the lone `_` wildcard token).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Punct {
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Colon,
    Semi,
    Dot,
    Arrow,
    FatArrow,
    Question,
    QuestionQuestion,
    Eq,
    EqEq,
    NotEq,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    PercentEq,
    AmpEq,
    PipeEq,
    CaretEq,
    ShlEq,
    ShrEq,
    Lt,
    Le,
    Gt,
    Ge,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Amp,
    AmpAmp,
    Pipe,
    PipePipe,
    Caret,
    Tilde,
    Bang,
    At,
    Shl,
    Shr,
    Underscore,
    DotDot,
    DotDotDot,
    DotDotEq,
}

impl Punct {
    pub fn as_str(self) -> &'static str {
        match self {
            Punct::LParen => "(",
            Punct::RParen => ")",
            Punct::LBrace => "{",
            Punct::RBrace => "}",
            Punct::LBracket => "[",
            Punct::RBracket => "]",
            Punct::Comma => ",",
            Punct::Colon => ":",
            Punct::Semi => ";",
            Punct::Dot => ".",
            Punct::Arrow => "->",
            Punct::FatArrow => "=>",
            Punct::Question => "?",
            Punct::QuestionQuestion => "??",
            Punct::Eq => "=",
            Punct::EqEq => "==",
            Punct::NotEq => "!=",
            Punct::PlusEq => "+=",
            Punct::MinusEq => "-=",
            Punct::StarEq => "*=",
            Punct::SlashEq => "/=",
            Punct::PercentEq => "%=",
            Punct::AmpEq => "&=",
            Punct::PipeEq => "|=",
            Punct::CaretEq => "^=",
            Punct::ShlEq => "<<=",
            Punct::ShrEq => ">>=",
            Punct::Lt => "<",
            Punct::Le => "<=",
            Punct::Gt => ">",
            Punct::Ge => ">=",
            Punct::Plus => "+",
            Punct::Minus => "-",
            Punct::Star => "*",
            Punct::Slash => "/",
            Punct::Percent => "%",
            Punct::Amp => "&",
            Punct::AmpAmp => "&&",
            Punct::Pipe => "|",
            Punct::PipePipe => "||",
            Punct::Caret => "^",
            Punct::Tilde => "~",
            Punct::Bang => "!",
            Punct::At => "@",
            Punct::Shl => "<<",
            Punct::Shr => ">>",
            Punct::Underscore => "_",
            Punct::DotDot => "..",
            Punct::DotDotDot => "...",
            Punct::DotDotEq => "..=",
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum TokenKind {
    Keyword(Keyword),
    Ident(Symbol),
    IntLit { raw: String, base: u32 },
    FloatLit(String),
    StrLit(String),
    CharLit(char),
    TemplateStart,
    TemplateText(String),
    TemplateExprStart,
    TemplateExprEnd,
    TemplateEnd,
    Punct(Punct),
    Eof,
    Invalid,
}

impl TokenKind {
    /// Best-effort spelling, used by `--emit-tokens` and error messages.
    pub fn describe(&self) -> String {
        match self {
            TokenKind::Keyword(k) => format!("`{}`", k.as_str()),
            TokenKind::Ident(s) => format!("identifier `{s}`"),
            TokenKind::IntLit { raw, .. } => format!("integer literal `{raw}`"),
            TokenKind::FloatLit(raw) => format!("float literal `{raw}`"),
            TokenKind::StrLit(_) => "string literal".to_string(),
            TokenKind::CharLit(_) => "character literal".to_string(),
            TokenKind::TemplateStart => "`` ` ``".to_string(),
            TokenKind::TemplateText(t) => format!("template text `{t}`"),
            TokenKind::TemplateExprStart => "`${{`".to_string(),
            TokenKind::TemplateExprEnd => "`}`".to_string(),
            TokenKind::TemplateEnd => "`` ` ``".to_string(),
            TokenKind::Punct(p) => format!("`{}`", p.as_str()),
            TokenKind::Eof => "end of file".to_string(),
            TokenKind::Invalid => "invalid token".to_string(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TriviaKind {
    LineComment,
    BlockComment,
}

#[derive(Clone, Debug)]
pub struct Trivia {
    pub kind: TriviaKind,
    pub span: Span,
}

/// The output of lexing a single file.
pub struct LexResult {
    pub tokens: Vec<Token>,
    pub trivia: Vec<Trivia>,
    pub errors: Vec<Diagnostic>,
}

/// Lexes the file identified by `src` in `sm`.
pub fn lex(sm: &SourceMap, src: SourceId) -> LexResult {
    let text = sm.file(src).text();
    let mut lexer = Lexer::new(text, src);
    lexer.run();
    LexResult {
        tokens: lexer.tokens,
        trivia: lexer.trivia,
        errors: lexer.errors,
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Mode {
    Normal,
    Template {
        interp_depth: usize,
        /// Byte offset of the opening backtick, so an unterminated literal is
        /// reported there and not at end of file (CR-lexer-02).
        start: usize,
    },
}

pub(crate) struct Lexer<'a> {
    pub(crate) text: &'a str,
    pub(crate) bytes: &'a [u8],
    pub(crate) pos: usize,
    pub(crate) src: SourceId,
    pub(crate) tokens: Vec<Token>,
    pub(crate) trivia: Vec<Trivia>,
    pub(crate) errors: Vec<Diagnostic>,
    pub(crate) modes: Vec<Mode>,
}

impl<'a> Lexer<'a> {
    pub(crate) fn new(text: &'a str, src: SourceId) -> Lexer<'a> {
        Lexer {
            text,
            bytes: text.as_bytes(),
            pos: 0,
            src,
            tokens: Vec::new(),
            trivia: Vec::new(),
            errors: Vec::new(),
            modes: vec![Mode::Normal],
        }
    }

    pub(crate) fn run(&mut self) {
        while self.pos < self.bytes.len() {
            match *self.modes.last().unwrap() {
                Mode::Normal => self.lex_normal(),
                Mode::Template { .. } => self.lex_template_text(),
            }
        }
        // Report any unterminated template literals.
        let pos = self.pos as u32;
        let modes = std::mem::take(&mut self.modes);
        for mode in modes {
            if let Mode::Template { start, .. } = mode {
                self.errors.push(
                    Diagnostic::error("E0003", "unterminated template literal").with_primary(
                        Span::new(self.src, BytePos(start as u32), BytePos(pos)),
                        "template starts here and is never closed",
                    ),
                );
            }
        }
        self.modes = vec![Mode::Normal];
        self.push(TokenKind::Eof, self.pos, self.pos);
    }

    // -- helpers -----------------------------------------------------------

    pub(crate) fn peek(&self, offset: usize) -> Option<u8> {
        self.bytes.get(self.pos + offset).copied()
    }

    pub(crate) fn span(&self, start: usize, end: usize) -> Span {
        Span::new(self.src, BytePos(start as u32), BytePos(end as u32))
    }

    pub(crate) fn push(&mut self, kind: TokenKind, start: usize, end: usize) {
        let span = self.span(start, end);
        self.tokens.push(Token { kind, span });
    }

    /// Index of the nearest enclosing template frame, if any.
    pub(crate) fn template_index(&self) -> Option<usize> {
        self.modes
            .iter()
            .rposition(|m| matches!(m, Mode::Template { .. }))
    }

    pub(crate) fn inside_interpolation(&self) -> bool {
        // Top is Normal and a template frame sits somewhere below.
        matches!(self.modes.last(), Some(Mode::Normal)) && self.template_index().is_some()
    }

    pub(crate) fn bump_interp_depth(&mut self) {
        if let Some(idx) = self.template_index() {
            if let Mode::Template { interp_depth, .. } = &mut self.modes[idx] {
                *interp_depth += 1;
            }
        }
    }

    pub(crate) fn current_interp_depth(&self) -> usize {
        self.template_index()
            .and_then(|idx| match self.modes[idx] {
                Mode::Template { interp_depth, .. } => Some(interp_depth),
                _ => None,
            })
            .unwrap_or(0)
    }

    // -- normal mode -------------------------------------------------------

    pub(crate) fn lex_normal(&mut self) {
        let b = self.bytes[self.pos];
        match b {
            b' ' | b'\t' | b'\r' | b'\n' => {
                self.pos += 1;
                return;
            }
            _ => {}
        }

        // Comments.
        if b == b'/' && self.peek(1) == Some(b'/') {
            self.lex_line_comment();
            return;
        }
        if b == b'/' && self.peek(1) == Some(b'*') {
            self.lex_block_comment();
            return;
        }

        // Template literal start.
        if b == b'`' {
            let start = self.pos;
            self.pos += 1;
            self.push(TokenKind::TemplateStart, start, self.pos);
            self.modes.push(Mode::Template {
                interp_depth: 0,
                start,
            });
            return;
        }

        // Strings and chars.
        if b == b'"' {
            self.lex_string();
            return;
        }
        if b == b'\'' {
            self.lex_char();
            return;
        }

        // Interpolation braces must be handled before punctuation so that the
        // closing `}` of `${ ... }` terminates the interpolation.
        if b == b'{' && self.inside_interpolation() {
            let start = self.pos;
            self.bump_interp_depth();
            self.pos += 1;
            self.push(TokenKind::Punct(Punct::LBrace), start, self.pos);
            return;
        }
        if b == b'}' && self.inside_interpolation() {
            let start = self.pos;
            if self.current_interp_depth() == 0 {
                self.pos += 1;
                self.push(TokenKind::TemplateExprEnd, start, self.pos);
                // Pop the interpolation's Normal mode, returning to template text.
                self.modes.pop();
            } else {
                if let Some(idx) = self.template_index() {
                    if let Mode::Template { interp_depth, .. } = &mut self.modes[idx] {
                        *interp_depth -= 1;
                    }
                }
                self.pos += 1;
                self.push(TokenKind::Punct(Punct::RBrace), start, self.pos);
            }
            return;
        }

        // Identifiers, keywords, and the lone underscore.
        if b.is_ascii_alphabetic() || b == b'_' {
            self.lex_ident();
            return;
        }

        // Numbers.
        if b.is_ascii_digit() {
            self.lex_number();
            return;
        }

        // Punctuation.
        if self.lex_punct() {
            return;
        }

        // Unknown byte: consume one UTF-8 character and report.
        let start = self.pos;
        let mut end = self.pos + 1;
        while end < self.bytes.len() && (self.bytes[end] & 0b1100_0000) == 0b1000_0000 {
            end += 1;
        }
        let ch = self.text[start..end].chars().next().unwrap_or('\u{FFFD}');
        self.pos = end;
        self.error_span(
            "E0001",
            &format!("unexpected character `{ch}`"),
            start,
            end,
            "not a valid TypedNative token",
        );
        self.push(TokenKind::Invalid, start, end);
    }

    pub(crate) fn lex_line_comment(&mut self) {
        let start = self.pos;
        while self.pos < self.bytes.len() && self.bytes[self.pos] != b'\n' {
            self.pos += 1;
        }
        self.trivia.push(Trivia {
            kind: TriviaKind::LineComment,
            span: self.span(start, self.pos),
        });
    }

    pub(crate) fn lex_block_comment(&mut self) {
        let start = self.pos;
        self.pos += 2;
        let mut depth = 1usize;
        while self.pos < self.bytes.len() && depth > 0 {
            if self.bytes[self.pos] == b'/' && self.peek(1) == Some(b'*') {
                depth += 1;
                self.pos += 2;
            } else if self.bytes[self.pos] == b'*' && self.peek(1) == Some(b'/') {
                depth -= 1;
                self.pos += 2;
            } else {
                self.pos += 1;
            }
        }
        if depth > 0 {
            self.error_span(
                "E0003",
                "unterminated block comment",
                start,
                self.pos,
                "comment starts here",
            );
        }
        self.trivia.push(Trivia {
            kind: TriviaKind::BlockComment,
            span: self.span(start, self.pos),
        });
    }

    pub(crate) fn lex_ident(&mut self) {
        let start = self.pos;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b.is_ascii_alphanumeric() || b == b'_' {
                self.pos += 1;
            } else {
                break;
            }
        }
        let text = &self.text[start..self.pos];
        if text == "_" {
            // `_` alone is the wildcard token.
            let end = self.pos;
            self.tokens.push(Token {
                kind: TokenKind::Punct(Punct::Underscore),
                span: self.span(start, end),
            });
            return;
        }
        let kind = match Keyword::from_spelling(text) {
            Some(keyword) => TokenKind::Keyword(keyword),
            None => TokenKind::Ident(sym(text)),
        };
        let end = self.pos;
        self.push(kind, start, end);
    }

    pub(crate) fn lex_number(&mut self) {
        let start = self.pos;
        let mut base = 10u32;

        if self.bytes[self.pos] == b'0' {
            match self.peek(1) {
                Some(b'x') | Some(b'X') => {
                    base = 16;
                    self.pos += 2;
                    self.lex_radix_digits(base, start, "hexadecimal", "0x");
                    let raw = self.text[start..self.pos].to_string();
                    self.finish_int(start, raw, base);
                    return;
                }
                Some(b'o') | Some(b'O') => {
                    base = 8;
                    self.pos += 2;
                    self.lex_radix_digits(base, start, "octal", "0o");
                    let raw = self.text[start..self.pos].to_string();
                    self.finish_int(start, raw, base);
                    return;
                }
                Some(b'b') | Some(b'B') => {
                    base = 2;
                    self.pos += 2;
                    self.lex_radix_digits(base, start, "binary", "0b");
                    let raw = self.text[start..self.pos].to_string();
                    self.finish_int(start, raw, base);
                    return;
                }
                _ => {}
            }
        }

        let mut well_formed = self.consume_digits(10);
        let mut is_float = false;

        // A fractional part is only recognized when the `.` is not the start
        // of a `..`/`..=` range.
        if self.bytes.get(self.pos) == Some(&b'.')
            && self.peek(1) != Some(b'.')
            && self.peek(1).map(|b| b.is_ascii_digit()).unwrap_or(false)
        {
            is_float = true;
            self.pos += 1;
            well_formed &= self.consume_digits(10);
        }

        // Exponent.
        if matches!(self.bytes.get(self.pos), Some(b'e') | Some(b'E')) {
            is_float = true;
            self.pos += 1;
            if matches!(self.bytes.get(self.pos), Some(b'+') | Some(b'-')) {
                self.pos += 1;
            }
            let digits_start = self.pos;
            well_formed &= self.consume_digits(10);
            if self.pos == digits_start {
                well_formed = false;
            }
        }

        if !well_formed {
            self.error_span(
                "E0004",
                "malformed numeric literal",
                start,
                self.pos,
                "expected a digit sequence with `_` separators between digits",
            );
        }

        let raw = self.text[start..self.pos].to_string();
        if is_float {
            let end = self.pos;
            self.tokens.push(Token {
                kind: TokenKind::FloatLit(raw),
                span: self.span(start, end),
            });
        } else {
            self.finish_int(start, raw, 10);
            let _ = base;
        }
    }

    /// Consumes the digit run after a radix prefix, diagnosing an empty run or
    /// a digit out of range for the base (`E0005`).
    pub(crate) fn lex_radix_digits(&mut self, base: u32, start: usize, name: &str, prefix: &str) {
        let before = self.pos;
        let separators_ok = self.consume_digits(base);
        if !separators_ok {
            self.error_span(
                "E0004",
                "malformed numeric literal",
                start,
                self.pos,
                "a `_` separator must sit between digits",
            );
        }
        if self.pos == before {
            self.error_span(
                "E0005",
                &format!("expected {name} digits after `{prefix}`"),
                start,
                self.pos,
                "no digits",
            );
            return;
        }
        if let Some(b) = self.bytes.get(self.pos).copied() {
            if b.is_ascii_alphanumeric() {
                self.error_span(
                    "E0005",
                    &format!("digit is out of range for a {name} literal"),
                    self.pos,
                    self.pos + 1,
                    "invalid digit",
                );
            }
        }
    }

    /// Consumes a digit run, treating `_` as a separator **only between
    /// digits** (P01.5.1.2). Returns `false` when a separator is not between
    /// digits (`1_`, `_1`, `0x_`); the caller reports E0004. An empty run is not
    /// malformed by itself: the radix callers diagnose "no digits" separately.
    pub(crate) fn consume_digits(&mut self, base: u32) -> bool {
        let mut separators_ok = true;
        let mut previous_was_digit = false;
        let mut trailing_separator = false;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            let digit = match b {
                b'0'..=b'9' => (b - b'0') as u32,
                b'a'..=b'f' => (b - b'a') as u32 + 10,
                b'A'..=b'F' => (b - b'A') as u32 + 10,
                b'_' => {
                    if !previous_was_digit {
                        separators_ok = false;
                    }
                    self.pos += 1;
                    previous_was_digit = false;
                    trailing_separator = true;
                    continue;
                }
                _ => break,
            };
            if digit < base {
                self.pos += 1;
                previous_was_digit = true;
                trailing_separator = false;
            } else {
                break;
            }
        }
        // A trailing separator (`1_`) is as malformed as a leading one.
        if trailing_separator {
            separators_ok = false;
        }
        separators_ok
    }

    pub(crate) fn finish_int(&mut self, start: usize, raw: String, base: u32) {
        let end = self.pos;
        self.tokens.push(Token {
            kind: TokenKind::IntLit { raw, base },
            span: self.span(start, end),
        });
    }

    pub(crate) fn lex_string(&mut self) {
        let start = self.pos;
        self.pos += 1;
        let mut value = String::new();
        loop {
            if self.pos >= self.bytes.len() {
                self.error_span(
                    "E0003",
                    "unterminated string literal",
                    start,
                    self.pos,
                    "string starts here",
                );
                break;
            }
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                break;
            }
            if b == b'\\' {
                if let Some(ch) = self.lex_escape() {
                    value.push(ch);
                }
                continue;
            }
            // Copy one UTF-8 character.
            let ch_start = self.pos;
            let mut ch_end = self.pos + 1;
            while ch_end < self.bytes.len() && (self.bytes[ch_end] & 0b1100_0000) == 0b1000_0000 {
                ch_end += 1;
            }
            if let Some(ch) = self.text[ch_start..ch_end].chars().next() {
                value.push(ch);
            }
            self.pos = ch_end;
        }
        let end = self.pos;
        self.tokens.push(Token {
            kind: TokenKind::StrLit(value),
            span: self.span(start, end),
        });
    }

    /// Consumes the escape sequence starting at the backslash. Returns the
    /// escaped character, or `None` if the escape was invalid (an error is
    /// reported).
    pub(crate) fn lex_escape(&mut self) -> Option<char> {
        let start = self.pos;
        self.pos += 1; // backslash
        let b = *self.bytes.get(self.pos)?;
        self.pos += 1;
        let ch = match b {
            b'n' => '\n',
            b't' => '\t',
            b'r' => '\r',
            b'0' => '\0',
            b'\\' => '\\',
            b'\'' => '\'',
            b'"' => '"',
            b'`' => '`',
            b'$' => '$',
            b'x' => {
                // CR-lexer-01: `\x` requires exactly two hex digits. A missing
                // digit used to propagate `None` out of `lex_escape` with no
                // diagnostic (`hex_digit()?`), so `"\xZZ"` lexed as `"ZZ"` and
                // the file was accepted. Report **E0005** and leave `pos` at the
                // offending byte (`hex_digit` does not advance on failure).
                let hi = match self.hex_digit() {
                    Some(digit) => digit,
                    None => {
                        self.error_span(
                            "E0005",
                            "invalid escape sequence `\\x`: expected two hex digits",
                            start,
                            self.pos,
                            "invalid escape",
                        );
                        return None;
                    }
                };
                let lo = match self.hex_digit() {
                    Some(digit) => digit,
                    None => {
                        self.error_span(
                            "E0005",
                            "invalid escape sequence `\\x`: expected two hex digits",
                            start,
                            self.pos,
                            "invalid escape",
                        );
                        return None;
                    }
                };
                (hi * 16 + lo) as u8 as char
            }
            b'u' => return self.lex_unicode_escape(start),
            other => {
                self.error_span(
                    "E0005",
                    &format!("invalid escape sequence `\\{}`", other as char),
                    start,
                    self.pos,
                    "invalid escape",
                );
                return None;
            }
        };
        Some(ch)
    }

    pub(crate) fn lex_unicode_escape(&mut self, start: usize) -> Option<char> {
        if self.bytes.get(self.pos) != Some(&b'{') {
            self.error_span(
                "E0005",
                "invalid unicode escape",
                start,
                self.pos,
                "expected `{`",
            );
            return None;
        }
        self.pos += 1;
        let mut value: u32 = 0;
        let mut digits = 0;
        while let Some(b) = self.bytes.get(self.pos).copied() {
            if b == b'}' {
                self.pos += 1;
                break;
            }
            let digit = match b {
                b'0'..=b'9' => (b - b'0') as u32,
                b'a'..=b'f' => (b - b'a') as u32 + 10,
                b'A'..=b'F' => (b - b'A') as u32 + 10,
                _ => break,
            };
            value = value.saturating_mul(16).saturating_add(digit);
            digits += 1;
            self.pos += 1;
        }
        if digits == 0 {
            self.error_span(
                "E0005",
                "empty unicode escape",
                start,
                self.pos,
                "invalid escape",
            );
            return None;
        }
        match char::from_u32(value) {
            Some(ch) => Some(ch),
            None => {
                self.error_span(
                    "E0005",
                    "invalid unicode code point",
                    start,
                    self.pos,
                    "invalid escape",
                );
                None
            }
        }
    }

    pub(crate) fn hex_digit(&mut self) -> Option<u32> {
        let b = *self.bytes.get(self.pos)?;
        let digit = match b {
            b'0'..=b'9' => (b - b'0') as u32,
            b'a'..=b'f' => (b - b'a') as u32 + 10,
            b'A'..=b'F' => (b - b'A') as u32 + 10,
            _ => return None,
        };
        self.pos += 1;
        Some(digit)
    }

    pub(crate) fn lex_char(&mut self) {
        let start = self.pos;
        self.pos += 1; // opening quote
        let value = if self.bytes.get(self.pos) == Some(&b'\\') {
            self.lex_escape()
        } else if self.pos < self.bytes.len() {
            let ch_start = self.pos;
            let mut ch_end = self.pos + 1;
            while ch_end < self.bytes.len() && (self.bytes[ch_end] & 0b1100_0000) == 0b1000_0000 {
                ch_end += 1;
            }
            self.pos = ch_end;
            self.text[ch_start..ch_end].chars().next()
        } else {
            None
        };

        if self.bytes.get(self.pos) != Some(&b'\'') {
            self.error_span(
                "E0004",
                "malformed character literal",
                start,
                self.pos.min(self.bytes.len()),
                "expected closing `'`",
            );
            self.push(TokenKind::Invalid, start, self.pos);
            return;
        }
        self.pos += 1;
        let end = self.pos;
        match value {
            Some(ch) => self.push(TokenKind::CharLit(ch), start, end),
            None => {
                self.error_span(
                    "E0004",
                    "empty character literal",
                    start,
                    end,
                    "expected a character",
                );
                self.push(TokenKind::Invalid, start, end);
            }
        }
    }

    /// Matches the longest punctuation. Returns `true` if one was consumed.
    pub(crate) fn lex_punct(&mut self) -> bool {
        let start = self.pos;
        let bytes = self.bytes;
        let b0 = bytes[start];
        let b1 = self.peek(1);
        let b2 = self.peek(2);

        // Three-character forms.
        if b0 == b'.' && b1 == Some(b'.') && b2 == Some(b'=') {
            self.pos += 3;
            self.push(TokenKind::Punct(Punct::DotDotEq), start, self.pos);
            return true;
        }
        if b0 == b'<' && b1 == Some(b'<') && b2 == Some(b'=') {
            self.pos += 3;
            self.push(TokenKind::Punct(Punct::ShlEq), start, self.pos);
            return true;
        }
        if b0 == b'>' && b1 == Some(b'>') && b2 == Some(b'=') {
            self.pos += 3;
            self.push(TokenKind::Punct(Punct::ShrEq), start, self.pos);
            return true;
        }
        if b0 == b'.' && b1 == Some(b'.') && b2 == Some(b'.') {
            self.pos += 3;
            self.push(TokenKind::Punct(Punct::DotDotDot), start, self.pos);
            return true;
        }

        // Two-character forms.
        let two = match (b0, b1) {
            (b'=', Some(b'=')) => Some(Punct::EqEq),
            (b'!', Some(b'=')) => Some(Punct::NotEq),
            (b'+', Some(b'=')) => Some(Punct::PlusEq),
            (b'-', Some(b'=')) => Some(Punct::MinusEq),
            (b'*', Some(b'=')) => Some(Punct::StarEq),
            (b'/', Some(b'=')) => Some(Punct::SlashEq),
            (b'%', Some(b'=')) => Some(Punct::PercentEq),
            (b'&', Some(b'=')) => Some(Punct::AmpEq),
            (b'|', Some(b'=')) => Some(Punct::PipeEq),
            (b'^', Some(b'=')) => Some(Punct::CaretEq),
            (b'<', Some(b'=')) => Some(Punct::Le),
            (b'>', Some(b'=')) => Some(Punct::Ge),
            (b'&', Some(b'&')) => Some(Punct::AmpAmp),
            (b'|', Some(b'|')) => Some(Punct::PipePipe),
            (b'<', Some(b'<')) => Some(Punct::Shl),
            (b'>', Some(b'>')) => Some(Punct::Shr),
            (b'-', Some(b'>')) => Some(Punct::Arrow),
            (b'=', Some(b'>')) => Some(Punct::FatArrow),
            (b'?', Some(b'?')) => Some(Punct::QuestionQuestion),
            (b'.', Some(b'.')) => Some(Punct::DotDot),
            _ => None,
        };
        if let Some(punct) = two {
            self.pos += 2;
            self.push(TokenKind::Punct(punct), start, self.pos);
            return true;
        }

        // One-character forms.
        let one = match b0 {
            b'(' => Some(Punct::LParen),
            b')' => Some(Punct::RParen),
            b'{' => Some(Punct::LBrace),
            b'}' => Some(Punct::RBrace),
            b'[' => Some(Punct::LBracket),
            b']' => Some(Punct::RBracket),
            b',' => Some(Punct::Comma),
            b':' => Some(Punct::Colon),
            b';' => Some(Punct::Semi),
            b'.' => Some(Punct::Dot),
            b'?' => Some(Punct::Question),
            b'=' => Some(Punct::Eq),
            b'<' => Some(Punct::Lt),
            b'>' => Some(Punct::Gt),
            b'+' => Some(Punct::Plus),
            b'-' => Some(Punct::Minus),
            b'*' => Some(Punct::Star),
            b'/' => Some(Punct::Slash),
            b'%' => Some(Punct::Percent),
            b'&' => Some(Punct::Amp),
            b'|' => Some(Punct::Pipe),
            b'^' => Some(Punct::Caret),
            b'~' => Some(Punct::Tilde),
            b'!' => Some(Punct::Bang),
            b'@' => Some(Punct::At),
            _ => None,
        };
        if let Some(punct) = one {
            self.pos += 1;
            self.push(TokenKind::Punct(punct), start, self.pos);
            return true;
        }
        false
    }

    // -- template mode -----------------------------------------------------

    pub(crate) fn lex_template_text(&mut self) {
        let start = self.pos;
        let mut text = String::new();
        loop {
            if self.pos >= self.bytes.len() {
                if !text.is_empty() {
                    let end = self.pos;
                    self.push(TokenKind::TemplateText(text), start, end);
                }
                // Unterminated template is reported in `run`.
                return;
            }
            let b = self.bytes[self.pos];
            if b == b'`' {
                if !text.is_empty() {
                    let end = self.pos;
                    self.push(TokenKind::TemplateText(text), start, end);
                }
                let s = self.pos;
                self.pos += 1;
                self.push(TokenKind::TemplateEnd, s, self.pos);
                self.modes.pop();
                return;
            }
            if b == b'$' && self.peek(1) == Some(b'{') {
                if !text.is_empty() {
                    let end = self.pos;
                    self.push(TokenKind::TemplateText(text), start, end);
                }
                let s = self.pos;
                self.pos += 2;
                self.push(TokenKind::TemplateExprStart, s, self.pos);
                if let Some(idx) = self.template_index() {
                    if let Mode::Template { interp_depth, .. } = &mut self.modes[idx] {
                        *interp_depth = 0;
                    }
                }
                self.modes.push(Mode::Normal);
                return;
            }
            if b == b'\\' {
                let esc_start = self.pos;
                self.pos += 1;
                match self.bytes.get(self.pos) {
                    Some(b'`') => {
                        text.push('`');
                        self.pos += 1;
                    }
                    Some(b'$') => {
                        text.push('$');
                        self.pos += 1;
                    }
                    Some(b'\\') => {
                        text.push('\\');
                        self.pos += 1;
                    }
                    Some(b'n') => {
                        text.push('\n');
                        self.pos += 1;
                    }
                    Some(b't') => {
                        text.push('\t');
                        self.pos += 1;
                    }
                    _ => {
                        text.push('\\');
                        let _ = esc_start;
                    }
                }
                continue;
            }
            // Copy one UTF-8 character verbatim.
            let ch_start = self.pos;
            let mut ch_end = self.pos + 1;
            while ch_end < self.bytes.len() && (self.bytes[ch_end] & 0b1100_0000) == 0b1000_0000 {
                ch_end += 1;
            }
            if let Some(ch) = self.text[ch_start..ch_end].chars().next() {
                text.push(ch);
            }
            self.pos = ch_end;
        }
    }
}
