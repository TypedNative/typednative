//! Inlay-hint conformance (Phase 56 section 5.13, T56.8.15).

use analysis::{AnalysisOptions, InlayKind, Overlay, Project};
use test_support::scratch::Scratch;

fn write(path: &std::path::Path, text: &str) {
    std::fs::write(path, text).unwrap();
}

#[test]
fn only_unannotated_let_bindings_get_a_type_hint() {
    let scratch = Scratch::new("analysis-inlay");
    let path = scratch.path().join("main.tn");
    let text = "function main(): void {\n\
                \x20   let first = 1;\n\
                \x20   let annotated: i64 = 2;\n\
                \x20   let (a, b) = (3, 4);\n\
                \x20   for i of [5, 6] { }\n\
                \x20   let second = first + 1;\n\
                }\n\
                struct Holder {\n\
                \x20   value: i32,\n\
                \x20   function get(read self): i32 { let copy = self.value; return copy; }\n\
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
    let hints = frontend.inlay_hints(src, None);
    assert_eq!(hints.len(), 4, "{hints:?}");
    assert!(hints.iter().all(|hint| hint.kind == InlayKind::Type));

    let first = text.find("first").unwrap() as u32 + "first".len() as u32;
    let index = text.find("for i of").unwrap() as u32 + "for i".len() as u32;
    let second = text.find("second").unwrap() as u32 + "second".len() as u32;
    let copy = text.find("copy").unwrap() as u32 + "copy".len() as u32;
    assert_eq!(hints[0].offset.0, first);
    assert_eq!(hints[0].label, ": i32");
    assert_eq!(hints[1].offset.0, index);
    assert_eq!(hints[1].label, ": i32");
    assert_eq!(hints[2].offset.0, second);
    assert_eq!(hints[2].label, ": i32");
    assert_eq!(hints[3].offset.0, copy);
    assert_eq!(hints[3].label, ": i32");

    // The request range filters hints; a hint outside it is not returned.
    let lo = text.find("let first").unwrap() as u32;
    let hi = text.find("let annotated").unwrap() as u32;
    let filtered = frontend.inlay_hints(src, Some((lo, hi)));
    assert_eq!(filtered.len(), 1, "{filtered:?}");
    assert_eq!(filtered[0].offset.0, first);
}

#[test]
fn access_modes_and_unannotated_closure_parameters_are_shown() {
    let scratch = Scratch::new("analysis-inlay-access-closure");
    let path = scratch.path().join("main.tn");
    let text = "function main(): void {\n\
                \x20   let write total = 1;\n\
                \x20   for read value of [1, 2] { print(value); }\n\
                \x20   let f: function(i32) -> i32 = (x) => x;\n\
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
    let hints = frontend.inlay_hints(src, None);
    let labels: Vec<&str> = hints.iter().map(|hint| hint.label.as_str()).collect();
    assert_eq!(
        labels,
        vec![": i32 [write]", ": i32 [read]", ": i32"],
        "{hints:?}"
    );
}

#[test]
fn structural_loop_handles_are_labelled() {
    let scratch = Scratch::new("analysis-inlay-handles");
    let path = scratch.path().join("main.tn");
    let text = "struct Point { x: i32 }\n\
                function main(): void {\n\
                \x20   for type T of [i32, i64] { let value: T = undefined; }\n\
                \x20   for field f of Point.Fields { print(f.name); }\n\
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
    let hints = frontend.inlay_hints(src, None);
    let labels: Vec<&str> = hints.iter().map(|hint| hint.label.as_str()).collect();
    assert!(labels.contains(&": type handle"), "{hints:?}");
    assert!(labels.contains(&": field handle"), "{hints:?}");
}

#[test]
fn a_nominal_binding_is_named_in_the_hint() {
    let scratch = Scratch::new("analysis-inlay-nominal");
    let path = scratch.path().join("main.tn");
    let text = "struct Point { x: i32 }\n\
                function main(): void {\n\
                \x20   let p = Point { x: 1 };\n\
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
    let hints = frontend.inlay_hints(src, None);
    assert_eq!(hints.len(), 1, "{hints:?}");
    assert_eq!(hints[0].label, ": Point");
}

#[test]
fn a_binding_whose_type_stayed_open_gets_no_hint() {
    let scratch = Scratch::new("analysis-inlay-open");
    let path = scratch.path().join("main.tn");
    let text = "function main(): void {\n    let value = none;\n}\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    let src = frontend.source_id(&path).expect("source id");
    let hints = frontend.inlay_hints(src, None);
    assert!(
        hints.is_empty(),
        "an open binding must not get a guessed type: {hints:?}"
    );
}

#[test]
fn a_for_and_a_match_binding_get_a_type_hint() {
    let scratch = Scratch::new("analysis-inlay-for-match");
    let path = scratch.path().join("main.tn");
    let text = "enum Shape { Circle(i32), Empty }\n\
                function main(): void {\n\
                \x20   for value of [1, 2] { print(value); }\n\
                \x20   let shape = Shape.Circle(3);\n\
                \x20   match (shape) { .Circle(radius) => { print(radius); }, .Empty => { } }\n\
                \x20   let maybe: i32? = 4;\n\
                \x20   if (let some(payload) = maybe) { print(payload); }\n\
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
    let hints = frontend.inlay_hints(src, None);
    let labels: Vec<(u32, &str)> = hints
        .iter()
        .map(|hint| (hint.offset.0, hint.label.as_str()))
        .collect();
    assert!(
        labels.contains(&(
            text.find("for value").unwrap() as u32 + "for value".len() as u32,
            ": i32"
        )),
        "{hints:?}"
    );
    assert!(
        labels.contains(&(
            text.find(".Circle(radius)").unwrap() as u32
                + ".Circle(".len() as u32
                + "radius".len() as u32,
            ": i32"
        )),
        "{hints:?}"
    );
    assert!(
        labels.contains(&(
            text.find("some(payload)").unwrap() as u32
                + "some(".len() as u32
                + "payload".len() as u32,
            ": i32"
        )),
        "{hints:?}"
    );
    let shape = text.find("let shape").unwrap() as u32 + "let shape".len() as u32;
    assert!(labels.contains(&(shape, ": Shape")), "{hints:?}");
}

#[test]
fn a_call_argument_gets_its_parameter_name() {
    let scratch = Scratch::new("analysis-inlay-call");
    let path = scratch.path().join("main.tn");
    let text = "struct Point {\n\
                \x20   x: i32,\n\
                \x20   function scaled(read self, factor: i32): i32 { return self.x * factor; }\n\
                }\n\
                function add(left: i32, right: i32): i32 { return left + right; }\n\
                function main(): void {\n\
                \x20   let p = Point { x: 2 };\n\
                \x20   print(add(1, 2));\n\
                \x20   print(p.scaled(3));\n\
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
    let hints = frontend.inlay_hints(src, None);
    let parameter: Vec<&str> = hints
        .iter()
        .filter(|hint| hint.kind == InlayKind::Parameter)
        .map(|hint| hint.label.as_str())
        .collect();
    assert_eq!(
        parameter,
        vec!["left: ", "right: ", "factor: "],
        "{hints:?}"
    );
    assert_eq!(
        hints
            .iter()
            .filter(|hint| hint.kind == InlayKind::Parameter)
            .map(|hint| hint.offset.0)
            .collect::<Vec<_>>(),
        vec![
            text.find("add(1").unwrap() as u32 + "add(".len() as u32,
            text.find("1, 2").unwrap() as u32 + "1, ".len() as u32,
            text.find("scaled(3").unwrap() as u32 + "scaled(".len() as u32,
        ]
    );
}

#[test]
fn a_self_naming_argument_gets_no_parameter_hint() {
    let scratch = Scratch::new("analysis-inlay-self-named");
    let path = scratch.path().join("main.tn");
    let text = "function twice(value: i32): i32 { return value * 2; }\n\
                function main(): void {\n\
                \x20   let value = 3;\n\
                \x20   print(twice(value));\n\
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
    let hints = frontend.inlay_hints(src, None);
    assert!(
        hints.iter().all(|hint| hint.kind != InlayKind::Parameter),
        "an argument that already spells the parameter name gets no hint: {hints:?}"
    );
}

#[test]
fn implicit_numeric_widening_and_promoted_operator_results_are_shown() {
    let scratch = Scratch::new("analysis-inlay-numeric");
    let path = scratch.path().join("main.tn");
    let text = "function main(): void {\n\
                \x20   let narrow: i16 = 10;\n\
                \x20   let other: i64 = 20;\n\
                \x20   let twin: i16 = 30;\n\
                \x20   let wide: i64 = narrow;\n\
                \x20   let sum = narrow + other;\n\
                \x20   let same = narrow + twin;\n\
                \x20   let cmp = narrow < other;\n\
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
    let hints = frontend.inlay_hints(src, None);
    let hints: Vec<(u32, &str)> = hints
        .iter()
        .map(|hint| (hint.offset.0, hint.label.as_str()))
        .collect();
    let wide_use =
        text.find("let wide: i64 = narrow").unwrap() as u32 + "let wide: i64 = ".len() as u32;
    assert!(
        hints.contains(&(wide_use, "as i64 ")),
        "the assignment widens `narrow`: {hints:?}"
    );
    let operand = text.find("narrow + other").unwrap() as u32;
    assert!(
        hints.contains(&(operand, "as i64 ")),
        "the operator widens its left operand: {hints:?}"
    );
    let end = operand + "narrow + other".len() as u32;
    assert!(
        hints.contains(&(end, ": i64")),
        "the promoted operator result: {hints:?}"
    );
    let same = text.find("narrow + twin").unwrap() as u32;
    assert!(
        !hints.contains(&(same, "as i16 ")),
        "a same-type operand is not widened: {hints:?}"
    );
    let same_end = same + "narrow + twin".len() as u32;
    assert!(
        !hints.contains(&(same_end, ": i16")),
        "a same-type operator gets no result hint: {hints:?}"
    );
    let comparison = text.find("narrow < other").unwrap() as u32;
    assert!(
        hints.contains(&(comparison, "as i64 ")),
        "the comparison widens its left operand: {hints:?}"
    );
    let comparison_end = comparison + "narrow < other".len() as u32;
    assert!(
        !hints.contains(&(comparison_end, ": bool")),
        "a comparison gets no result hint: {hints:?}"
    );
}

#[test]
fn a_generic_call_in_a_promoted_operator_gets_both_hints() {
    let scratch = Scratch::new("analysis-inlay-numeric-generic");
    let path = scratch.path().join("main.tn");
    let text = "function id<T>(value: T): T { return value; }\n\
                function main(): void {\n\
                \x20   let narrow: i16 = 10;\n\
                \x20   let other: i64 = 20;\n\
                \x20   let sum = id(narrow) + other;\n\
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
    let hints = frontend.inlay_hints(src, None);
    let hints: Vec<(u32, &str)> = hints
        .iter()
        .map(|hint| (hint.offset.0, hint.label.as_str()))
        .collect();
    let call = text.find("id(narrow)").unwrap() as u32;
    assert!(
        hints.contains(&(call, "as i64 ")),
        "the generic call widens to the operator's common type: {hints:?}"
    );
    let end = call + "id(narrow) + other".len() as u32;
    assert!(
        hints.contains(&(end, ": i64")),
        "the promoted operator result: {hints:?}"
    );
}
