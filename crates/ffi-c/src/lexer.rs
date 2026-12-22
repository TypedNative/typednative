//! A small C tokenizer used by the bounded hand-rolled declaration parser.
//!
//! Preprocessor directives are handled before lexing (see `parser`), so the
//! tokenizer only sees ordinary C tokens. Block and line comments are removed
//! here; no string escapes are interpreted (literal text is preserved for
//! macro constants).

/// One C token.
#[derive(Clone, PartialEq, Debug)]
pub enum Tok {
    Ident(String),
    Number(String),
    Str(String),
    Char(String),
    /// Punctuation, possibly multi-character (`...`, `->`, `::`, `==`).
    Punct(String),
}

impl Tok {
    pub fn is_punct(&self, p: &str) -> bool {
        matches!(self, Tok::Punct(s) if s == p)
    }

    pub fn ident(&self) -> Option<&str> {
        match self {
            Tok::Ident(s) => Some(s),
            _ => None,
        }
    }

    pub fn text(&self) -> String {
        match self {
            Tok::Ident(s) | Tok::Number(s) | Tok::Str(s) | Tok::Char(s) | Tok::Punct(s) => {
                s.clone()
            }
        }
    }
}

/// Tokenizes a comment-free C source fragment. Returns `None` on an unclosed
/// block comment or string (the caller reports a bounded-parse diagnostic).
pub fn tokenize(src: &str) -> Result<Vec<Tok>, String> {
    let bytes: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        // Comments.
        if c == '/' && i + 1 < bytes.len() && bytes[i + 1] == '/' {
            while i < bytes.len() && bytes[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && i + 1 < bytes.len() && bytes[i + 1] == '*' {
            i += 2;
            let mut closed = false;
            while i + 1 < bytes.len() {
                if bytes[i] == '*' && bytes[i + 1] == '/' {
                    i += 2;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                return Err("unterminated block comment".to_string());
            }
            continue;
        }
        // Identifiers / keywords.
        if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == '_') {
                i += 1;
            }
            out.push(Tok::Ident(bytes[start..i].iter().collect()));
            continue;
        }
        // Numbers (a leading digit; `0x`, `0b`, and float suffixes included).
        if c.is_ascii_digit() || (c == '.' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit())
        {
            let start = i;
            i += 1;
            while i < bytes.len() {
                let d = bytes[i];
                if d.is_ascii_alphanumeric() || d == '.' || d == '_' {
                    // `1e+10` / `1E-10`: keep the exponent sign inside the token.
                    if (d == 'e' || d == 'E')
                        && i + 1 < bytes.len()
                        && (bytes[i + 1] == '+' || bytes[i + 1] == '-')
                    {
                        i += 2;
                        continue;
                    }
                    i += 1;
                } else {
                    break;
                }
            }
            out.push(Tok::Number(bytes[start..i].iter().collect()));
            continue;
        }
        // String / char literals.
        if c == '"' || c == '\'' {
            let quote = c;
            let start = i;
            i += 1;
            let mut closed = false;
            while i < bytes.len() {
                if bytes[i] == '\\' {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                return Err("unterminated string or character literal".to_string());
            }
            let text: String = bytes[start..i].iter().collect();
            if quote == '"' {
                out.push(Tok::Str(text));
            } else {
                out.push(Tok::Char(text));
            }
            continue;
        }
        // Multi-character punctuation we care about.
        let rest: String = bytes[i..].iter().take(3).collect();
        let mut matched = None;
        for candidate in ["...", "->", "::", "==", "!=", "<=", ">=", "&&", "||"] {
            if rest.starts_with(candidate) {
                matched = Some(candidate);
                break;
            }
        }
        if let Some(candidate) = matched {
            out.push(Tok::Punct(candidate.to_string()));
            i += candidate.chars().count();
            continue;
        }
        out.push(Tok::Punct(c.to_string()));
        i += 1;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_comments_and_keeps_line_structure() {
        let toks = tokenize("int /* block\ncomment */ x; // trailing\n").unwrap();
        let texts: Vec<String> = toks.iter().map(|t| t.text()).collect();
        assert_eq!(texts, ["int", "x", ";"]);
    }

    #[test]
    fn multi_char_punctuation() {
        let toks = tokenize("a->b ...").unwrap();
        assert!(toks.iter().any(|t| t.is_punct("->")));
        assert!(toks.iter().any(|t| t.is_punct("...")));
    }

    #[test]
    fn string_literals_are_kept_whole() {
        let toks = tokenize(r#""a // not a comment""#).unwrap();
        assert_eq!(toks.len(), 1);
        assert!(matches!(&toks[0], Tok::Str(s) if s == r#""a // not a comment""#));
    }
}
