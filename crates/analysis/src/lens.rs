//! Code lenses (Phase 56 rev 27).
//!
//! A lens is lexical: it is derived from the token stream of the buffer, so it
//! is available while the front end is incoherent. Two kinds exist: a `@test`
//! function (a "run test" action) and the top-level `main` function (a "run"
//! action). The editor owns what the action does; the server only says where
//! the lens sits and what it targets.

use lexer::{Keyword, Punct, TokenKind};
use span::SourceMap;

/// What a lens runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LensKind {
    /// A `@test` function, by its declared function name.
    Test,
    /// The top-level entry point `main`.
    Main,
}

/// One lens: the byte range of the function name and what it targets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeLensItem {
    pub kind: LensKind,
    pub function: String,
    pub lo: u32,
    pub hi: u32,
}

/// The lenses of `text`, in source order.
pub fn code_lenses(name: &str, text: &str) -> Vec<CodeLensItem> {
    let mut sources = SourceMap::new();
    let src = sources.add(name, text);
    let lexed = lexer::lex(&sources, src);
    let tokens = &lexed.tokens;
    let mut lenses = Vec::new();
    let mut depth = 0i32;
    let mut pending_test = false;
    let mut i = 0;
    while i < tokens.len() {
        match &tokens[i].kind {
            TokenKind::Punct(Punct::LBrace) => depth += 1,
            TokenKind::Punct(Punct::RBrace) => depth -= 1,
            TokenKind::Punct(Punct::At) => {
                if matches!(
                    tokens.get(i + 1).map(|token| &token.kind),
                    Some(TokenKind::Ident(attribute)) if attribute.as_ref() == "test"
                ) {
                    pending_test = true;
                }
            }
            TokenKind::Keyword(Keyword::Function) => {
                if let Some(token) = tokens.get(i + 1) {
                    if let TokenKind::Ident(function) = &token.kind {
                        let kind = if pending_test {
                            Some(LensKind::Test)
                        } else if depth == 0 && function.as_ref() == "main" {
                            Some(LensKind::Main)
                        } else {
                            None
                        };
                        if let Some(kind) = kind {
                            lenses.push(CodeLensItem {
                                kind,
                                function: function.to_string(),
                                lo: token.span.lo.0,
                                hi: token.span.hi.0,
                            });
                        }
                    }
                }
                pending_test = false;
            }
            // A `@test` belongs to the next function; another item ends it.
            TokenKind::Keyword(
                Keyword::Struct | Keyword::Enum | Keyword::Class | Keyword::Interface,
            ) => pending_test = false,
            _ => {}
        }
        i += 1;
    }
    lenses
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(text: &str) -> Vec<(LensKind, String)> {
        code_lenses("lens.tn", text)
            .into_iter()
            .map(|lens| (lens.kind, lens.function))
            .collect()
    }

    #[test]
    fn test_functions_and_main_get_lenses() {
        let text = "@test\nfunction adds(): void {\n}\n\
                    @test(name = \"named\")\nexport function other(): void {\n}\n\
                    function helper(): void {\n}\n\
                    function main(): void {\n}\n";
        assert_eq!(
            summary(text),
            vec![
                (LensKind::Test, "adds".to_string()),
                (LensKind::Test, "other".to_string()),
                (LensKind::Main, "main".to_string()),
            ]
        );
    }

    #[test]
    fn a_nested_or_method_main_is_not_the_entry_point() {
        let text = "struct S {\n    function main(): void {\n    }\n}\n";
        assert!(summary(text).is_empty());
    }

    #[test]
    fn the_lens_sits_on_the_function_name() {
        let text = "@test\nfunction adds(): void {\n}\n";
        let lens = &code_lenses("lens.tn", text)[0];
        assert_eq!(&text[lens.lo as usize..lens.hi as usize], "adds");
    }

    #[test]
    fn a_broken_buffer_still_answers() {
        let text = "@test\nfunction adds(: void {\n";
        assert_eq!(summary(text).len(), 1);
    }
}
