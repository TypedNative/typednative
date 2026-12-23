//! Local, source-preserving rewrites. Never edit raw text inside trivia or strings.
use crate::frontend::Frontend;
use lexer::TokenKind;
use span::SourceId;

impl Frontend {
    pub fn rewrites(
        &self,
        src: SourceId,
        lo: u32,
        hi: u32,
    ) -> Vec<(&'static str, u32, u32, String)> {
        let mut out = Vec::new();
        let file = self.sources.file(src);
        let text = file.text();
        let lexed = lexer::lex(&self.sources, src);
        let raw = |span: span::Span| &text[span.lo.0 as usize..span.hi.0 as usize];
        for (i, t) in lexed.tokens.iter().enumerate() {
            let (a, b) = (t.span.lo.0, t.span.hi.0);
            if lo < a || hi > b || a == b {
                continue;
            }
            if matches!(t.kind, TokenKind::IntLit { .. }) {
                let literal = raw(t.span).replace('_', "");
                if let Some(hex) = literal.strip_prefix("0x") {
                    if let Ok(value) = u64::from_str_radix(hex, 16) {
                        out.push(("Convert to decimal", a, b, value.to_string()));
                    }
                } else if let Ok(value) = literal.parse::<u64>() {
                    out.push(("Convert to hexadecimal", a, b, format!("0x{value:X}")));
                }
            }
            if i > 0
                && raw(lexed.tokens[i - 1].span) == "let"
                && lexed
                    .tokens
                    .get(i + 1)
                    .is_some_and(|next| raw(next.span) == "=")
            {
                // Only insert types whose display form is valid source in every scope.
                for hint in self.inlay_hints(src, None) {
                    if hint.offset.0 == b
                        && matches!(
                            hint.label.strip_prefix(": "),
                            Some(
                                "i8" | "i16"
                                    | "i32"
                                    | "i64"
                                    | "u8"
                                    | "u16"
                                    | "u32"
                                    | "u64"
                                    | "f32"
                                    | "f64"
                                    | "bool"
                                    | "string"
                            )
                        )
                    {
                        out.push(("Add explicit type", b, b, hint.label));
                    }
                }
            }
        }
        out
    }
}
