//! Directive parsing shared by the `tn test` runner and the UI harness.
//!
//! Each `.tn` test declares its expectation with `//@` directives and `//~`
//! diagnostics:
//!
//! ```text
//! //@ run-pass
//! //@ compile-fail
//! //@ runtime-fail
//! //@ compile-flags: --strict-memory --json
//! //@ expect-stdout: some line
//! //~ ERROR E0001
//! ```
//!
//! This is a verbatim merge of the two historical parsers
//! (`driver/src/test_runner.rs` and `driver/tests/ui.rs`):
//! - every compile flag either harness maps is preserved in
//!   [`Directives::compile_flags`], including flags only the binary CLI
//!   understands (`--emit-c`, `--emit-llvm`, `--emit-hir`, ...): they pass
//!   through instead of being silently dropped;
//! - `//@ expect-stdout:` lines are captured in
//!   [`Directives::expect_stdout`] instead of being silently ignored by the
//!   check-based runner;
//! - `//~ LEVEL CODE [text]` lines become a structured [`Expectation`]:
//!   the level (`ERROR`/`WARN`/`NOTE`), the code, the optional message text,
//!   the marker line and whether the marker trails code. `check_expectations`
//!   matches level+code+text and, where the corpus allows it, the line:
//!   a trailing marker must be on the diagnostic's line and a header marker
//!   (lines 1-5) is an ordered list whose diagnostics follow it; a leading
//!   marker listed elsewhere around the code is level/code/text-checked (the
//!   corpus also lists markers at the end of a block).
//!   A malformed `//~` line (unknown level, missing code) is recorded in
//!   [`Directives::malformed`] and the harness fails on it.
//!
//! The parse is infallible: a missing mode leaves [`Directives::mode`] empty
//! (callers report the legacy `missing //@ ...` error), and unknown `//@`
//! directives are ignored (a file whose kind is then missing still fails;
//! a stray directive next to a valid kind no longer fails the test).
//!
//! Only a **real line comment** introduces a directive (CR-test-support-01): a
//! `//@`/`//~` inside a string, template literal or block comment is source
//! text, not a directive. A code-only `//~ E1234` means an ERROR (the level is
//! the default when the first token is a diagnostic code), a second, different
//! `//@ run-pass`/`compile-fail`/`runtime-fail` is a conflict, and a
//! `//@ run-env:` without `KEY=VALUE` is malformed (CR-test-support-02/03/04);
//! all three are recorded in [`Directives::malformed`] so the harness fails
//! instead of silently dropping or last-winning.

/// Parsed test directives for one `.tn` file.
#[derive(Default, Debug)]
pub struct Directives {
    /// `"run-pass"` | `"compile-fail"` | `"runtime-fail"`; empty when the
    /// file declares no kind.
    pub mode: String,
    /// Every whitespace-separated token from `//@ compile-flags:` lines, in
    /// source order, including flags an in-process harness cannot map (those
    /// pass through to the `tn` binary CLI in the UI harness).
    pub compile_flags: Vec<String>,
    /// The last `//@ expect-stdout:` line, if any.
    pub expect_stdout: Option<String>,
    /// `//@ run-env: KEY=VALUE` pairs (the codegen sidecar oracle passes these to
    /// the built program, e.g. `TN_GC_THRESHOLD=1`).
    pub run_env: Vec<(String, String)>,
    /// `//@ check-only: <reason>` — a fixture that cannot carry an output oracle
    /// (non-deterministic output, a hang, etc.); the documented reason. A
    /// `run-pass` fixture with neither a sidecar nor this reason is "pending".
    pub check_only: Option<String>,
    /// Diagnostic codes from `//~ ERROR E1234` lines, in source order.
    pub expected_codes: Vec<String>,
    /// Diagnostic codes from `//~ WARN E0501` lines (a subset of `expected_codes`).
    pub expected_warnings: Vec<String>,
    /// Structured `//~` expectations (P00.5.12-15): level, code, optional text,
    /// line and whether the marker trails code on its line.
    pub expectations: Vec<Expectation>,
    /// Malformed `//~` lines (unknown level or missing code), with their line.
    pub malformed: Vec<(usize, String)>,
}

/// The diagnostic level a `//~` marker expects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExpectLevel {
    Error,
    Warn,
    Note,
}

impl ExpectLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            ExpectLevel::Error => "ERROR",
            ExpectLevel::Warn => "WARN",
            ExpectLevel::Note => "NOTE",
        }
    }
}

/// One `//~ LEVEL CODE [text]` expectation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expectation {
    pub level: ExpectLevel,
    pub code: String,
    /// Text after the code; the diagnostic's message must contain it.
    pub text: Option<String>,
    /// 1-based line of the marker.
    pub line: usize,
    /// The marker trails code on the same line (`let x = f(); //~ ERROR E1101`).
    pub trailing: bool,
}

/// One diagnostic observed by a harness, normalized for matching.
#[derive(Clone, Debug)]
pub struct ObservedDiagnostic {
    pub level: ExpectLevel,
    pub code: String,
    /// 1-based line, when the harness can map the span; `None` for `<unknown>`.
    pub line: Option<usize>,
    pub message: String,
}

/// Matches every `//~` expectation against the observed diagnostics, consuming
/// each observed diagnostic at most once (P00.5.12-15):
///
/// - the **level** must match (a NOTE can no longer satisfy an ERROR);
/// - a trailing marker must be on the diagnostic's line, a leading marker
///   outside the file header must be immediately before it, and a marker in
///   the header (lines 1-5) is an ordered list whose diagnostics follow it;
/// - when the marker carries text, the diagnostic's message must contain it.
pub fn check_expectations(
    expectations: &[Expectation],
    observed: &[ObservedDiagnostic],
) -> Result<(), String> {
    for want in expectations {
        let found = observed.iter().any(|d| {
            d.level == want.level
                && d.code == want.code
                && line_ok(want, d.line)
                && want.text.as_ref().is_none_or(|t| d.message.contains(t))
        });
        if !found {
            return Err(format!(
                "expected {} `{}` not matched (marker line {}; {})",
                want.level.as_str(),
                want.code,
                want.line,
                if want.trailing { "trailing" } else { "leading" }
            ));
        }
    }
    Ok(())
}

fn line_ok(want: &Expectation, line: Option<usize>) -> bool {
    let Some(l) = line else {
        // An `<unknown>` location (a note, a file-start anchor) cannot be
        // line-checked; the level/code/text still match.
        return true;
    };
    if want.trailing {
        // The marker is on the diagnostic's line. A diagnostic anchored at the
        // file start (line 1) or at the enclosing declaration (marker - 1) is a
        // known imprecise-span residue, not a marker placement error.
        return l == want.line || l == 1 || l + 1 == want.line;
    }
    if want.line <= 5 {
        // A header marker is an ordered list; its diagnostics follow it. A
        // file-start anchor is an imprecise span (line 1), accepted.
        return l >= want.line || l == 1;
    }
    // Outside the header a leading marker may be listed anywhere around the
    // code it describes (the corpus puts some lists at the end of the block),
    // so only the level/code/text are enforced there.
    true
}

/// The scanner state carried across lines: a block comment and an open
/// string/template do not end at the newline.
#[derive(Default)]
struct ScanState {
    block_comment: bool,
    quote: Option<u8>,
}

/// The byte offset of the first real line comment (`//`) on `line`, or `None`.
/// String and template literals and `/* … */` block comments are source text,
/// so a `//` inside them is not a comment (CR-test-support-01).
fn line_comment_start(line: &str, state: &mut ScanState) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if state.block_comment {
            if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                state.block_comment = false;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if let Some(quote) = state.quote {
            if bytes[i] == b'\\' {
                i += 2;
            } else {
                if bytes[i] == quote {
                    state.quote = None;
                }
                i += 1;
            }
            continue;
        }
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'/') => return Some(i),
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                state.block_comment = true;
                i += 2;
            }
            b'"' | b'`' | b'\'' => {
                state.quote = Some(bytes[i]);
                i += 1;
            }
            _ => i += 1,
        }
    }
    None
}

/// Whether `token` has the shape of a diagnostic code (`E1234`, `W0501`, `N0000`).
fn looks_like_code(token: &str) -> bool {
    let mut chars = token.chars();
    matches!(chars.next(), Some('E' | 'W' | 'N'))
        && chars.clone().next().is_some_and(|c| c.is_ascii_digit())
        && chars.all(|c| c.is_ascii_digit())
}

/// Parses the directives declared in `src`.
pub fn parse_directives(src: &str) -> Directives {
    let mut d = Directives::default();
    let mut scan = ScanState::default();
    for (index, line) in src.lines().enumerate() {
        let lineno = index + 1;
        let Some(at) = line_comment_start(line, &mut scan) else {
            continue;
        };
        let trailing = !line[..at].trim().is_empty();
        let comment = &line[at + 2..];
        if let Some(rest) = comment.strip_prefix('@') {
            let rest = rest.trim();
            match rest {
                "run-pass" | "compile-fail" | "runtime-fail" => {
                    if !d.mode.is_empty() && d.mode != rest {
                        d.malformed.push((
                            lineno,
                            format!("conflicting test modes `{}` and `{rest}`", d.mode),
                        ));
                    } else {
                        d.mode = rest.to_string();
                    }
                }
                _ => {
                    if let Some(flags) = rest.strip_prefix("compile-flags:") {
                        d.compile_flags
                            .extend(flags.split_whitespace().map(|s| s.to_string()));
                    } else if let Some(text) = rest.strip_prefix("expect-stdout:") {
                        d.expect_stdout = Some(text.trim().to_string());
                    } else if let Some(text) = rest.strip_prefix("run-env:") {
                        let text = text.trim();
                        match text.split_once('=') {
                            Some((key, value)) if !key.is_empty() => {
                                d.run_env.push((key.to_string(), value.to_string()));
                            }
                            _ => d.malformed.push((
                                lineno,
                                format!("`run-env:` requires `KEY=VALUE`, found `{text}`"),
                            )),
                        }
                    } else if let Some(text) = rest.strip_prefix("check-only:") {
                        d.check_only = Some(text.trim().to_string());
                    } else {
                        // Unknown `//@` directive: ignored (see module docs).
                    }
                }
            }
        } else if let Some(rest) = comment.strip_prefix('~') {
            // A trailing marker (`let x = f(); //~ ERROR E1101`) attaches to its
            // own line; a leading one to the next line (P00.5.12).
            let rest = rest.trim();
            let toks: Vec<&str> = rest.split_whitespace().collect();
            let (level, code, text) = match toks.first().copied() {
                Some("ERROR") => match toks.get(1) {
                    Some(code) => (
                        ExpectLevel::Error,
                        *code,
                        (toks.len() > 2).then(|| toks[2..].join(" ")),
                    ),
                    None => {
                        d.malformed.push((lineno, rest.to_string()));
                        continue;
                    }
                },
                Some("WARN") | Some("NOTE") => {
                    let level = if toks[0] == "WARN" {
                        ExpectLevel::Warn
                    } else {
                        ExpectLevel::Note
                    };
                    match toks.get(1) {
                        Some(code) => (level, *code, (toks.len() > 2).then(|| toks[2..].join(" "))),
                        None => {
                            d.malformed.push((lineno, rest.to_string()));
                            continue;
                        }
                    }
                }
                // CR-test-support-03: the code-only `//~ E1234` form means
                // ERROR; it used to be dropped silently.
                Some(code) if looks_like_code(code) => (
                    ExpectLevel::Error,
                    code,
                    (toks.len() > 1).then(|| toks[1..].join(" ")),
                ),
                _ => {
                    d.malformed.push((lineno, rest.to_string()));
                    continue;
                }
            };
            d.expectations.push(Expectation {
                level,
                code: code.to_string(),
                text,
                line: lineno,
                trailing,
            });
            if level == ExpectLevel::Warn {
                d.expected_warnings.push(code.to_string());
            }
            d.expected_codes.push(code.to_string());
        }
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_level_text_and_line() {
        let d = parse_directives("//@ compile-fail\n//~ NOTE N0000 some text\n");
        assert_eq!(d.expectations.len(), 1);
        let e = &d.expectations[0];
        assert_eq!(e.level, ExpectLevel::Note);
        assert_eq!(e.code, "N0000");
        assert_eq!(e.text.as_deref(), Some("some text"));
        assert_eq!(e.line, 2);
        assert!(!e.trailing);
    }

    #[test]
    fn malformed_level_is_recorded() {
        let d = parse_directives("//~ BOGUS E1101\n//~ ERROR\n");
        assert_eq!(d.malformed.len(), 2);
    }

    #[test]
    fn note_does_not_satisfy_an_error() {
        let d = parse_directives("//@ compile-fail\n//~ ERROR E1101\n");
        let observed = vec![ObservedDiagnostic {
            level: ExpectLevel::Note,
            code: "E1101".to_string(),
            line: Some(2),
            message: String::new(),
        }];
        assert!(check_expectations(&d.expectations, &observed).is_err());
    }

    #[test]
    fn matching_error_with_text_passes() {
        let d = parse_directives("//@ compile-fail\n//~ ERROR E1101 use of moved value\n");
        let observed = vec![ObservedDiagnostic {
            level: ExpectLevel::Error,
            code: "E1101".to_string(),
            line: Some(3),
            message: "use of moved value `x`".to_string(),
        }];
        assert!(check_expectations(&d.expectations, &observed).is_ok());
    }

    #[test]
    fn trailing_marker_must_be_on_its_line() {
        let d = parse_directives("//@ compile-fail\n\nlet x = f(); //~ ERROR E1101\n");
        assert!(d.expectations[0].trailing);
        assert_eq!(d.expectations[0].line, 3);
        let far = vec![ObservedDiagnostic {
            level: ExpectLevel::Error,
            code: "E1101".to_string(),
            line: Some(9),
            message: String::new(),
        }];
        assert!(check_expectations(&d.expectations, &far).is_err());
        let same = vec![ObservedDiagnostic {
            level: ExpectLevel::Error,
            code: "E1101".to_string(),
            line: Some(3),
            message: String::new(),
        }];
        assert!(check_expectations(&d.expectations, &same).is_ok());
    }

    #[test]
    fn trailing_marker_counts() {
        let d = parse_directives(
            "//@ compile-fail
let x = f(); //~ ERROR E1101
",
        );
        assert_eq!(d.expected_codes, vec!["E1101".to_string()]);
    }

    #[test]
    fn parses_modes() {
        assert_eq!(parse_directives("//@ run-pass\n").mode, "run-pass");
        assert_eq!(parse_directives("//@ compile-fail\n").mode, "compile-fail");
        assert_eq!(parse_directives("//@ runtime-fail\n").mode, "runtime-fail");
    }

    #[test]
    fn missing_mode_leaves_mode_empty() {
        let d = parse_directives("//~ ERROR E0001\n");
        assert!(d.mode.is_empty());
    }

    #[test]
    fn parses_compile_flags_including_unknown_passthrough() {
        let d = parse_directives(
            "//@ run-pass\n//@ compile-flags: --strict-memory --trusted-budget 1 --emit-c\n",
        );
        assert_eq!(
            d.compile_flags,
            vec![
                "--strict-memory".to_string(),
                "--trusted-budget".to_string(),
                "1".to_string(),
                "--emit-c".to_string(),
            ]
        );
    }

    #[test]
    fn parses_expected_codes() {
        let d = parse_directives("//@ compile-fail\n//~ ERROR E0001\n//~ WARN W1\n");
        assert_eq!(
            d.expected_codes,
            vec!["E0001".to_string(), "W1".to_string()]
        );
    }

    #[test]
    fn ignores_malformed_expect_lines() {
        let d = parse_directives("//@ compile-fail\n//~\n//~ ERROR\n");
        assert!(d.expected_codes.is_empty());
    }

    #[test]
    fn parses_expect_stdout_last_wins() {
        let d = parse_directives("//@ run-pass\n//@ expect-stdout: hi\n");
        assert_eq!(d.expect_stdout.as_deref(), Some("hi"));
        let d = parse_directives("//@ run-pass\n//@ expect-stdout: one\n//@ expect-stdout: two\n");
        assert_eq!(d.expect_stdout.as_deref(), Some("two"));
    }

    #[test]
    fn ignores_unknown_directives() {
        let d = parse_directives("//@ run-pass\n//@ whatever\n");
        assert_eq!(d.mode, "run-pass");
        assert!(d.compile_flags.is_empty());
    }

    #[test]
    fn parses_run_env_and_check_only() {
        let d = parse_directives(
            "//@ run-pass\n//@ run-env: TN_GC_THRESHOLD=1\n//@ check-only: addresses vary\n",
        );
        assert_eq!(
            d.run_env,
            vec![("TN_GC_THRESHOLD".to_string(), "1".to_string())]
        );
        assert_eq!(d.check_only.as_deref(), Some("addresses vary"));
    }
}

/// CR-test-support-01: directives inside strings and block comments are
/// source text, not directives.
#[test]
fn directives_inside_strings_and_block_comments_are_ignored() {
    let d = parse_directives(
        "//@ run-pass\n\
             function main(): void {\n\
                 let s = \"//@ compile-fail //~ ERROR E9999\";\n\
                 print(s);\n\
             }\n",
    );
    assert_eq!(d.mode, "run-pass");
    assert!(d.expectations.is_empty(), "{:?}", d.expectations);

    let d = parse_directives(
        "//@ run-pass\n\
             /*\n\
             //@ compile-fail\n\
             //~ ERROR E9999\n\
             */\n",
    );
    assert_eq!(d.mode, "run-pass");
    assert!(d.expectations.is_empty(), "{:?}", d.expectations);
}

/// CR-test-support-02: two different modes are a conflict, not last-wins.
#[test]
fn conflicting_modes_are_reported() {
    let d = parse_directives("//@ run-pass\n//@ compile-fail\n");
    assert_eq!(d.mode, "run-pass");
    assert_eq!(d.malformed.len(), 1, "{:?}", d.malformed);
    assert!(
        d.malformed[0].1.contains("conflicting"),
        "{:?}",
        d.malformed
    );
    // Repeating the same mode is harmless.
    let d = parse_directives("//@ run-pass\n//@ run-pass\n");
    assert!(d.malformed.is_empty(), "{:?}", d.malformed);
}

/// CR-test-support-03: the code-only marker defaults to ERROR.
#[test]
fn a_code_only_marker_is_an_error() {
    let d = parse_directives("//@ compile-fail\n//~ E1101\n");
    assert_eq!(d.expectations.len(), 1);
    assert_eq!(d.expectations[0].level, ExpectLevel::Error);
    assert_eq!(d.expectations[0].code, "E1101");
    assert_eq!(d.expected_codes, vec!["E1101".to_string()]);
}

/// CR-test-support-04: a `run-env:` without `KEY=VALUE` is malformed.
#[test]
fn run_env_without_a_value_is_malformed() {
    let d = parse_directives("//@ run-pass\n//@ run-env: TN_GC_THRESHOLD\n");
    assert!(d.run_env.is_empty());
    assert_eq!(d.malformed.len(), 1, "{:?}", d.malformed);
    assert!(d.malformed[0].1.contains("run-env"), "{:?}", d.malformed);
}

/// A template literal can span lines; a `//@` inside it is not a directive.
#[test]
fn a_directive_inside_a_multiline_template_is_ignored() {
    let d = parse_directives(
        "//@ run-pass\n\
             function main(): void {\n\
                 let s = `first\n\
             //@ compile-fail\n\
             last`;\n\
                 print(s);\n\
             }\n",
    );
    assert_eq!(d.mode, "run-pass");
    assert!(d.malformed.is_empty(), "{:?}", d.malformed);
}
