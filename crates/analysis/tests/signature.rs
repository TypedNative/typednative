//! Signature help conformance (Phase 56 section 5.17, T56.8.35).

use std::path::Path;

use analysis::{AnalysisOptions, Frontend, Overlay, Project, SignatureHelp};
use test_support::scratch::Scratch;

fn write(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
}

/// The help at the byte of `needle`'s first occurrence plus `offset`.
fn help(
    frontend: &Frontend,
    path: &Path,
    text: &str,
    needle: &str,
    offset: usize,
) -> Option<SignatureHelp> {
    let src = frontend.source_id(path).expect("source id");
    let byte = (text.find(needle).expect("needle") + offset) as u32;
    frontend.signature_help(src, byte)
}

#[test]
fn a_free_function_reports_its_parameters_and_the_active_index() {
    let scratch = Scratch::new("analysis-signature-free");
    let path = scratch.path().join("main.tn");
    let text = "function greet(read name: string, move times: i32): bool {\n\
                \x20   return times > 0;\n\
                }\n\
                function main(): void {\n\
                \x20   let ok = greet(\"a\", 2);\n\
                }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );

    let inside = help(&frontend, &path, text, "greet(\"a\"", "greet(\"".len())
        .expect("inside the first argument");
    assert_eq!(
        inside.label,
        "function greet(name: string, move times: i32): bool"
    );
    assert_eq!(
        inside.parameters,
        vec!["name: string".to_string(), "move times: i32".to_string()]
    );
    assert_eq!(inside.active, Some(0));

    let comma = help(&frontend, &path, text, ", 2);", 0).expect("at the comma");
    assert_eq!(comma.active, Some(1), "the second parameter is active");

    let last =
        help(&frontend, &path, text, ", 2);", ", 2".len()).expect("before the closing parenthesis");
    assert_eq!(last.active, Some(1), "the last parameter stays clamped");

    assert!(
        help(&frontend, &path, text, "greet(\"a\"", 1).is_none(),
        "the callee name is not an argument"
    );
    assert!(
        help(
            &frontend,
            &path,
            text,
            "greet(\"a\", 2);",
            "greet(\"a\", 2)".len()
        )
        .is_none(),
        "after the closing parenthesis"
    );
}

#[test]
fn a_method_call_omits_the_receiver() {
    let scratch = Scratch::new("analysis-signature-method");
    let path = scratch.path().join("main.tn");
    let text = "struct Counter { n: i32 }\n\
                extension Counter {\n\
                \x20   function bumped(read self, by: i32): i32 {\n\
                \x20       return self.n + by;\n\
                \x20   }\n\
                }\n\
                function main(): void {\n\
                \x20   let c = Counter { n: 1 };\n\
                \x20   let v = c.bumped(2);\n\
                }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );

    let answer = help(&frontend, &path, text, "c.bumped(2)", "c.bumped(".len() + 1)
        .expect("inside the argument");
    assert_eq!(answer.label, "function bumped(by: i32): i32");
    assert_eq!(answer.parameters, vec!["by: i32".to_string()]);
    assert_eq!(answer.active, Some(0));
    assert!(
        help(&frontend, &path, text, "c.bumped(2)", 2).is_none(),
        "the receiver is not inside the argument list"
    );
}

#[test]
fn an_associated_function_has_no_receiver_and_no_active_parameter() {
    let scratch = Scratch::new("analysis-signature-associated");
    let path = scratch.path().join("main.tn");
    let text = "struct Counter { n: i32 }\n\
                extension Counter {\n\
                \x20   function zero(): Counter {\n\
                \x20       return Counter { n: 0 };\n\
                \x20   }\n\
                }\n\
                function main(): void {\n\
                \x20   let c = Counter.zero();\n\
                }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );

    let answer = help(
        &frontend,
        &path,
        text,
        "Counter.zero()",
        "Counter.zero(".len(),
    )
    .expect("between the parentheses");
    assert_eq!(answer.label, "function zero(): Counter");
    assert!(answer.parameters.is_empty());
    assert_eq!(answer.active, None);
}

#[test]
fn a_nested_call_reports_the_innermost_signature() {
    let scratch = Scratch::new("analysis-signature-nested");
    let path = scratch.path().join("main.tn");
    let text = "function inner(read a: i32): i32 { return a; }\n\
                function outer(read a: i32, read b: i32): i32 { return a + b; }\n\
                function main(): void {\n\
                \x20   let v = outer(inner(1), 2);\n\
                }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );

    let inner =
        help(&frontend, &path, text, "inner(1)", "inner(".len()).expect("inside the inner call");
    assert_eq!(inner.label, "function inner(a: i32): i32");
    assert_eq!(inner.active, Some(0));

    // The comma after `inner(1)` belongs to `outer`.
    let outer = help(&frontend, &path, text, "inner(1), 2", "inner(1)".len())
        .expect("inside the outer call");
    assert_eq!(outer.label, "function outer(a: i32, b: i32): i32");
    assert_eq!(outer.active, Some(1));
}

#[test]
fn a_generic_declaration_reports_the_call_substitution() {
    let scratch = Scratch::new("analysis-signature-generic");
    let path = scratch.path().join("main.tn");
    let text = "function id<T>(read value: T): T { return value; }\n\
                function main(): void {\n\
                \x20   let n = id(1);\n\
                }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );

    let answer =
        help(&frontend, &path, text, "id(1)", "id(".len()).expect("inside the generic call");
    assert_eq!(answer.label, "function id(value: i32): i32");
    assert_eq!(answer.parameters, vec!["value: i32".to_string()]);
    assert_eq!(answer.active, Some(0));
}

#[test]
fn a_ufcs_call_shows_the_free_function_with_the_receiver_omitted() {
    let scratch = Scratch::new("analysis-signature-ufcs");
    let path = scratch.path().join("main.tn");
    let text = "struct Counter { n: i32 }\n\
                function bumped(read c: Counter, by: i32): i32 { return c.n + by; }\n\
                function main(): void {\n\
                \x20   let c = Counter { n: 1 };\n\
                \x20   let v = c.bumped(2);\n\
                }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );

    let answer = help(&frontend, &path, text, "c.bumped(2)", "c.bumped(".len())
        .expect("inside the rewritten call");
    assert_eq!(answer.label, "function bumped(by: i32): i32");
    assert_eq!(answer.parameters, vec!["by: i32".to_string()]);
    assert_eq!(answer.active, Some(0));
}

#[test]
fn an_overload_call_reports_the_selected_member() {
    let scratch = Scratch::new("analysis-signature-overload");
    let path = scratch.path().join("main.tn");
    let text = "// Shows an integer.\n\
                function show_i32(read x: i32): i32 { return x; }\n\
                // Shows a boolean.\n\
                function show_bool(read x: bool): i32 { return 1; }\n\
                function show = overload { show_i32, show_bool };\n\
                function main(): void {\n\
                \x20   let v = show(1);\n\
                \x20   let b = show(true);\n\
                }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );

    let answer =
        help(&frontend, &path, text, "show(1)", "show(".len()).expect("inside the overload call");
    assert_eq!(answer.label, "function show_i32(x: i32): i32");
    assert_eq!(answer.active, Some(0));
    assert_eq!(answer.candidates.len(), 2, "{answer:?}");
    assert_eq!(answer.candidates[0].label, "function show_i32(x: i32): i32");
    assert_eq!(
        answer.candidates[1].label,
        "function show_bool(x: bool): i32"
    );
    assert_eq!(
        answer.candidates[0].documentation.as_deref(),
        Some("Shows an integer.")
    );
    assert_eq!(
        answer.candidates[1].documentation.as_deref(),
        Some("Shows a boolean.")
    );
    assert_eq!(answer.active_signature, 0);

    let selected_bool = help(&frontend, &path, text, "show(true)", "show(".len())
        .expect("inside the bool overload call");
    assert_eq!(selected_bool.label, "function show_bool(x: bool): i32");
    assert_eq!(selected_bool.active_signature, 1, "{selected_bool:?}");
}

#[test]
fn a_prelude_builtin_reports_its_table_signature() {
    let scratch = Scratch::new("analysis-signature-builtin");
    let path = scratch.path().join("main.tn");
    let text = "function main(): void {\n\
                \x20   let n = size_of<i32>();\n\
                \x20   print(n);\n\
                }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );

    let size_of = help(
        &frontend,
        &path,
        text,
        "size_of<i32>(",
        "size_of<i32>(".len(),
    )
    .expect("inside size_of");
    assert_eq!(size_of.label, "function size_of(): usize");
    assert!(size_of.parameters.is_empty(), "{size_of:?}");
    assert_eq!(size_of.active, None);

    let print = help(&frontend, &path, text, "print(n)", "print(".len()).expect("inside print");
    assert_eq!(print.label, "function print(value: unknown): void");
    assert_eq!(print.parameters, vec!["value: unknown".to_string()]);
    assert_eq!(print.active, Some(0));
    assert_eq!(
        print.candidates[0].documentation.as_deref(),
        Some("Prints a value without a trailing newline.")
    );
}

#[test]
fn a_generic_method_receiver_substitutes_its_type_arguments() {
    let scratch = Scratch::new("analysis-signature-generic-method");
    let path = scratch.path().join("main.tn");
    let text = "struct Box<T> {\n\
                \x20   value: T,\n\
                \x20   function get(read self): T { return self.value; }\n\
                }\n\
                function main(): void {\n\
                \x20   let b = Box<i32>(1);\n\
                \x20   let n = b.get();\n\
                }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );

    let answer = help(&frontend, &path, text, "b.get()", "b.get(".len())
        .expect("inside the generic method call");
    assert_eq!(answer.label, "function get(): i32");
    assert_eq!(answer.parameters, Vec::<String>::new());
}

#[test]
fn a_function_value_call_uses_the_function_type() {
    let scratch = Scratch::new("analysis-signature-function-value");
    let path = scratch.path().join("main.tn");
    let text = "function main(): void {\n\
                \x20   let g: function(i32) -> i32 = (x: i32) => x;\n\
                \x20   let n = g(1);\n\
                }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );

    let answer = help(&frontend, &path, text, "g(1)", "g(".len()).expect("inside g(1)");
    assert_eq!(answer.label, "function g(i32): i32");
    assert_eq!(answer.parameters, vec!["i32".to_string()]);
    assert_eq!(answer.active, Some(0));
    assert_eq!(answer.candidates.len(), 1);
    assert_eq!(answer.candidates[0].documentation, None);
}
