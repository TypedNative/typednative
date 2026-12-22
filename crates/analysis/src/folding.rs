//! Folding ranges (Phase 56 rev 26).
//!
//! The answer is lexical: it depends on the buffer text alone, so it is
//! available while the front end is incoherent (a half-typed edit is exactly
//! when the editor needs to fold). A bracket pair that spans lines folds the
//! lines between the opening and the closing line (the closing line stays
//! visible); a run of two or more comment-only lines, a multi-line block
//! comment and a run of `import` lines fold as comment/import regions.

/// What a folded region is, so a client can fold all comments or imports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FoldKind {
    Region,
    Comment,
    Imports,
}

/// A foldable span of whole lines; both lines are 0-based and the last line is
/// the last one hidden when folded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FoldingRange {
    pub start_line: u32,
    pub end_line: u32,
    pub kind: FoldKind,
}

/// The folding ranges of `text`, ordered by start line, at most one per start
/// line (the widest wins).
pub fn folding_ranges(text: &str) -> Vec<FoldingRange> {
    let mut ranges = Vec::new();
    scan_brackets(text, &mut ranges);
    scan_line_runs(text, &mut ranges);
    ranges.sort_by_key(|range| (range.start_line, std::cmp::Reverse(range.end_line)));
    ranges.dedup_by_key(|range| range.start_line);
    ranges
}

fn scan_brackets(text: &str, ranges: &mut Vec<FoldingRange>) {
    let bytes = text.as_bytes();
    let mut line = 0u32;
    let mut stack: Vec<u32> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\n' => line += 1,
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                let start = line;
                let mut depth = 1;
                i += 2;
                while i < bytes.len() && depth > 0 {
                    match (bytes[i], bytes.get(i + 1)) {
                        (b'/', Some(b'*')) => {
                            depth += 1;
                            i += 2;
                            continue;
                        }
                        (b'*', Some(b'/')) => {
                            depth -= 1;
                            i += 2;
                            continue;
                        }
                        (b'\n', _) => line += 1,
                        _ => {}
                    }
                    i += 1;
                }
                if line > start {
                    ranges.push(FoldingRange {
                        start_line: start,
                        end_line: line,
                        kind: FoldKind::Comment,
                    });
                }
                continue;
            }
            quote @ (b'"' | b'`' | b'\'') => {
                i += 1;
                while i < bytes.len() && bytes[i] != quote {
                    match bytes[i] {
                        b'\\' => i += 1,
                        b'\n' => line += 1,
                        _ => {}
                    }
                    i += 1;
                }
            }
            b'{' | b'(' | b'[' => stack.push(line),
            b'}' | b')' | b']' => {
                if let Some(open) = stack.pop() {
                    if line > open + 1 {
                        ranges.push(FoldingRange {
                            start_line: open,
                            end_line: line - 1,
                            kind: FoldKind::Region,
                        });
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }
}

/// Runs of comment-only lines and of `import` lines.
fn scan_line_runs(text: &str, ranges: &mut Vec<FoldingRange>) {
    let mut comment_start: Option<u32> = None;
    let mut import_start: Option<u32> = None;
    let mut last = 0u32;
    for (index, raw) in text.lines().enumerate() {
        let line = index as u32;
        last = line;
        let trimmed = raw.trim_start();
        let is_comment = trimmed.starts_with("//");
        let is_import = trimmed.starts_with("import ");
        close_run(
            &mut comment_start,
            !is_comment,
            line,
            FoldKind::Comment,
            ranges,
        );
        close_run(
            &mut import_start,
            !is_import,
            line,
            FoldKind::Imports,
            ranges,
        );
        if is_comment {
            comment_start.get_or_insert(line);
        }
        if is_import {
            import_start.get_or_insert(line);
        }
    }
    let end = last + 1;
    close_run(&mut comment_start, true, end, FoldKind::Comment, ranges);
    close_run(&mut import_start, true, end, FoldKind::Imports, ranges);
}

/// Ends the run in `start` when `ended`, emitting it when it has two lines or
/// more. `line` is the first line outside the run.
fn close_run(
    start: &mut Option<u32>,
    ended: bool,
    line: u32,
    kind: FoldKind,
    ranges: &mut Vec<FoldingRange>,
) {
    if !ended {
        return;
    }
    if let Some(first) = start.take() {
        if line - 1 > first {
            ranges.push(FoldingRange {
                start_line: first,
                end_line: line - 1,
                kind,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn region(start_line: u32, end_line: u32) -> FoldingRange {
        FoldingRange {
            start_line,
            end_line,
            kind: FoldKind::Region,
        }
    }

    #[test]
    fn a_multi_line_block_folds_and_keeps_the_closing_line() {
        let text = "function f(): void {\n    a();\n    b();\n}\n";
        assert_eq!(folding_ranges(text), vec![region(0, 2)]);
    }

    #[test]
    fn a_one_or_two_line_block_has_nothing_to_fold() {
        assert!(folding_ranges("function f(): void {\n}\n").is_empty());
        assert!(folding_ranges("let x = [1,\n 2];\n").is_empty());
    }

    #[test]
    fn brackets_inside_strings_and_comments_are_ignored() {
        let text = "let a = \"{\";\n// {\nlet b = '{';\nlet c = `${x}\n{`;\n";
        assert!(
            folding_ranges(text).is_empty(),
            "{:?}",
            folding_ranges(text)
        );
    }

    #[test]
    fn else_branches_fold_separately() {
        let text = "if (c) {\n a;\n b;\n} else {\n c;\n d;\n}\n";
        assert_eq!(folding_ranges(text), vec![region(0, 2), region(3, 5)]);
    }

    #[test]
    fn comment_and_import_runs_fold() {
        let text = "// one\n// two\n// three\nimport a.b;\nimport a.c;\nlet x = 1;\n";
        assert_eq!(
            folding_ranges(text),
            vec![
                FoldingRange {
                    start_line: 0,
                    end_line: 2,
                    kind: FoldKind::Comment
                },
                FoldingRange {
                    start_line: 3,
                    end_line: 4,
                    kind: FoldKind::Imports
                },
            ]
        );
    }

    #[test]
    fn a_nested_block_comment_folds_once() {
        let text = "/* a\n /* b */\n c\n*/\nlet x = 1;\n";
        assert_eq!(
            folding_ranges(text),
            vec![FoldingRange {
                start_line: 0,
                end_line: 3,
                kind: FoldKind::Comment
            }]
        );
    }

    #[test]
    fn an_unclosed_bracket_does_not_panic_or_fold() {
        assert!(folding_ranges("function f() {\n a;\n b;\n").is_empty());
    }
}
