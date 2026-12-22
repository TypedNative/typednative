use analysis::{AnalysisOptions, Frontend, HighlightKind, InlayKind, Overlay, Project};
use test_support::scratch::Scratch;

#[test]
fn hover_imports_respect_the_requested_source() {
    let scratch = Scratch::new("analysis-hover-import-source");
    let main = scratch.path().join("main.tn");
    let library = scratch.path().join("library.tn");
    std::fs::write(&main, "import library;\nfunction main(): void {}\n").unwrap();
    std::fs::write(&library, "export const count: i32 = 1;\n").unwrap();
    let frontend =
        Project::new(&main, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&library).unwrap();
    let hover = frontend.hover(src, 13).unwrap();
    assert_eq!(hover.def, frontend.def_at(src, 13));
    assert!(hover.def.is_some());
    assert_eq!(
        hover.declaration.as_deref(),
        Some("export const count: i32 = 1;")
    );
    assert_eq!(hover.declaration_span.unwrap().src, src);
    let main_src = frontend.source_id(&main).unwrap();
    assert_eq!(
        frontend.hover(main_src, 8).unwrap().type_name.as_deref(),
        Some("module library")
    );
}

#[test]
fn hover_and_completion_callers_keep_source_identity_at_matching_offsets() {
    let scratch = Scratch::new("analysis-query-caller-sources");
    let main = scratch.path().join("main.tn");
    let library = scratch.path().join("library.tn");
    let prefix = "import library;\n";
    let body = "@repr(C) struct Point { main_field: i32 }\n\
                function example(): void { let s = \"a\"; let n = s.len(); let p = Point { main_field: 1 }; }\n";
    let main_text = format!("{prefix}{body}function main(): void {{}}\n");
    let library_text = format!(
        "{}{}",
        " ".repeat(prefix.len()),
        body.replace("main_field", "side_field")
    );
    std::fs::write(&main, &main_text).unwrap();
    std::fs::write(&library, &library_text).unwrap();
    let frontend =
        Project::new(&main, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    for (path, text, own_field, foreign_field) in [
        (&main, &main_text, "main_field", "side_field"),
        (&library, &library_text, "side_field", "main_field"),
    ] {
        let src = frontend.source_id(path).unwrap();
        for needle in ["repr(C)", "len()"] {
            let hover = frontend
                .hover(src, text.find(needle).unwrap() as u32)
                .unwrap();
            assert_eq!(
                hover
                    .declaration_span
                    .unwrap_or_else(|| panic!("{needle} in {path:?}: {hover:?}"))
                    .src,
                src,
                "{needle}"
            );
        }
        let byte = text.rfind(own_field).unwrap() as u32;
        let candidates = frontend.completion(src, byte);
        assert!(
            candidates
                .iter()
                .any(|candidate| candidate.name == own_field),
            "{candidates:?}"
        );
        assert!(
            !candidates
                .iter()
                .any(|candidate| candidate.name == foreign_field),
            "{candidates:?}"
        );
    }
}

#[test]
fn signature_help_visits_try_else_residuals() {
    check_residuals("analysis-residual-signature", |frontend, src, _, byte| {
        let answer = frontend.signature_help(src, byte).expect("residual call");
        assert_eq!(answer.label, "function fallback(value: i32): i32");
        assert_eq!(answer.active, Some(0));
        assert!(frontend.signature_help(src, byte - 1).is_none());
    });
}

#[test]
fn inlay_hints_visit_try_else_residuals() {
    check_residuals("analysis-residual-inlay", |frontend, src, _, byte| {
        assert!(frontend.inlay_hints(src, None).iter().any(|hint| {
            hint.offset.0 == byte && hint.kind == InlayKind::Parameter && hint.label == "value: "
        }));
    });
}

#[test]
fn call_hierarchy_visits_try_else_residuals() {
    check_residuals("analysis-residual-hierarchy", |frontend, src, text, _| {
        let run = frontend.prepare_call_hierarchy(src, text.find("run(").unwrap() as u32);
        let outgoing = frontend.outgoing_calls(&run[0].data);
        assert_eq!(outgoing.len(), 1, "{outgoing:?}");
        assert_eq!(outgoing[0].entry.name, "fallback");
        assert_eq!(outgoing[0].call_sites.len(), 1);
    });
}

#[test]
fn selection_ranges_visit_try_else_residuals() {
    check_residuals(
        "analysis-residual-selection",
        |frontend, src, text, byte| {
            let start = text.rfind("fallback(").unwrap() as u32;
            let end = start + text[start as usize..].find(')').unwrap() as u32 + 1;
            assert!(frontend
                .selection_ranges(src, byte)
                .iter()
                .any(|span| { span.src == src && span.lo.0 == start && span.hi.0 == end }));
        },
    );
}

fn check_residuals(tag: &str, check: impl Fn(&Frontend, span::SourceId, &str, u32)) {
    let scratch = Scratch::new(tag);
    let main = scratch.path().join("main.tn");
    for residual in [
        "fallback(2)",
        "{ fallback(2) }",
        "(let error) { return fallback(error); }",
    ] {
        let text = format!(
            "function fallback(value: i32): i32 {{ return value; }}\n\
             function run(r: Result<i32, i32>): i32 {{\n\
             return try r else {residual};\n}}\nfunction main(): void {{}}\n"
        );
        std::fs::write(&main, &text).unwrap();
        let frontend =
            Project::new(&main, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
        assert!(
            frontend.diagnostics.is_empty(),
            "{residual}: {:?}",
            frontend.diagnostics
        );
        let src = frontend.source_id(&main).unwrap();
        let byte = (text.rfind("fallback(").unwrap() + "fallback(".len()) as u32;
        check(&frontend, src, &text, byte);
    }
}

#[test]
fn highlights_classify_assignments_in_try_else_residuals_as_writes() {
    let scratch = Scratch::new("analysis-highlight-residuals");
    let main = scratch.path().join("main.tn");
    for residual in [
        "{ value = 2; value }",
        "(let error) { value = 2; return error; }",
    ] {
        let text = format!("function run(r: Result<i32, i32>): i32 {{ let write value = 1; return try r else {residual}; }} function main(): void {{}}");
        std::fs::write(&main, &text).unwrap();
        let frontend =
            Project::new(&main, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
        assert!(
            frontend.diagnostics.is_empty(),
            "{:?}",
            frontend.diagnostics
        );
        let src = frontend.source_id(&main).unwrap();
        let byte = text.find("value = 2").unwrap() as u32;
        assert!(frontend
            .document_highlights(src, byte)
            .iter()
            .any(|highlight| {
                highlight.span.lo.0 == byte && highlight.kind == HighlightKind::Write
            }));
    }
}

#[test]
fn hover_recognizes_group_attribute_source_tokens() {
    let scratch = Scratch::new("analysis-hover-group-attribute");
    let main = scratch.path().join("main.tn");
    let text = "// @group_attr is a comment\n@group_attr(@group_attr(@inline))\nfunction helper(): i32 { return 1; }\nfunction main(): void { let s = \"@group_attr\"; }\n";
    std::fs::write(&main, text).unwrap();
    let frontend =
        Project::new(&main, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&main).unwrap();
    for (offset, _) in text.match_indices("group_attr").skip(1).take(2) {
        let hover = frontend
            .hover(src, offset as u32)
            .expect("group wrapper hover");
        assert_eq!(
            hover.declaration.as_deref(),
            Some("attribute `@group_attr(@attribute, ...)`")
        );
        let span = hover.declaration_span.unwrap();
        assert_eq!(span.src, src);
        assert_eq!(
            (span.lo.0, span.hi.0),
            (offset as u32, (offset + "group_attr".len()) as u32)
        );
    }
    assert!(frontend
        .hover(src, text.find("group_attr").unwrap() as u32)
        .unwrap()
        .declaration
        .is_none());
    assert!(frontend
        .hover(src, text.rfind("group_attr").unwrap() as u32)
        .unwrap()
        .declaration
        .is_none());
}

#[test]
fn signature_help_preserves_nested_expression_bodies() {
    let scratch = Scratch::new("analysis-signature-expression-bodies");
    let main = scratch.path().join("main.tn");
    let text = "function inner(value: i32): i32 { return value; }\n\
                function outer(value: i32): i32 { return value; }\n\
                function main(): void {\n\
                let a = if (true) { outer(inner(1)) } else { outer(inner(2)) };\n\
                let b = match (true) { true => outer(inner(3)), false => outer(inner(4)), };\n\
                let closure = () => { return outer(inner(5)); };\n\
                let c = { outer(inner(6)) };\n}\n";
    std::fs::write(&main, text).unwrap();
    let frontend =
        Project::new(&main, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&main).unwrap();
    for value in 1..=6 {
        let needle = format!("inner({value})");
        let byte = (text.find(&needle).unwrap() + "inner(".len()) as u32;
        assert_eq!(
            frontend.signature_help(src, byte).unwrap().label,
            "function inner(value: i32): i32"
        );
        assert_eq!(
            frontend.signature_help(src, byte + 2).unwrap().label,
            "function outer(value: i32): i32"
        );
    }
}
