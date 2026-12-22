//! Whole-document formatting through the compiler's formatter (Phase 56
//! section 5.18).
//!
//! `tn fmt` and the editor share `pretty::format_crate`: the text is parsed
//! with the same parser, the lexer's trivia become the comment table, and the
//! canonical rendering preserves every comment and `//@`/`//~` directive. A
//! file the parser rejects is not formatted (the diagnostics already explain
//! why), so the query returns `None` and the editor leaves the buffer alone.
//!
//! `FormatOptions` does not change the canonical style: the default options
//! reproduce `tn fmt` byte for byte, and only the requested indentation unit
//! and the final-newline policy are adjusted (Phase 56 rev 19).

use span::SourceMap;

/// The editor's formatting request (Phase 56 rev 19). The defaults are the
/// canonical style, so `Default` is exactly `tn fmt`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormatOptions {
    /// The width of one indentation level in spaces (4 by default).
    pub tab_size: u32,
    /// `false` renders one indentation level as a tab.
    pub insert_spaces: bool,
    /// The canonical output never has trailing whitespace; the flag is kept so
    /// the request is recorded, and `false` cannot reintroduce it.
    pub trim_trailing_whitespace: bool,
    /// Ensure one newline at the end (the canonical output has one).
    pub insert_final_newline: bool,
    /// Collapse extra trailing blank lines to the final newline.
    pub trim_final_newlines: bool,
}

impl Default for FormatOptions {
    fn default() -> Self {
        FormatOptions {
            tab_size: 4,
            insert_spaces: true,
            trim_trailing_whitespace: true,
            insert_final_newline: true,
            trim_final_newlines: false,
        }
    }
}

/// The canonical text of one source file, or `None` when it does not parse.
pub fn format_source(name: &str, text: &str) -> Option<String> {
    let mut sources = SourceMap::new();
    let src = sources.add(name, text);
    let parsed = parser::parse(&sources, src);
    if !parsed.errors.is_empty() {
        return None;
    }
    let lexed = lexer::lex(&sources, src);
    let comments: Vec<pretty::Comment> = lexed
        .trivia
        .iter()
        .map(|trivia| {
            let lo = trivia.span.lo.0 as usize;
            let hi = trivia.span.hi.0 as usize;
            pretty::Comment {
                span: trivia.span,
                text: text.get(lo..hi).unwrap_or_default().to_string(),
            }
        })
        .collect();
    Some(pretty::format_crate(&parsed.ast, &comments, text).text)
}

/// The canonical text with the editor's indentation and final-newline options
/// applied (Phase 56 rev 19).
pub fn format_source_with_options(
    name: &str,
    text: &str,
    options: &FormatOptions,
) -> Option<String> {
    let formatted = format_source(name, text)?;
    Some(apply_options(formatted, options))
}

fn apply_options(mut formatted: String, options: &FormatOptions) -> String {
    if options.trim_final_newlines {
        let trimmed = formatted.trim_end_matches('\n');
        if trimmed.len() != formatted.len() {
            formatted.truncate(trimmed.len());
            formatted.push('\n');
        }
    }
    if options.insert_final_newline {
        if !formatted.ends_with('\n') {
            formatted.push('\n');
        }
    } else {
        while formatted.ends_with('\n') {
            formatted.pop();
        }
    }
    if !options.insert_spaces || options.tab_size != 4 {
        formatted = regroup_indentation(&formatted, options);
    }
    formatted
}

/// Re-renders each whole 4-space indentation level as `tab_size` spaces or one
/// tab. Alignment that is not a multiple of four (a block-comment continuation,
/// a wrapped expression) is left untouched, and so is the text inside a line.
fn regroup_indentation(text: &str, options: &FormatOptions) -> String {
    let tab_size = options.tab_size.max(1) as usize;
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let (body, newline) = match line.strip_suffix('\n') {
            Some(body) => (body, "\n"),
            None => (line, ""),
        };
        let spaces = body.len() - body.trim_start_matches(' ').len();
        if spaces >= 4 && spaces % 4 == 0 {
            let level = spaces / 4;
            if options.insert_spaces {
                out.push_str(&" ".repeat(level * tab_size));
            } else {
                out.push_str(&"\t".repeat(level));
            }
            out.push_str(&body[spaces..]);
        } else {
            out.push_str(body);
        }
        out.push_str(newline);
    }
    out
}
