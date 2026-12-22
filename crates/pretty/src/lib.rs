//! Canonical AST pretty-printer.
//!
//! Used by `--emit-ast` and as the seed of the Phase 29 formatter. Output is
//! intended to be re-parsable and stable (idempotent).

use ast::*;
use span::Span;

pub mod expr;
pub mod stmt;

/// A source comment preserved by the formatter (Phase 29 §5.1). `text` is the
/// comment exactly as written, including its `//` or `/* … */` delimiters.
#[derive(Clone, Debug)]
pub struct Comment {
    pub span: Span,
    pub text: String,
}

/// The result of formatting a crate (Phase 29 §5.1).
pub struct Formatted {
    /// The canonical source text.
    pub text: String,
    /// Comments the formatter could not attach to a following node
    /// (**W2603**, Phase 29 §7); each is still preserved in `text`.
    pub unattached: Vec<Span>,
}

/// Renders a crate to canonical source text (no comment table). Used by
/// `--emit-ast`, which has no trivia.
pub fn print_crate(krate: &Crate) -> String {
    format_crate(krate, &[], "").text
}

/// Renders a crate to canonical source text, preserving `comments` (Phase 29
/// §5.1a/c): each comment is attached to the nearest following node, or to the
/// previous node when it trails on the same line; blank-line runs collapse to
/// one. `source` is the original file text, used to recover line positions for
/// trailing attachment and blank-line counts.
pub fn format_crate(krate: &Crate, comments: &[Comment], source: &str) -> Formatted {
    let mut printer = Printer::new(comments, source);
    for (index, item) in krate.items.iter().enumerate() {
        let span = item_span(item);
        // Top-level items are always separated by one blank line.
        let force_blank = index > 0;
        printer.begin_construct(span.lo.0, force_blank);
        printer.print_item(item);
        printer.flush_trailing(span.hi.0);
        printer.note_emitted(span.hi.0);
    }
    printer.flush_rest();
    if !printer.out.is_empty() && !printer.out.ends_with('\n') {
        printer.out.push('\n');
    }
    Formatted {
        text: printer.out,
        unattached: printer.unattached,
    }
}

/// The source span of a top-level item (the AST carries no shared accessor).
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

pub(crate) struct Printer {
    pub(crate) out: String,
    pub(crate) indent: usize,
    /// Comments in source order, consumed front-to-back.
    comments: Vec<Comment>,
    next: usize,
    /// Byte offset of the start of each source line (index 0 = line 1).
    line_starts: Vec<u32>,
    /// Source line of the last emitted construct (blank-line preservation).
    last_line: Option<usize>,
    /// Comments that reached end-of-file without a following node (**W2603**).
    pub(crate) unattached: Vec<Span>,
}

impl Printer {
    fn new(comments: &[Comment], source: &str) -> Printer {
        let mut comments = comments.to_vec();
        comments.sort_by_key(|c| c.span.lo.0);
        let mut line_starts = vec![0u32];
        for (i, b) in source.bytes().enumerate() {
            if b == b'\n' {
                line_starts.push((i + 1) as u32);
            }
        }
        Printer {
            out: String::new(),
            indent: 0,
            comments,
            next: 0,
            line_starts,
            last_line: None,
            unattached: Vec::new(),
        }
    }

    pub(crate) fn write(&mut self, text: &str) {
        self.out.push_str(text);
    }

    /// The 0-based source line of a byte offset.
    fn line_of(&self, pos: u32) -> usize {
        match self.line_starts.binary_search(&pos) {
            Ok(index) => index,
            Err(index) => index.saturating_sub(1),
        }
    }

    pub(crate) fn has_comment_before(&self, pos: u32) -> bool {
        self.next < self.comments.len() && self.comments[self.next].span.lo.0 < pos
    }

    /// Writes a comment's text verbatim, re-indenting each continuation line of
    /// a block comment to the current indent.
    fn write_comment(&mut self, text: &str) {
        let mut first = true;
        for line in text.split('\n') {
            if !first {
                self.out.push('\n');
                for _ in 0..self.indent {
                    self.out.push_str("    ");
                }
            }
            self.out.push_str(line.trim_end());
            first = false;
        }
    }

    /// Starts a new output line for a construct whose source starts at `lo`. A
    /// blank line is emitted when the source has one between the last emitted
    /// construct and `lo` (Phase 29 §5.1c: "preserve blank-line counts up to
    /// one"), or when `force_blank` is set (top-level items are always
    /// separated by one blank line).
    pub(crate) fn start_line(&mut self, lo: u32, force_blank: bool) {
        if !self.out.is_empty() {
            self.out.push('\n');
            let blank = force_blank
                || self
                    .last_line
                    .is_some_and(|line| self.line_of(lo) > line + 1);
            if blank {
                self.out.push('\n');
            }
        }
        for _ in 0..self.indent {
            self.out.push_str("    ");
        }
    }

    /// Records the source line of the construct just emitted.
    pub(crate) fn note_emitted(&mut self, hi: u32) {
        self.last_line = Some(self.line_of(hi));
    }

    /// Emits every comment that starts before `pos`, each on its own line.
    /// Returns `true` when at least one comment was emitted, so the caller need
    /// not position the following node itself.
    pub(crate) fn flush_leading_comments(&mut self, pos: u32, force_blank: bool) -> bool {
        let mut any = false;
        while self.has_comment_before(pos) {
            let comment = self.comments[self.next].clone();
            self.next += 1;
            self.start_line(comment.span.lo.0, force_blank && !any);
            self.write_comment(&comment.text);
            self.note_emitted(comment.span.hi.0);
            any = true;
        }
        any
    }

    /// Positions the output for a construct whose source starts at `lo`,
    /// emitting its leading comments first. `force_blank` requests a blank line
    /// before the first emitted thing (used between top-level items).
    pub(crate) fn begin_construct(&mut self, lo: u32, force_blank: bool) {
        let had_comment = self.flush_leading_comments(lo, force_blank);
        self.start_line(lo, force_blank && !had_comment);
    }

    /// Emits a comment that trails on the same source line as `end` (Phase 29
    /// §5.1c: "the previous node if it trails on the same line").
    pub(crate) fn flush_trailing(&mut self, end: u32) {
        while self.next < self.comments.len() {
            let comment = &self.comments[self.next];
            if self.line_of(comment.span.lo.0) != self.line_of(end) {
                break;
            }
            let text = comment.text.clone();
            self.next += 1;
            self.out.push(' ');
            self.write_comment(&text);
        }
    }

    /// Emits any remaining comments at end-of-file. A comment with no following
    /// node is **W2603** (Phase 29 §7), but is preserved.
    pub(crate) fn flush_rest(&mut self) {
        while self.next < self.comments.len() {
            let comment = self.comments[self.next].clone();
            self.next += 1;
            self.start_line(comment.span.lo.0, false);
            self.write_comment(&comment.text);
            self.note_emitted(comment.span.hi.0);
            self.unattached.push(comment.span);
        }
    }

    // -- items -------------------------------------------------------------
}

#[cfg(test)]
mod tests {
    use super::*;
    use parser::parse;
    use span::SourceMap;

    fn roundtrip(text: &str) -> String {
        let mut sm = SourceMap::new();
        let src = sm.add("t.tn", text);
        let result = parse(&sm, src);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        print_crate(&result.ast)
    }

    #[test]
    fn spawn_expression_and_block_forms_roundtrip_distinctly() {
        let source = include_str!("../../../tests/parallel/async_spawn_forms.tn");
        for printed in [roundtrip(source), roundtrip_with_comments(source)] {
            assert!(printed.contains("spawn work(1);"), "{printed}");
            assert!(
                printed.contains("spawn {\n            work(2);\n        }"),
                "{printed}"
            );
            assert_eq!(roundtrip(&printed), roundtrip(&roundtrip(source)));
            assert_eq!(roundtrip_with_comments(&printed), printed);
        }
    }

    #[test]
    fn qualified_task_output_annotations_roundtrip_without_losing_access() {
        let source = "import core.task; struct Wrapped<T> { value: T } function forward(move p: task.Task<write i32>, move r: task.Task<read Slice<i32>>): task.Task<write i32> { return move p; }";
        let printed = roundtrip(source);
        assert!(printed.contains("task.Task<write i32>"), "{printed}");
        assert!(printed.contains("task.Task<read Slice<i32>>"), "{printed}");
        assert_eq!(roundtrip(&printed), printed);
        assert_eq!(roundtrip_with_comments(&printed), printed);
    }

    #[test]
    fn free_trusted_async_modifiers_roundtrip() {
        for modifiers in ["trusted async", "async trusted"] {
            let printed = roundtrip(&format!(
                "{modifiers} function borrow(write x: i32): write i32 {{ return place(x); }}"
            ));
            assert!(printed.contains("trusted async function borrow"));
            assert_eq!(roundtrip(&printed), printed);
        }
    }

    #[test]
    fn effect_ceiling_method_attributes_survive_formatting() {
        let source = r#"interface I { @effect_ceiling("none", "may_suspend") async function f(self): void; } struct S { @effect_ceiling("none") function g(self): void {} } extension S { @effect_ceiling("opaque_io") function h(self): void {} } S implements I { @effect_ceiling("none", "may_suspend") async function f(self): void {} }"#;
        let printed = roundtrip(source);
        assert_eq!(printed.matches("@effect_ceiling").count(), 4, "{printed}");
        assert_eq!(roundtrip(&printed), printed);
        assert_eq!(roundtrip_with_comments(&printed), printed);
    }

    #[test]
    fn async_methods_roundtrip_all_declaration_forms() {
        let source = "struct S { async: i32, async function get(self): i32 { return 42; } } class C { trusted virtual async function get(self): i32 { return 42; } } interface I { async function get(self): i32; async function fallback(self): i32 { return 42; } } extension S { async function extra<T>(self, x: T): T { return x; } } S implements I { async function get(self): i32 { return 42; } }";
        let printed = roundtrip(source);
        assert_eq!(printed.matches("async function").count(), 6, "{printed}");
        assert!(printed.contains("async: i32"), "{printed}");
        assert_eq!(roundtrip(&printed), printed);
        assert_eq!(roundtrip_with_comments(&printed), printed);
    }

    #[test]
    fn prints_struct_and_function() {
        let out = roundtrip("struct User { name: string, age: i32 }");
        assert_eq!(out, "struct User {\n    name: string,\n    age: i32,\n}\n");
    }

    /// A01-13 (phase-01 §4/§9.4, P01.4.4): the printer/reparser pair is a
    /// round-trip over the **whole corpus**. For every fixture that parses, the
    /// canonical print of the re-parsed text equals the first print, so the AST
    /// survives a print→parse cycle (the printer is deterministic, so equal text
    /// means the reparsed tree prints the same; spans/ids differ by construction
    /// and are excluded by comparing the canonical form, not the nodes).
    ///
    /// This complements `tn fmt`'s corpus test: that one goes through
    /// `format_crate` (comments and directives), this one through the bare
    /// `print_crate` AST printer that `--emit-ast` uses.
    #[test]
    fn pretty_roundtrips_the_corpus() {
        // The corpus contains deeply nested fixtures (the parser's 1024-level
        // boundary), and a debug parse/print frame chain needs far more than the
        // 2 MiB test-thread stack: run on the compiler's stack size, like the
        // driver does.
        std::thread::Builder::new()
            .stack_size(256 << 20)
            .spawn(pretty_roundtrips_the_corpus_on_a_big_stack)
            .expect("spawn")
            .join()
            .expect("round-trip thread");
    }

    fn pretty_roundtrips_the_corpus_on_a_big_stack() {
        fn collect(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    collect(&path, out);
                } else if path.extension().and_then(|e| e.to_str()) == Some("tn") {
                    out.push(path);
                }
            }
        }
        let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("repo root")
            .join("tests");
        let mut files = Vec::new();
        collect(&corpus, &mut files);
        files.sort();
        assert!(files.len() > 100, "the corpus was not found: {corpus:?}");

        let mut checked = 0usize;
        for file in &files {
            let Ok(text) = std::fs::read_to_string(file) else {
                continue;
            };
            let mut sm = SourceMap::new();
            let name = file.to_string_lossy().into_owned();
            let src = sm.add(&name, &text);
            let first = parse(&sm, src);
            if !first.errors.is_empty() {
                // A compile-fail fixture for a syntax error has no AST to
                // round-trip.
                continue;
            }
            let once = print_crate(&first.ast);

            let mut sm2 = SourceMap::new();
            let src2 = sm2.add("<printed>", &once);
            let second = parse(&sm2, src2);
            assert!(
                second.errors.is_empty(),
                "the canonical print of {} does not re-parse: {:?}\n{once}",
                file.display(),
                second.errors
            );
            let twice = print_crate(&second.ast);
            assert_eq!(
                once,
                twice,
                "the AST of {} changed after a print/parse round-trip",
                file.display()
            );
            checked += 1;
        }
        assert!(checked > 100, "only {checked} fixtures were round-tripped");
    }

    #[test]
    fn nested_numeric_fields_keep_their_token_boundary() {
        let source = "function f() { increment(write pair.1 .0); print((pair.1).0); }";
        let once = roundtrip(source);
        assert_eq!(once, roundtrip(&once));
    }

    #[test]
    fn pretty_is_idempotent() {
        let source = "function f() { let a = 1 + 2 * 3; if (let Ok(data) = load()) { print(data); } while (let item = q.pop()) { process(item); } for write v of xs { v.x = 1; } }";
        let first = roundtrip(source);
        let second = roundtrip(&first);
        assert_eq!(first, second);
    }

    #[test]
    fn prints_try_else() {
        let source = "function f() { let a = try load() else return; let b = try load() else (let error) { return; }; let c = try load() else { 0 }; }";
        let first = roundtrip(source);
        let second = roundtrip(&first);
        assert_eq!(first, second);
        assert!(first.contains("try load() else return"), "{first}");
        assert!(first.contains("else (let error)"), "{first}");
    }

    #[test]
    fn prints_optional_and_templates() {
        let out = roundtrip("function findUser(id: i32): User? { return none; }");
        assert!(out.contains("User?"));
    }

    #[test]
    fn preserves_binary_precedence() {
        let out = roundtrip("function f() { let x = a + b * c; }");
        assert!(out.contains("a + b * c"));
    }

    #[test]
    fn prints_coalesce_with_right_associativity() {
        let source = "function f() {\n\
                      let a = x ?? y ?? z;\n\
                      let b = (x ?? y) ?? z;\n\
                      let c = a || b ?? c;\n\
                      let c2 = a || (b ?? c);\n\
                      let d = x ?? y..z;\n\
                      let e = x ?? (y..z);\n\
                      }";
        let first = roundtrip(source);
        assert!(first.contains("x ?? y ?? z"), "{first}");
        assert!(first.contains("(x ?? y) ?? z"), "{first}");
        // `a || b ?? c` is `(a || b) ?? c`, so it needs no parentheses; the
        // explicitly parenthesized `a || (b ?? c)` keeps them.
        assert!(first.contains("a || b ?? c"), "{first}");
        assert!(first.contains("a || (b ?? c)"), "{first}");
        // `x ?? y..z` is `(x ?? y)..z`; the range on the right of `??` needs
        // parentheses.
        assert!(first.contains("x ?? y..z"), "{first}");
        assert!(first.contains("x ?? (y..z)"), "{first}");
        let second = roundtrip(&first);
        assert_eq!(first, second);
    }

    #[test]
    fn prints_interface_and_extend() {
        let source = "interface Display { function display(read self): string; function print(read self): void { print(self.display()); } }\nextension User { function rename(write self, name: string): void { self.name = name; } }";
        let first = roundtrip(source);
        assert!(first.contains("interface Display {"));
        assert!(first.contains("extension User {"));
        let second = roundtrip(&first);
        assert_eq!(first, second);
    }

    #[test]
    fn prints_class_and_implements() {
        let source = "class User<T> extends Object implements Entity, Printable { id: u64, override function typeName(read self): string { return \"User\"; } }\nUser implements Printable { function print(read self): void { } }";
        let first = roundtrip(source);
        assert!(first.contains("class User<T> extends Object implements Entity, Printable {"));
        assert!(first.contains("override function typeName"));
        assert!(first.contains("implements Printable {"));
        let second = roundtrip(&first);
        assert_eq!(first, second);
    }

    #[test]
    fn prints_imports_and_exports() {
        let source = "import std.math;\nimport render.camera as cam;\n\
                      export struct Camera { }\n\
                      export function make(): Camera { return Camera(); }";
        let first = roundtrip(source);
        assert!(first.contains("import std.math;"));
        assert!(first.contains("import render.camera as cam;"));
        assert!(first.contains("export struct Camera {"));
        assert!(first.contains("export function make"));
        let second = roundtrip(&first);
        assert_eq!(first, second);
    }

    #[test]
    fn prints_internal_items() {
        let source = "internal struct Arena { }\n\
                      internal function alloc(): Arena { return Arena(); }";
        let first = roundtrip(source);
        assert!(first.contains("internal struct Arena {"), "{first}");
        assert!(first.contains("internal function alloc"), "{first}");
        let second = roundtrip(&first);
        assert_eq!(first, second);
    }

    #[test]
    fn prints_generic_bounds_and_overload() {
        let source = "function render<T: Display + Debug>(read value: T): void { }\nfunction print_user(read value: User): void { }\nfunction print = overload { print_user };";
        let first = roundtrip(source);
        assert!(first.contains("render<T: Display + Debug>"));
        assert!(first.contains("function print = overload { print_user };"));
        let second = roundtrip(&first);
        assert_eq!(first, second);
    }

    #[test]
    fn prints_match_else_arm() {
        // G07 rev 8: `else` is an arm-level marker, not a pattern; the printer
        // emits `else =>` and the output re-parses idempotently.
        let source =
            "function f(read c: C): i32 { match (c) { .A() => { return 1; }, else => { return 0; }, } }";
        let first = roundtrip(source);
        assert!(first.contains("else =>"), "{first}");
        let second = roundtrip(&first);
        assert_eq!(first, second);
    }

    #[test]
    fn prints_leading_dot_variant_patterns() {
        // G07 rev 10: the canonical printer emits the leading `.` for every
        // enum pattern (a fieldless variant without payload parentheses). A46-03
        // rejects the legacy bare spelling, so the input is canonical and the
        // output re-parses idempotently.
        let source = "function f(read c: Color, read t: Token): void { \
                      match (c) { .Red() => { }, .Green() => { }, } \
                      match (t) { .Word(s) => { }, .Number(n) => { }, } }";
        let first = roundtrip(source);
        assert!(first.contains(".Red"), "{first}");
        assert!(first.contains(".Green"), "{first}");
        assert!(first.contains(".Word(s)"), "{first}");
        assert!(first.contains(".Number(n)"), "{first}");
        assert!(!first.contains("Red()"), "{first}");
        let second = roundtrip(&first);
        assert_eq!(first, second);
    }

    /// CR-pretty-03: the load-bearing `trusted`/`async` modifiers survive the
    /// formatter, in the order the parser accepts them.
    #[test]
    fn prints_trusted_and_async_modifiers() {
        let source = "trusted function f(): void { }\nasync function g(): void { }\n";
        let first = roundtrip(source);
        assert!(first.contains("trusted function f"), "{first}");
        assert!(first.contains("async function g"), "{first}");
        assert_eq!(first, roundtrip(&first));
    }

    #[test]
    fn prints_trusted_method_modifier() {
        let source = "class C { value: i32 }\n\
                      extension C { trusted function m(read self): i32 { return self.value; } }";
        let first = roundtrip(source);
        assert!(first.contains("trusted function m"), "{first}");
        assert_eq!(first, roundtrip(&first));
    }

    /// CR-pretty-04: the executor request and the `parallel for` form are part
    /// of the program's meaning (options and cross-iteration checks).
    #[test]
    fn prints_parallel_options_and_iteration() {
        let source = "function main(): void {\n\
                          parallel (workers: 4) {\n\
                              join;\n\
                          }\n\
                          parallel (workers: 2, grainsize: 1) for i in 0..2 {\n\
                              print(i);\n\
                          }\n\
                      }\n";
        let first = roundtrip(source);
        assert!(first.contains("parallel (workers: 4)"), "{first}");
        assert!(
            first.contains("parallel (workers: 2, grainsize: 1) for i in 0..2"),
            "{first}"
        );
        assert_eq!(first, roundtrip(&first));
    }

    #[test]
    fn preserves_enum_repr_attribute() {
        // Phase 46/Phase 49: `@repr(iN|uN)` is ABI-significant, so the formatter
        // must preserve it rather than silently changing the representation.
        let source = "@repr(u8)\nenum Color { Red, Green, Blue }";
        let first = roundtrip(source);
        assert!(first.contains("@repr(u8)"), "{first}");
        assert!(first.contains("enum Color"), "{first}");
        let second = roundtrip(&first);
        assert_eq!(first, second);
    }

    #[test]
    fn prints_qualified_type_paths_with_dot() {
        // Design registry A2 / design-alignment §19: `.` is the only
        // path/member separator; the printer must never emit `::`.
        let source = "function f(v: engine.ecs.World): void { }";
        let first = roundtrip(source);
        assert!(first.contains("engine.ecs.World"), "{first}");
        assert!(!first.contains("::"), "{first}");
        let second = roundtrip(&first);
        assert_eq!(first, second);
    }

    #[test]
    fn preserves_declaration_attributes() {
        // CR-pretty-02: declaration attributes were dropped everywhere except
        // `enum`. They are semantically significant, so the formatter must
        // preserve them on every declaration that can carry one.
        let source = "@repr(C)\nstruct S { @align(16) x: i32 }\n\
                      @inline\nfunction g(): void { }\n\
                      @repr(u8)\nenum E { @must_handle A, B }\n\
                      @align(8)\ndistinct D = i32;\n\
                      @thread_bound\nclass C { }\n\
                      @some_attr\nconst K: i32 = 1;\n\
                      @some_attr\nlet G: i32 = 2;";
        let first = roundtrip(source);
        for attr in [
            "@repr(C)",
            "@align(16)",
            "@inline",
            "@repr(u8)",
            "@must_handle",
            "@align(8)",
            "@thread_bound",
            "@some_attr",
        ] {
            assert!(first.contains(attr), "missing {attr} in:\n{first}");
        }
        let second = roundtrip(&first);
        assert_eq!(first, second);
    }

    fn roundtrip_with_comments(text: &str) -> String {
        let mut sm = SourceMap::new();
        let src = sm.add("t.tn", text);
        let result = parse(&sm, src);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        let lexed = lexer::lex(&sm, src);
        let source = sm.file(src).text();
        let comments = collect_comments(&lexed, source);
        format_crate(&result.ast, &comments, source).text
    }

    fn collect_comments(lexed: &lexer::LexResult, source: &str) -> Vec<Comment> {
        lexed
            .trivia
            .iter()
            .map(|trivia| Comment {
                span: trivia.span,
                text: source[trivia.span.lo.0 as usize..trivia.span.hi.0 as usize].to_string(),
            })
            .collect()
    }

    #[test]
    fn preserves_comments_and_directives() {
        // Phase 29 §5.1a/c: the formatter consumes the trivia table and never
        // silently discards `//@`/`//~` directives (A29-01).
        let source = "//@ run-pass\n// a leading comment\nfunction main(): i32 {\n    // an inner comment\n    let x = 1; // trailing comment\n    return x; //~ ERROR E9999\n}\n";
        let first = roundtrip_with_comments(source);
        for needle in [
            "//@ run-pass",
            "// a leading comment",
            "// an inner comment",
            "// trailing comment",
            "//~ ERROR E9999",
        ] {
            assert!(first.contains(needle), "missing {needle} in:\n{first}");
        }
        // Idempotence (P29.6.1): formatting the output again is a fixed point.
        let second = roundtrip_with_comments(&first);
        assert_eq!(first, second);
    }

    #[test]
    fn prints_inferred_closure_param_without_error_placeholder() {
        // P29.6.1: an inferred closure parameter has no written type; the
        // formatter must not emit `: <error>`, which is not re-parsable and
        // breaks idempotence over the corpus.
        let source = "function f(): void { let g = (write x) => { x = 1; }; }";
        let first = roundtrip(source);
        assert!(first.contains("(write x) =>"), "{first}");
        assert!(!first.contains("<error>"), "{first}");
        let second = roundtrip(&first);
        assert_eq!(first, second);
    }

    #[test]
    fn unattached_comment_is_warned_but_preserved() {
        // Phase 29 §7 W2603: a comment with no following node is reported but
        // still preserved.
        let source = "function f(): void {}\n// end of file\n";
        let mut sm = SourceMap::new();
        let src = sm.add("t.tn", source);
        let result = parse(&sm, src);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        let lexed = lexer::lex(&sm, src);
        let text = sm.file(src).text();
        let comments = collect_comments(&lexed, text);
        let formatted = format_crate(&result.ast, &comments, text);
        assert!(
            formatted.text.contains("// end of file"),
            "{}",
            formatted.text
        );
        assert_eq!(formatted.unattached.len(), 1);
    }
}
