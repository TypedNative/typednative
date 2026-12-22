//! Semantic-token conformance (Phase 56 section 5.12, T56.8.14).

use analysis::{AnalysisOptions, Overlay, Project, SemanticKind, SemanticModifier, SemanticToken};
use test_support::scratch::Scratch;

fn write(path: &std::path::Path, text: &str) {
    std::fs::write(path, text).unwrap();
}

fn span_of(text: &str, needle: &str, occurrence: usize) -> (u32, u32) {
    let mut from = 0;
    for index in 0..=occurrence {
        let start = text[from..]
            .find(needle)
            .unwrap_or_else(|| panic!("`{needle}` occurrence {occurrence} not found"))
            + from;
        if index == occurrence {
            return (start as u32, (start + needle.len()) as u32);
        }
        from = start + needle.len();
    }
    unreachable!()
}

fn kind_at(tokens: &[SemanticToken], span: (u32, u32)) -> Option<SemanticKind> {
    token_at(tokens, span).map(|token| token.kind)
}

fn token_at(tokens: &[SemanticToken], span: (u32, u32)) -> Option<&SemanticToken> {
    tokens
        .iter()
        .find(|token| token.span.lo.0 == span.0 && token.span.hi.0 == span.1)
}

fn has_modifier(token: &SemanticToken, modifier: SemanticModifier) -> bool {
    token.modifiers & modifier.bit() != 0
}

#[test]
fn tokens_classify_resolved_names_keywords_literals_and_comments() {
    let scratch = Scratch::new("analysis-tokens");
    let path = scratch.path().join("main.tn");
    let text = "// a comment\n\
                struct Point { x: i32 }\n\
                function make(read p: Point): Point { return Point { x: 1 }; }\n\
                function main(): void {\n\
                \x20   let value = make(Point { x: 2 });\n\
                \x20   let read q = value;\n\
                \x20   println(`hi ${q.x}`);\n\
                }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&path).expect("source id");
    let tokens = frontend.semantic_tokens(src);

    // Sorted and non-overlapping.
    for pair in tokens.windows(2) {
        assert!(
            pair[0].span.hi.0 <= pair[1].span.lo.0,
            "overlap at {:?} and {:?}",
            pair[0],
            pair[1]
        );
    }

    assert_eq!(
        kind_at(&tokens, span_of(text, "struct", 0)),
        Some(SemanticKind::Keyword)
    );
    assert_eq!(
        kind_at(&tokens, span_of(text, "Point", 0)),
        Some(SemanticKind::Struct)
    );
    // The struct's first field declaration.
    assert_eq!(
        kind_at(&tokens, span_of(text, "x", 0)),
        Some(SemanticKind::Property)
    );
    assert_eq!(
        kind_at(&tokens, span_of(text, "make", 0)),
        Some(SemanticKind::Function)
    );
    assert_eq!(
        kind_at(&tokens, span_of(text, "p", 0)),
        Some(SemanticKind::Parameter)
    );
    assert_eq!(
        kind_at(&tokens, span_of(text, "q", 0)),
        Some(SemanticKind::Variable)
    );
    assert_eq!(
        kind_at(&tokens, span_of(text, "value", 0)),
        Some(SemanticKind::Variable)
    );
    assert_eq!(
        kind_at(&tokens, span_of(text, "q.x", 0)),
        None,
        "the whole projection is not one token"
    );
    let qx = text.find("q.x").expect("the template field access") + 2;
    assert_eq!(
        kind_at(&tokens, (qx as u32, (qx + 1) as u32)),
        Some(SemanticKind::Property),
        "the field use inside the template"
    );
    assert_eq!(
        kind_at(&tokens, span_of(text, "// a comment", 0)),
        Some(SemanticKind::Comment)
    );
    assert_eq!(
        kind_at(&tokens, span_of(text, "1", 0)),
        Some(SemanticKind::Number)
    );
    assert_eq!(
        kind_at(&tokens, span_of(text, "=", 0)),
        Some(SemanticKind::Operator)
    );
    // F3 indexes struct-literal field initializers, so the name is exact.
    assert_eq!(
        kind_at(&tokens, span_of(text, "x", 1)),
        Some(SemanticKind::Property),
        "the initializer `x` names its field"
    );
    // Template text is a string; the interpolation braces are operators.
    assert_eq!(
        kind_at(&tokens, span_of(text, "${", 0)),
        Some(SemanticKind::Operator)
    );
}

#[test]
fn a_multi_line_comment_is_one_token_span() {
    let scratch = Scratch::new("analysis-tokens-comment");
    let path = scratch.path().join("main.tn");
    let text = "/* one\n   two */\nfunction main(): void { }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&path).expect("source id");
    let tokens = frontend.semantic_tokens(src);
    let (lo, hi) = span_of(text, "/* one\n   two */", 0);
    let comment = tokens
        .iter()
        .find(|token| token.span.lo.0 == lo)
        .expect("the block comment is a token");
    assert_eq!(comment.kind, SemanticKind::Comment);
    assert_eq!(comment.span.hi.0, hi);
}

#[test]
fn a_contextual_keyword_that_resolves_to_a_field_is_a_property() {
    let scratch = Scratch::new("analysis-tokens-keyword-name");
    let path = scratch.path().join("main.tn");
    let text = "struct S { read: i32 }\n\
                function main(): void {\n\
                \x20   let s = S { read: 3 };\n\
                \x20   let value = s.read;\n\
                }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&path).expect("source id");
    let tokens = frontend.semantic_tokens(src);
    for occurrence in 0..3 {
        assert_eq!(
            kind_at(&tokens, span_of(text, "read", occurrence)),
            Some(SemanticKind::Property),
            "`read` occurrence {occurrence} is a field, not a keyword"
        );
    }
}

#[test]
fn modifiers_mark_declarations_readonly_static_async_and_the_standard_library() {
    let scratch = Scratch::new("analysis-tokens-modifiers");
    let path = scratch.path().join("main.tn");
    let text = "import alloc.array.Array;\n\
                struct Point { x: i32 }\n\
                async function work(read p: Point, read n: i32): i32 { return n; }\n\
                function size(read a: Array<i32>): usize { return 0; }\n\
                function main(): void {\n\
                \x20   static let cached: i32 = 1;\n\
                \x20   let read q = cached;\n\
                \x20   print(q);\n\
                }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&path).expect("source id");
    let tokens = frontend.semantic_tokens(src);

    let point = token_at(&tokens, span_of(text, "Point", 0)).expect("struct declaration");
    assert!(has_modifier(point, SemanticModifier::Declaration));

    let work = token_at(&tokens, span_of(text, "work", 0)).expect("async function");
    assert!(has_modifier(work, SemanticModifier::Declaration));
    assert!(has_modifier(work, SemanticModifier::Async));

    let cached = token_at(&tokens, span_of(text, "cached", 0)).expect("static let");
    assert!(has_modifier(cached, SemanticModifier::Static));

    let q = token_at(&tokens, span_of(text, "q", 0)).expect("read binding");
    assert!(has_modifier(q, SemanticModifier::Readonly));
    let q_use = token_at(&tokens, span_of(text, "q", 1)).expect("read use");
    assert!(has_modifier(q_use, SemanticModifier::Readonly));

    let array = token_at(&tokens, span_of(text, "Array", 1)).expect("stdlib type use");
    assert!(has_modifier(array, SemanticModifier::DefaultLibrary));
}

#[test]
fn import_segments_alias_uses_compound_assignment_and_known_members_are_colored() {
    let scratch = Scratch::new("analysis-tokens-members");
    let path = scratch.path().join("main.tn");
    let text = "import alloc.array.Array;\n\
                type Num = i32;\n\
                struct Point { x: i32 }\n\
                function main(): void {\n\
                \x20   let v: Num = 1;\n\
                \x20   v += 2;\n\
                \x20   let text = \"abc\";\n\
                \x20   let len = text.len();\n\
                \x20   let size: i64 = i32.Size;\n\
                \x20   for field f of Point.Fields { print(f.name); }\n\
                \x20   print(v);\n\
                }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&path).expect("source id");
    let tokens = frontend.semantic_tokens(src);

    assert_eq!(
        kind_at(&tokens, span_of(text, "alloc", 0)),
        Some(SemanticKind::Namespace)
    );
    assert_eq!(
        kind_at(&tokens, span_of(text, "array", 0)),
        Some(SemanticKind::Namespace)
    );
    assert_eq!(
        kind_at(&tokens, span_of(text, "Array", 0)),
        Some(SemanticKind::Struct),
        "the named-import segment is the declaration"
    );
    assert_eq!(
        kind_at(&tokens, span_of(text, "Num", 0)),
        Some(SemanticKind::Type)
    );
    assert_eq!(
        kind_at(&tokens, span_of(text, "Num", 1)),
        Some(SemanticKind::Type)
    );
    assert_eq!(
        kind_at(&tokens, span_of(text, "+=", 0)),
        Some(SemanticKind::Operator)
    );
    assert_eq!(
        kind_at(&tokens, span_of(text, "len", 1)),
        Some(SemanticKind::Method),
        "the string's native `len`"
    );
    assert_eq!(
        kind_at(&tokens, span_of(text, "Size", 0)),
        Some(SemanticKind::Property),
        "the type property"
    );
    let f_use = text.find("f.name").expect("the handle use") as u32;
    assert_eq!(
        kind_at(&tokens, (f_use, f_use + 1)),
        Some(SemanticKind::Variable)
    );
    assert_eq!(
        kind_at(&tokens, span_of(text, "name", 0)),
        Some(SemanticKind::Property),
        "the structural handle's member"
    );
}

#[test]
fn nested_generic_delimiters_are_separate_operator_tokens() {
    let scratch = Scratch::new("analysis-tokens-generic-delimiters");
    let path = scratch.path().join("main.tn");
    let text = "struct Box<T> { value: T }\n\
                function take(read b: Box<Box<i32>>): void { }\n\
                function shift(): void { let x = 8 >> 1; print(x); }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&path).expect("source id");
    let tokens = frontend.semantic_tokens(src);
    let start = text.find("Box<Box<i32>>").expect("nested type") as u32;
    // `Box<Box<i32>>`: the outer `<`, the inner `<` and both `>` are
    // single-character operator tokens, including the merged `>>`.
    for offset in [3, 7, 11, 12] {
        let position = start + offset;
        assert_eq!(
            kind_at(&tokens, (position, position + 1)),
            Some(SemanticKind::Operator),
            "delimiter at byte {position}"
        );
    }
    assert!(
        token_at(&tokens, (start + 11, start + 13)).is_none(),
        "`>>` is split into two closing delimiters"
    );
    let shift = text.find(">> 1").expect("shift") as u32;
    assert_eq!(
        kind_at(&tokens, (shift, shift + 2)),
        Some(SemanticKind::Operator),
        "a shift `>>` is one two-byte operator"
    );
    assert!(
        token_at(&tokens, (shift, shift + 1)).is_none(),
        "a shift is not split"
    );
}

#[test]
fn a_range_returns_only_the_tokens_that_intersect_it() {
    let scratch = Scratch::new("analysis-tokens-range");
    let path = scratch.path().join("main.tn");
    let text = "struct Point { x: i32 }\nfunction main(): void { }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    let src = frontend.source_id(&path).expect("source id");
    let (lo, hi) = span_of(text, "struct Point { x: i32 }", 0);
    let tokens = frontend.semantic_tokens_in(src, Some((lo, hi)));
    assert!(!tokens.is_empty());
    assert!(
        tokens
            .iter()
            .all(|token| token.span.hi.0 > lo && token.span.lo.0 < hi),
        "{tokens:?}"
    );
    assert!(kind_at(&tokens, span_of(text, "main", 0)).is_none());
}
