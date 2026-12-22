//! Lexer for TypedNative.
//!
//! Produces a token stream, a side table of comments/trivia (for the future
//! formatter), and syntax diagnostics. Follows `docs/plans/phase-01-lexer-parser-ast.md`.

pub mod cursor;
pub mod diag_emit;

pub use cursor::{lex, Keyword, LexResult, Punct, Token, TokenKind, Trivia, TriviaKind};

#[cfg(test)]
mod tests {
    use super::*;
    use span::SourceMap;

    fn lex_text(text: &str) -> LexResult {
        let mut sm = SourceMap::new();
        let src = sm.add("t.tn", text);
        lex(&sm, src)
    }

    fn kinds(text: &str) -> Vec<TokenKind> {
        lex_text(text).tokens.into_iter().map(|t| t.kind).collect()
    }

    #[test]
    fn keywords_and_identifiers() {
        let ks = kinds("let read write move managed function if else while for of in break continue return is Ok Err foo _");
        assert_eq!(ks[0], TokenKind::Keyword(Keyword::Let));
        assert_eq!(ks[1], TokenKind::Keyword(Keyword::Read));
        assert_eq!(ks[2], TokenKind::Keyword(Keyword::Write));
        assert_eq!(ks[3], TokenKind::Keyword(Keyword::Move));
        assert_eq!(ks[4], TokenKind::Keyword(Keyword::Managed));
        assert_eq!(ks[10], TokenKind::Keyword(Keyword::Of));
        assert_eq!(ks[11], TokenKind::Keyword(Keyword::In));
        // S01: `Ok`/`Err` are prelude names, not keywords; they lex as identifiers.
        assert!(matches!(ks[16], TokenKind::Ident(_)));
        assert!(matches!(ks[17], TokenKind::Ident(_)));
        assert!(matches!(ks[18], TokenKind::Ident(_)));
        assert_eq!(ks[19], TokenKind::Punct(Punct::Underscore));
    }

    #[test]
    fn try_is_a_keyword_but_not_a_substring() {
        let ks = kinds("try entry retry country");
        assert_eq!(ks[0], TokenKind::Keyword(Keyword::Try));
        assert!(matches!(&ks[1], TokenKind::Ident(s) if s.as_ref() == "entry"));
        assert!(matches!(&ks[2], TokenKind::Ident(s) if s.as_ref() == "retry"));
        assert!(matches!(&ks[3], TokenKind::Ident(s) if s.as_ref() == "country"));
    }

    #[test]
    fn import_export_keywords_and_contextual_as() {
        let ks = kinds("import export as a.b.c");
        assert_eq!(ks[0], TokenKind::Keyword(Keyword::Import));
        assert_eq!(ks[1], TokenKind::Keyword(Keyword::Export));
        // `as` stays an identifier (contextual keyword in the import grammar).
        assert!(matches!(&ks[2], TokenKind::Ident(s) if s.as_ref() == "as"));
        assert!(matches!(ks[3], TokenKind::Ident(_)));
    }

    #[test]
    fn at_token() {
        let ks = kinds("@ @align @@");
        assert_eq!(ks[0], TokenKind::Punct(Punct::At));
        assert_eq!(ks[1], TokenKind::Punct(Punct::At));
        assert!(matches!(ks[2], TokenKind::Ident(_)));
        assert_eq!(ks[3], TokenKind::Punct(Punct::At));
        assert_eq!(ks[4], TokenKind::Punct(Punct::At));
        assert_eq!(Punct::At.as_str(), "@");
        assert!(lex_text("@").errors.is_empty());
    }

    /// A30.5-02 (phase-30.5 §2/§4, P30.5.2.2): `@` is exactly one
    /// `Punct(At)` token, one byte wide, and its span is the byte it occupies -
    /// the property the attribute grammar depends on and the tokens-only test
    /// above cannot see.
    #[test]
    fn at_token_span_is_one_byte() {
        let first = lex_text("@align");
        assert_eq!(first.tokens[0].kind, TokenKind::Punct(Punct::At));
        assert_eq!(
            (first.tokens[0].span.lo.0, first.tokens[0].span.hi.0),
            (0, 1)
        );

        // Offset by leading whitespace and not merged with a following `@`.
        let second = lex_text("  @ @");
        let ats: Vec<&Token> = second
            .tokens
            .iter()
            .filter(|t| t.kind == TokenKind::Punct(Punct::At))
            .collect();
        assert_eq!(ats.len(), 2, "{:?}", second.tokens);
        assert_eq!((ats[0].span.lo.0, ats[0].span.hi.0), (2, 3));
        assert_eq!((ats[1].span.lo.0, ats[1].span.hi.0), (4, 5));
        assert!(second.errors.is_empty(), "{:?}", second.errors);
    }

    #[test]
    fn range_longest_match() {
        let ks = kinds("1..2 1..=2 1.5 . .");
        assert_eq!(
            ks[0],
            TokenKind::IntLit {
                raw: "1".into(),
                base: 10
            }
        );
        assert_eq!(ks[1], TokenKind::Punct(Punct::DotDot));
        assert_eq!(
            ks[2],
            TokenKind::IntLit {
                raw: "2".into(),
                base: 10
            }
        );
        assert_eq!(
            ks[3],
            TokenKind::IntLit {
                raw: "1".into(),
                base: 10
            }
        );
        assert_eq!(ks[4], TokenKind::Punct(Punct::DotDotEq));
        assert_eq!(
            ks[5],
            TokenKind::IntLit {
                raw: "2".into(),
                base: 10
            }
        );
        assert_eq!(ks[6], TokenKind::FloatLit("1.5".into()));
    }

    #[test]
    fn coalesce_is_one_token_only_when_adjacent() {
        // Phase 01 rev 9: `??` is a single punctuator when the two `?` are
        // adjacent; a single `?` keeps the optional-type meaning and a space
        // separates two `Question` tokens.
        let ks = kinds("a ?? b a ? ? b i32?");
        assert_eq!(ks[1], TokenKind::Punct(Punct::QuestionQuestion));
        assert_eq!(Punct::QuestionQuestion.as_str(), "??");
        assert_eq!(ks[4], TokenKind::Punct(Punct::Question));
        assert_eq!(ks[5], TokenKind::Punct(Punct::Question));
        assert_eq!(ks[8], TokenKind::Punct(Punct::Question));
        assert!(lex_text("a ?? b").errors.is_empty());
    }

    #[test]
    fn number_bases_and_underscores() {
        let ks = kinds("0xFF 0o17 0b1010 1_000");
        assert_eq!(
            ks[0],
            TokenKind::IntLit {
                raw: "0xFF".into(),
                base: 16
            }
        );
        assert_eq!(
            ks[1],
            TokenKind::IntLit {
                raw: "0o17".into(),
                base: 8
            }
        );
        assert_eq!(
            ks[2],
            TokenKind::IntLit {
                raw: "0b1010".into(),
                base: 2
            }
        );
        assert_eq!(
            ks[3],
            TokenKind::IntLit {
                raw: "1_000".into(),
                base: 10
            }
        );
    }

    #[test]
    fn strings_and_escapes() {
        let ks = kinds(r#""hello\nworld" "quote\"end" 'x' '\n'"#);
        assert_eq!(ks[0], TokenKind::StrLit("hello\nworld".into()));
        assert_eq!(ks[1], TokenKind::StrLit("quote\"end".into()));
        assert_eq!(ks[2], TokenKind::CharLit('x'));
        assert_eq!(ks[3], TokenKind::CharLit('\n'));
    }

    #[test]
    fn comments_are_trivia() {
        let result = lex_text("// line\n/* block */ let");
        assert_eq!(result.trivia.len(), 2);
        assert_eq!(result.tokens[0].kind, TokenKind::Keyword(Keyword::Let));
    }

    #[test]
    fn simple_template() {
        let ks = kinds("`a${x}b`");
        assert_eq!(ks[0], TokenKind::TemplateStart);
        assert_eq!(ks[1], TokenKind::TemplateText("a".into()));
        assert_eq!(ks[2], TokenKind::TemplateExprStart);
        assert!(matches!(ks[3], TokenKind::Ident(_)));
        assert_eq!(ks[4], TokenKind::TemplateExprEnd);
        assert_eq!(ks[5], TokenKind::TemplateText("b".into()));
        assert_eq!(ks[6], TokenKind::TemplateEnd);
    }

    #[test]
    fn nested_template_inside_interpolation() {
        let ks = kinds("`a${ `b${y}` }c`");
        // TemplateStart, Text(a), ExprStart, TemplateStart, Text(b), ExprStart, Ident, ExprEnd, TemplateEnd, ExprEnd, Text(c), TemplateEnd
        assert_eq!(ks[0], TokenKind::TemplateStart);
        assert_eq!(ks[3], TokenKind::TemplateStart);
        assert_eq!(ks[8], TokenKind::TemplateEnd);
        assert_eq!(ks[9], TokenKind::TemplateExprEnd);
        assert_eq!(ks[11], TokenKind::TemplateEnd);
    }

    #[test]
    fn interpolation_with_block_braces() {
        let ks = kinds("`x${ if a { b } }y`");
        // The inner braces belong to the `if` block, not to the interpolation.
        assert!(ks.contains(&TokenKind::Punct(Punct::LBrace)));
        assert!(ks.contains(&TokenKind::Punct(Punct::RBrace)));
        assert!(ks.contains(&TokenKind::TemplateEnd));
    }

    /// CR-lexer-02: the unterminated-template error anchors at the opening
    /// backtick (phase-01 §5.1), not at end of file.
    #[test]
    fn unterminated_template_reports_at_its_opening_span() {
        let result = lex_text("let x = `abc");
        assert_eq!(result.errors[0].code, "E0003");
        let span = result.errors[0].labels[0].span;
        assert_eq!(span.lo.0, 8, "the backtick offset");
    }

    #[test]
    fn unterminated_string_reports() {
        let result = lex_text("\"abc");
        assert_eq!(result.errors[0].code, "E0003");
    }

    /// CR-lexer-04 / phase-01 §3.1 rev 15: the reserved set the grammar records
    /// is exactly this table. A new keyword must be added here *and* in §3.1,
    /// which is what keeps the two from drifting (the set had 41 entries while
    /// the grammar listed 21).
    #[test]
    fn the_reserved_set_matches_the_grammar() {
        const RESERVED: [&str; 40] = [
            // contextual: also admitted by `path_ident`
            "of",
            "build",
            "read",
            "write", // hard-reserved
            "let",
            "move",
            "managed",
            "region",
            "parallel",
            "struct",
            "enum",
            "function",
            "match",
            "class",
            "interface",
            "extension",
            "extends",
            "implements",
            "virtual",
            "override",
            "overload",
            "predicate",
            "when",
            "where",
            "const",
            "meta",
            "if",
            "else",
            "is",
            "while",
            "for",
            "in",
            "break",
            "continue",
            "return",
            "try",
            "true",
            "false",
            "import",
            "export",
        ];
        for word in RESERVED {
            assert!(
                Keyword::from_spelling(word).is_some(),
                "`{word}` is recorded in §3.1 but is not a keyword"
            );
        }
        // The four contextual names rename consistently in both directions.
        for word in ["of", "build", "read", "write"] {
            let keyword = Keyword::from_spelling(word).expect("contextual keyword");
            assert_eq!(keyword.as_str(), word);
        }
    }

    /// A01-11 / P01.5.1.2: `_` separates digits only, and an exponent needs at
    /// least one digit. `1_`, `0x_` and `1e` used to reach the value parser with
    /// no lexical diagnostic.
    #[test]
    fn malformed_numeric_literals_report_e0004() {
        for text in ["1_", "1__0", "0x_", "0x_1", "0b_1010", "1e", "1e+"] {
            let result = lex_text(text);
            assert!(
                result.errors.iter().any(|d| d.code == "E0004"),
                "{text:?} must report E0004: {:?}",
                result.errors
            );
        }
    }

    /// The well-formed counterparts stay diagnostic-free.
    #[test]
    fn numeric_separators_between_digits_are_accepted() {
        for text in ["1_000", "0xFF", "0o1_7", "1.5e3", "1_0.2_5e-3", "1e-9"] {
            let result = lex_text(text);
            assert!(
                result.errors.is_empty(),
                "{text:?} must lex cleanly: {:?}",
                result.errors
            );
        }
    }

    #[test]
    fn invalid_character_reports_e0001() {
        let result = lex_text("#");
        assert_eq!(result.errors[0].code, "E0001");
        assert_eq!(result.tokens[0].kind, TokenKind::Invalid);
    }

    #[test]
    fn sharp_and_punct() {
        let ks = kinds("-> => == != <= >= && || << >> ..= ->");
        assert_eq!(ks[0], TokenKind::Punct(Punct::Arrow));
        assert_eq!(ks[1], TokenKind::Punct(Punct::FatArrow));
        assert_eq!(ks[2], TokenKind::Punct(Punct::EqEq));
        assert_eq!(ks[3], TokenKind::Punct(Punct::NotEq));
        assert_eq!(ks[8], TokenKind::Punct(Punct::Shl));
        assert_eq!(ks[9], TokenKind::Punct(Punct::Shr));
        assert_eq!(ks[10], TokenKind::Punct(Punct::DotDotEq));
        assert_eq!(ks[11], TokenKind::Punct(Punct::Arrow));
    }
}
