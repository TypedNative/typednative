//! Session conformance (Phase 56 sections 5.3, 5.5-5.8).

use std::path::Path;

use analysis::{AnalysisOptions, FormatOptions, Overlay};
use test_support::scratch::Scratch;
use typednative_lsp::position::{Position, Range};
use typednative_lsp::protocol::{HighlightKind, LinkTarget, RenameError, Severity};
use typednative_lsp::session::Session;

fn write(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
}

fn position(line: u32, character: u32) -> Position {
    Position { line, character }
}

fn range(start: (u32, u32), end: (u32, u32)) -> Range {
    Range {
        start: position(start.0, start.1),
        end: position(end.0, end.1),
    }
}

#[test]
fn an_untitled_input_analyzes_from_the_overlay() {
    let scratch = Scratch::new("lsp-untitled-session");
    let path = scratch.path().join("untitled_1.tn");
    let text = "function add(read a: i32, read b: i32): i32 {\n\
                \x20   return a + b;\n\
                }\n\
                function main(): void {\n\
                \x20   let value: i32 = 1;\n\
                \x20   print(add(1, value));\n\
                }\n";
    let mut overlay = Overlay::default();
    overlay.set(&path, text);
    let mut session = Session::new(AnalysisOptions::default());
    session.set_virtual_input(&path);
    let files = session
        .analyze_frontend(1, &overlay)
        .expect("the untitled front end");
    assert!(
        files
            .values()
            .flatten()
            .all(|diagnostic| diagnostic.severity != Severity::Error),
        "the untitled buffer has no errors: {files:?}"
    );

    let hover = session
        .hover(&path, position(0, 10))
        .expect("hover on the function");
    assert!(
        hover.contents.contains("function add"),
        "{}",
        hover.contents
    );
    assert!(
        !session.semantic_tokens(&path).is_empty(),
        "the untitled buffer produces tokens"
    );

    let edits = session
        .rename(&path, position(4, 9), "amount")
        .expect("rename the local");
    assert_eq!(edits.len(), 1, "{edits:?}");
    assert_eq!(edits[0].0, analysis::normalize_path(&path));
    assert_eq!(
        session
            .rename(&analysis::normalize_path(&path), position(4, 9), "amount")
            .expect("rename through the normalized alias of the same buffer"),
        edits,
        "both path forms must identify the same untitled buffer"
    );
    assert_eq!(edits[0].1.len(), 2, "declaration and use: {:?}", edits[0].1);
    assert!(
        edits[0].1.iter().all(|edit| edit.new_text == "amount"),
        "{:?}",
        edits[0].1
    );

    let semantic = session.analyze_semantics(1).expect("semantics");
    assert!(
        semantic
            .values()
            .flatten()
            .all(|diagnostic| diagnostic.severity != Severity::Error),
        "the untitled semantic stage is clean: {semantic:?}"
    );
}

#[test]
fn the_semantic_stage_publishes_the_union_and_rejects_a_stale_generation() {
    let scratch = Scratch::new("lsp-semantic");
    let path = scratch.path().join("main.tn");
    write(
        &path,
        "function two(write a: i32, write b: i32): void {\n\
         \x20   a = a + 1;\n\
         \x20   b = b + 1;\n\
         }\n\
         function main(): void {\n\
         \x20   let write x: i32 = 1;\n\
         \x20   two(x, x);\n\
         \x20   print(x);\n\
         }\n",
    );
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    let front = session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");
    assert!(
        front
            .values()
            .flatten()
            .all(|diagnostic| diagnostic.severity != Severity::Error),
        "no front-end error: {front:?}"
    );
    let semantic = session.analyze_semantics(1).expect("semantics");
    assert!(
        semantic
            .values()
            .flatten()
            .any(|diagnostic| diagnostic.code == "E1102"),
        "expected E1102, got {:?}",
        semantic
            .values()
            .flatten()
            .map(|d| d.code.clone())
            .collect::<Vec<_>>()
    );
    assert!(
        session.analyze_semantics(0).is_none(),
        "a stale generation must not run"
    );
}

#[test]
fn hover_definition_and_rename_a_local() {
    let scratch = Scratch::new("lsp-local");
    let path = scratch.path().join("main.tn");
    let text = "function main(): void {\n    let value = 40;\n    println(value);\n}\n";
    write(&path, text);
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");

    let use_position = position(2, 14);
    let hover = session.hover(&path, use_position).expect("hover");
    assert!(hover.contents.contains("i32"), "{}", hover.contents);
    assert!(
        hover.contents.contains("let value = 40;"),
        "{}",
        hover.contents
    );

    let definition = session.definition(&path, use_position).expect("definition");
    assert_eq!(definition.range, range((1, 8), (1, 13)));

    let edits = session
        .rename(&path, use_position, "answer")
        .expect("rename");
    assert_eq!(edits.len(), 1);
    let (edit_path, edits) = &edits[0];
    assert_eq!(edit_path, &analysis::normalize_path(&path));
    assert_eq!(edits.len(), 2, "{edits:?}");
    assert_eq!(edits[0].range, range((1, 8), (1, 13)));
    assert_eq!(edits[1].range, range((2, 12), (2, 17)));
    assert!(edits.iter().all(|edit| edit.new_text == "answer"));
}

#[test]
fn hover_reports_documentation_and_nominal_type_text() {
    let scratch = Scratch::new("lsp-hover-docs");
    let path = scratch.path().join("main.tn");
    let text = "// A point with an x coordinate.\n\
                struct Point { x: i32 }\n\
                // Adds one to the value.\n\
                function add(read value: i32): i32 { return value + 1; }\n\
                function main(): void {\n\
                \x20   let p = Point { x: 1 };\n\
                \x20   let y = add(p.x);\n\
                }\n";
    write(&path, text);
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");

    let add = session.hover(&path, position(6, 13)).expect("hover on add");
    assert!(
        add.contents.contains("Adds one to the value."),
        "{}",
        add.contents
    );

    let point = session.hover(&path, position(6, 16)).expect("hover on p");
    assert!(
        point.contents.contains("Point") && !point.contents.contains("struct Point"),
        "the nominal type is named: {}",
        point.contents
    );
}

#[test]
fn a_live_rename_option_update_reaches_the_front_end_without_reanalysis() {
    let scratch = Scratch::new("lsp-rename-live");
    let app = scratch.path().join("app");
    std::fs::create_dir_all(app.join("dep")).unwrap();
    write(
        &app.join("package.tn.json"),
        r#"{ "name": "app", "version": "0.1.0", "dependencies": { "dep": { "path": "./dep" } } }"#,
    );
    write(
        &app.join("dep").join("package.tn.json"),
        r#"{ "name": "dep", "version": "0.1.0" }"#,
    );
    let dependency = app.join("dep").join("thing.tn");
    write(&dependency, "export struct Thing { n: i32 }\n");
    let root = app.join("main.tn");
    write(
        &root,
        "import dep.thing.Thing;\nfunction main(): void { let x: Thing = Thing { n: 1 }; }\n",
    );

    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&root);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");
    let refused = session
        .rename(&dependency, position(0, 16), "Other")
        .expect_err("the default refuses a dependency declaration");
    assert!(
        matches!(refused, RenameError::OutsideRootPackage),
        "{refused:?}"
    );

    // The live option update must be visible to the already-analyzed front end;
    // no second analyze_frontend call happens before the rename.
    session.configure_rename(true, false);
    let edits = session
        .rename(&dependency, position(0, 16), "Other")
        .expect("the configured rename accepts the dependency");
    assert_eq!(edits.len(), 2, "{edits:?}");
    assert!(edits
        .iter()
        .any(|(path, _)| path.file_name().and_then(|name| name.to_str()) == Some("thing.tn")));
    assert!(edits
        .iter()
        .any(|(path, _)| path.file_name().and_then(|name| name.to_str()) == Some("main.tn")));
}

#[test]
fn prepare_rename_reports_the_identifier_and_refuses_an_unsupported_category() {
    let scratch = Scratch::new("lsp-prepare-rename");
    let path = scratch.path().join("main.tn");
    let text = "struct Point { value: i32 }\n\
                function read_value(read p: Point): i32 { return p.value; }\n\
                function main(): void { }\n";
    write(&path, text);
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");

    // A field use reports its own exact span and current text.
    let target = session
        .prepare_rename(&path, position(1, 51))
        .expect("a field use is renameable");
    assert_eq!(target.range, range((1, 51), (1, 56)));
    assert_eq!(target.placeholder, "value");

    // A position that names nothing is NoDefinition (the protocol `null`).
    let none = session
        .prepare_rename(&path, position(2, 16))
        .expect_err("a position without a name");
    assert!(matches!(none, RenameError::NoDefinition), "{none:?}");

    // The entry point is refused, like `rename`.
    let entry = session
        .prepare_rename(&path, position(2, 9))
        .expect_err("the entry point is refused");
    assert!(
        matches!(entry, RenameError::Unsupported(ref kind) if kind.contains("main")),
        "{entry:?}"
    );
}

#[test]
fn a_field_renames_and_a_reserved_name_is_refused() {
    let scratch = Scratch::new("lsp-refusal");
    let path = scratch.path().join("main.tn");
    write(
        &path,
        "struct Point { value: i32 }\n\
         function read_value(read p: Point): i32 { return p.value; }\n\
         function main(): void { let value = 1; println(value); }\n",
    );
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");

    // F3: a field is renameable across the declaration and its accesses.
    let field = session
        .rename(&path, position(1, 51), "total")
        .expect("a field is renameable in F3");
    assert_eq!(field.len(), 1, "{field:?}");
    assert_eq!(field[0].1.len(), 2, "{field:?}");
    assert!(field[0].1.iter().all(|edit| edit.new_text == "total"));

    let reserved = session
        .rename(&path, position(2, 47), "let")
        .expect_err("a reserved word is refused");
    assert!(
        matches!(reserved, RenameError::InvalidName(_)),
        "{reserved:?}"
    );
}

#[test]
fn a_method_and_a_type_alias_rename_and_a_slot_renames_its_implementers() {
    let scratch = Scratch::new("lsp-rename-categories");
    let path = scratch.path().join("main.tn");
    write(
        &path,
        "type Number = i32;\n\
         struct Counter { n: i32 }\n\
         extension Counter {\n\
         \x20   function bumped(read self): i32 { return self.n; }\n\
         }\n\
         interface Shape { function area(read self): i32; }\n\
         struct Square { w: i32 }\n\
         Square implements Shape {\n\
         \x20   function area(read self): i32 { return self.w; }\n\
         }\n\
         function main(): void {\n\
         \x20   let c = Counter { n: 1 };\n\
         \x20   let x = c.bumped();\n\
         \x20   let n: Number = x;\n\
         \x20   let s = Square { w: 3 };\n\
         \x20   let a = s.area();\n\
         }\n",
    );
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");

    // A plain extension method: the declaration and its call.
    let method = session
        .rename(&path, position(3, 13), "next")
        .expect("a plain method is renameable");
    assert_eq!(method.len(), 1, "{method:?}");
    assert_eq!(method[0].1.len(), 2, "{method:?}");
    assert!(method[0].1.iter().all(|edit| edit.new_text == "next"));

    // A module-local type alias: the declaration and its annotated use.
    let alias = session
        .rename(&path, position(0, 5), "Count")
        .expect("a type alias is renameable");
    assert_eq!(alias.len(), 1, "{alias:?}");
    assert_eq!(alias[0].1.len(), 2, "{alias:?}");
    assert!(alias[0].1.iter().all(|edit| edit.new_text == "Count"));

    // An interface slot: the contract, the implementation and the call are
    // one rename, from any declaration or use.
    for (line, column) in [(5, 27), (8, 13), (15, 14)] {
        let slot = session
            .rename(&path, position(line, column), "size")
            .expect("an interface slot is renameable");
        assert_eq!(slot.len(), 1, "{slot:?}");
        assert_eq!(slot[0].1.len(), 3, "{slot:?}");
        assert!(slot[0].1.iter().all(|edit| edit.new_text == "size"));
    }
    let prepared = session
        .prepare_rename(&path, position(8, 13))
        .expect("a slot implementation is renameable");
    assert_eq!(prepared.placeholder, "area");
}

#[test]
fn an_overlay_replaces_the_disk_text() {
    let scratch = Scratch::new("lsp-overlay");
    let path = scratch.path().join("main.tn");
    write(
        &path,
        "function main(): void { let value = 40; println(value); }\n",
    );
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);

    let mut overlay = Overlay::default();
    overlay.set(&path, "function main(): void { let value: i32 = true; }\n");
    let diagnostics = session.analyze_frontend(1, &overlay).expect("front end");
    assert!(
        diagnostics
            .values()
            .flatten()
            .any(|diagnostic| diagnostic.code == "E0301"),
        "{diagnostics:?}"
    );

    let disk = session
        .analyze_frontend(2, &Overlay::default())
        .expect("front end");
    assert!(disk.values().flatten().next().is_none(), "{disk:?}");
}

#[test]
fn document_symbols_describe_the_file_outline() {
    let scratch = Scratch::new("lsp-symbols");
    let path = scratch.path().join("main.tn");
    let text = "struct Point { x: i32, y: i32 }\n\nfunction main(): void { let p = Point { x: 1, y: 2 }; }\n";
    write(&path, text);
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");
    let symbols = session.document_symbols(&path);
    assert_eq!(
        symbols
            .iter()
            .map(|symbol| symbol.name.as_str())
            .collect::<Vec<_>>(),
        vec!["Point", "main"]
    );
    assert_eq!(
        symbols[0]
            .children
            .iter()
            .map(|child| child.name.as_str())
            .collect::<Vec<_>>(),
        vec!["x", "y"]
    );
    assert_eq!(symbols[0].selection, range((0, 7), (0, 12)));
    assert_eq!(symbols[0].kind, analysis::SymbolKind::Struct);
    assert!(session
        .document_symbols(Path::new("C:/does/not/exist.tn"))
        .is_empty());
}

#[test]
fn semantic_tokens_split_a_multi_line_comment_and_classify_keywords() {
    let scratch = Scratch::new("lsp-tokens");
    let path = scratch.path().join("main.tn");
    let text = "/* one\n   two */\nfunction main(): void { }\n";
    write(&path, text);
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");
    let tokens = session.semantic_tokens(&path);
    assert_eq!(tokens[0].kind, analysis::SemanticKind::Comment);
    assert_eq!(tokens[0].range, range((0, 0), (0, 6)));
    assert_eq!(tokens[1].kind, analysis::SemanticKind::Comment);
    assert_eq!(tokens[1].range, range((1, 0), (1, 9)));
    let keyword = tokens
        .iter()
        .find(|token| token.range == range((2, 0), (2, 8)))
        .expect("the function keyword");
    assert_eq!(keyword.kind, analysis::SemanticKind::Keyword);
}

#[test]
fn inlay_hints_report_the_type_of_an_unannotated_binding() {
    let scratch = Scratch::new("lsp-inlay");
    let path = scratch.path().join("main.tn");
    let text = "function main(): void {\n    let value = 40;\n}\n";
    write(&path, text);
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");
    let hints = session.inlay_hints(&path, range((0, 0), (3, 0)));
    assert_eq!(hints.len(), 1, "{hints:?}");
    assert_eq!(hints[0].label, ": i32");
    assert_eq!(hints[0].position, position(1, 13));
    assert_eq!(hints[0].kind, analysis::InlayKind::Type);
    assert!(session.inlay_hints(&path, range((0, 0), (0, 5))).is_empty());
}

#[test]
fn completion_offers_locals_fields_and_methods() {
    let scratch = Scratch::new("lsp-completion");
    let path = scratch.path().join("main.tn");
    let text = "struct Point { x: i32, y: i32, function sum(read self): i32 { return self.x + self.y; } }\n\
                function main(): void {\n\
                \x20   let value = 40;\n\
                \x20   let p = Point { x: 1, y: 2 };\n\
                \x20   print(value);\n\
                \x20   let v = p.x;\n\
                }\n";
    write(&path, text);
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");
    let candidates = session.completion(&path, position(4, 15));
    let value = candidates
        .iter()
        .find(|candidate| candidate.label == "value")
        .expect("the local value");
    assert_eq!(value.kind, analysis::CompletionKind::Variable);
    assert_eq!(value.detail.as_deref(), Some("i32"));
    assert_eq!(value.range, range((4, 10), (4, 15)));
    assert!(candidates
        .iter()
        .any(|candidate| candidate.label == "Point"));
    assert!(candidates
        .iter()
        .any(|candidate| candidate.label == "print"));

    let members = session.completion(&path, position(5, 14));
    assert_eq!(
        members
            .iter()
            .map(|candidate| candidate.label.as_str())
            .collect::<Vec<_>>(),
        vec!["x", "y", "sum"],
        "{members:?}"
    );
    assert_eq!(members[0].kind, analysis::CompletionKind::Field);
    assert_eq!(members[0].range, range((5, 14), (5, 14)));
    assert_eq!(members[2].kind, analysis::CompletionKind::Method);
    assert_eq!(members[2].detail.as_deref(), Some("function(): i32"));
}

#[test]
fn completion_offers_module_members_after_a_module_import() {
    let scratch = Scratch::new("lsp-completion-module");
    let path = scratch.path().join("main.tn");
    write(
        &path,
        "import util;\nfunction main(): void {\n    let value = 1;\n}\n",
    );
    write(
        &scratch.path().join("util.tn"),
        "export struct Widget { n: i32 }\n\
         export function make(): Widget { return Widget { n: 1 }; }\n",
    );
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");

    let mut overlay = Overlay::default();
    overlay.set(
        &path,
        "import util;\nfunction main(): void {\n    util.\n}\n",
    );
    let diagnostics = session.analyze_frontend(2, &overlay).expect("front end");
    assert!(
        !diagnostics.values().flatten().next().is_none(),
        "the incomplete buffer reports a parse error"
    );
    let candidates = session.completion(&path, position(2, 9));
    let labels: Vec<&str> = candidates
        .iter()
        .map(|candidate| candidate.label.as_str())
        .collect();
    assert!(labels.contains(&"Widget"), "{candidates:?}");
    assert!(labels.contains(&"make"), "{candidates:?}");
    assert_eq!(
        candidates
            .iter()
            .find(|candidate| candidate.label == "Widget")
            .expect("Widget")
            .kind,
        analysis::CompletionKind::Struct
    );
}

#[test]
fn completion_uses_the_last_coherent_frontend_while_typing_a_dot() {
    let scratch = Scratch::new("lsp-completion-fallback");
    let path = scratch.path().join("main.tn");
    let text = "struct Point { x: i32, y: i32, function sum(read self): i32 { return self.x + self.y; } }\n\
                function main(): void {\n\
                \x20   let p = Point { x: 1, y: 2 };\n\
                \x20   let v = p.x;\n\
                }\n";
    write(&path, text);
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");

    let mut overlay = Overlay::default();
    overlay.set(&path, text.replace("p.x;", "p.xy@@;"));
    let diagnostics = session.analyze_frontend(2, &overlay).expect("front end");
    assert!(
        !diagnostics.values().flatten().next().is_none(),
        "the broken buffer reports a parse error"
    );
    assert!(
        session.document_symbols(&path).is_empty(),
        "incoherent file"
    );
    assert!(
        session.hover(&path, position(3, 13)).is_none(),
        "incoherent file"
    );
    assert!(session.analyze_semantics(2).is_none(), "no semantic stage");

    let members = session.completion(&path, position(3, 16));
    assert_eq!(
        members
            .iter()
            .map(|candidate| candidate.label.as_str())
            .collect::<Vec<_>>(),
        vec!["x", "y", "sum"],
        "{members:?}"
    );
    assert_eq!(members[0].range, range((3, 14), (3, 16)));
    assert_eq!(members[2].kind, analysis::CompletionKind::Method);
}

#[test]
fn code_actions_offer_the_write_mark_for_an_intersecting_diagnostic() {
    let scratch = Scratch::new("lsp-actions");
    let path = scratch.path().join("main.tn");
    write(
        &path,
        "function bump(write value: i32): void { value = value + 1; }\n\
         function main(): void { let n = 0; bump(n); }\n",
    );
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");

    let actions = session.code_actions(&path, range((1, 0), (1, 40)));
    assert_eq!(actions.len(), 1, "{actions:#?}");
    assert_eq!(actions[0].title, "Add the `write` mark");
    assert!(actions[0].preferred);
    assert_eq!(actions[0].diagnostic.as_ref().unwrap().code, "W1101");
    assert_eq!(actions[0].files.len(), 1);
    assert_eq!(actions[0].files[0].1[0].new_text, "write ");

    // A range with no primary diagnostic contributes no action.
    assert!(session
        .code_actions(&path, range((0, 0), (0, 5)))
        .is_empty());
}

#[test]
fn an_unresolved_name_offers_an_import_from_the_current_front_end() {
    let scratch = Scratch::new("lsp-actions-import");
    let root = scratch.path().join("main.tn");
    let lib = scratch.path().join("lib.tn");
    write(
        &lib,
        "export struct Thing { }\nexport function widget(): i32 { return 1; }\n",
    );
    write(
        &root,
        "import lib.Thing;\nimport lib.widget;\nfunction main(): void { let x = widget(); }\n",
    );
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&root);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("coherent front end");

    // The next buffer no longer resolves: the queries keep the coherent front
    // end, but the import fix needs the current one.
    write(
        &root,
        "import lib.Thing;\nfunction main(): void { let x = widget(); }\n",
    );
    session
        .analyze_frontend(2, &Overlay::default())
        .expect("front end with an unresolved name");
    let actions = session.code_actions(&root, range((1, 0), (1, 40)));
    let titles: Vec<&str> = actions.iter().map(|action| action.title.as_str()).collect();
    assert_eq!(titles, vec!["Import lib.widget"], "{actions:#?}");
    assert_eq!(actions[0].files[0].1[0].new_text, "\nimport lib.widget;");
}

#[test]
fn a_private_declaration_visibility_fix_targets_the_declaring_file() {
    let scratch = Scratch::new("lsp-actions-private");
    let package = scratch.path().join("pkg");
    std::fs::create_dir_all(package.join("src")).unwrap();
    write(
        &package.join("package.tn.json"),
        "{ \"name\": \"pkg\", \"version\": \"0.1.0\" }\n",
    );
    let main = package.join("src/main.tn");
    let lib = package.join("src/lib.tn");
    write(
        &main,
        "import lib.Thing;\nfunction main(): void { let x = Thing { v: 1 }; }\n",
    );
    write(&lib, "struct Thing { v: i32 }\n");
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&main);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end with E4305");
    let actions = session.code_actions(&main, range((0, 0), (0, 20)));
    assert_eq!(actions.len(), 1, "{actions:#?}");
    assert_eq!(actions[0].title, "Make `Thing` `internal`");
    assert_eq!(actions[0].files.len(), 1, "{actions:#?}");
    assert_eq!(actions[0].files[0].0, analysis::normalize_path(&lib));
    assert_eq!(actions[0].files[0].1.len(), 1);
    assert_eq!(actions[0].files[0].1[0].new_text, "internal ");
    assert_eq!(actions[0].files[0].1[0].range, range((0, 0), (0, 0)));
}

#[test]
fn references_include_the_overload_group_call_that_selected_the_member() {
    let scratch = Scratch::new("lsp-references-overload");
    let path = scratch.path().join("main.tn");
    let text = "function first(read x: i32): i32 { return x; }\n\
                function second(read x: i64): i64 { return x; }\n\
                function pick = overload { first, second };\n\
                function main(): void {\n\
                \x20   let a = pick(1);\n\
                \x20   let n: i64 = 2;\n\
                \x20   let b = pick(n);\n\
                \x20   let c = first(3);\n\
                }\n";
    write(&path, text);
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");
    let references = session.references(&path, position(0, 9), true);
    let ranges: Vec<Range> = references.iter().map(|location| location.range).collect();
    assert_eq!(
        ranges,
        vec![
            range((0, 9), (0, 14)),
            range((4, 12), (4, 16)),
            range((7, 12), (7, 17)),
        ],
        "{references:#?}"
    );
    // The group call on line 4 selected `first`; `pick(n)` selected `second`
    // and is not a reference to `first`.
}

#[test]
fn references_and_highlights_follow_the_recorded_uses() {
    let scratch = Scratch::new("lsp-references");
    let path = scratch.path().join("main.tn");
    let text = "struct Point { value: i32 }\n\
                function read_value(read p: Point): i32 { return p.value; }\n\
                function main(): void { let p = Point { value: 2 }; print(read_value(p)); }\n";
    write(&path, text);
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");

    // The field use at line 1, character 51: the declaration, the access and
    // the struct-literal initializer, in source order.
    let field_use = position(1, 51);
    let references = session.references(&path, field_use, true);
    let ranges: Vec<Range> = references.iter().map(|location| location.range).collect();
    assert_eq!(
        ranges,
        vec![
            range((0, 15), (0, 20)),
            range((1, 51), (1, 56)),
            range((2, 40), (2, 45)),
        ],
        "{references:#?}"
    );
    assert!(references
        .iter()
        .all(|location| location.path == analysis::normalize_path(&path)));

    // `includeDeclaration = false` reports the two uses only.
    let uses = session.references(&path, field_use, false);
    assert_eq!(uses.len(), 2, "{uses:#?}");

    // The type has its own declaration and two uses.
    let types = session.references(&path, position(1, 28), true);
    assert_eq!(types.len(), 3, "{types:#?}");
    assert_eq!(types[0].range, range((0, 7), (0, 12)));

    // The declaration is Text; both field uses are reads.
    let highlights = session.document_highlights(&path, field_use);
    let highlighted: Vec<Range> = highlights.iter().map(|highlight| highlight.range).collect();
    assert_eq!(
        highlighted,
        vec![
            range((0, 15), (0, 20)),
            range((1, 51), (1, 56)),
            range((2, 40), (2, 45)),
        ],
        "{highlights:#?}"
    );
    assert_eq!(
        highlights
            .iter()
            .map(|highlight| highlight.kind)
            .collect::<Vec<_>>(),
        vec![
            HighlightKind::Text,
            HighlightKind::Read,
            HighlightKind::Read
        ]
    );

    // A position with no name has no occurrence.
    assert!(session.references(&path, position(2, 23), true).is_empty());
    assert!(session
        .document_highlights(&path, position(2, 23))
        .is_empty());
}

#[test]
fn signature_help_reports_the_call_around_the_cursor() {
    let scratch = Scratch::new("lsp-signature");
    let path = scratch.path().join("main.tn");
    let text = "struct Counter { n: i32 }\n\
                extension Counter {\n\
                \x20   function bumped(read self, by: i32): i32 { return self.n + by; }\n\
                }\n\
                // Greets a person.\n\
                function greet(read name: string, move times: i32): bool { return times > 0; }\n\
                function main(): void {\n\
                \x20   let c = Counter { n: 1 };\n\
                \x20   let a = greet(\"x\", 2);\n\
                \x20   let b = c.bumped(3);\n\
                }\n";
    write(&path, text);
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");

    let greet = session
        .signature_help(&path, position(8, 23))
        .expect("inside greet's second argument");
    assert_eq!(
        greet.candidates[0].label,
        "function greet(name: string, move times: i32): bool"
    );
    assert_eq!(
        greet.candidates[0].parameters,
        vec!["name: string".to_string(), "move times: i32".to_string()]
    );
    assert_eq!(
        greet.candidates[0].documentation.as_deref(),
        Some("Greets a person.")
    );
    assert_eq!(greet.active_signature, 0);
    assert_eq!(greet.active_parameter, Some(1));

    let method = session
        .signature_help(&path, position(9, 21))
        .expect("inside bumped's argument");
    assert_eq!(method.candidates[0].label, "function bumped(by: i32): i32");
    assert_eq!(method.candidates[0].parameters, vec!["by: i32".to_string()]);
    assert_eq!(method.active_signature, 0);
    assert_eq!(method.active_parameter, Some(0));

    assert!(
        session.signature_help(&path, position(7, 14)).is_none(),
        "the callee name is not an argument"
    );
}

#[test]
fn references_present_a_standard_library_declaration_as_a_virtual_location() {
    let scratch = Scratch::new("lsp-references-stdlib");
    let path = scratch.path().join("main.tn");
    let text = "import alloc.array.Array;\n\
                function take(read a: Array<i32>): void { }\n";
    write(&path, text);
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");
    let references = session.references(&path, position(1, 24), true);
    assert!(references.len() >= 2, "{references:#?}");
    assert!(
        references
            .iter()
            .any(|location| location
                .uri
                .as_deref()
                .is_some_and(|uri| uri.split('?').next()
                    == Some("typednative-stdlib:/alloc.array")
                    && typednative_lsp::protocol::navigation_origin(uri).is_some())),
        "{references:#?}"
    );
}

#[test]
fn references_cross_files_and_highlights_stay_in_the_requested_file() {
    let scratch = Scratch::new("lsp-references-modules");
    let package = scratch.path().join("demo");
    std::fs::create_dir_all(package.join("src")).unwrap();
    write(
        &package.join("package.tn.json"),
        "{ \"name\": \"demo\", \"version\": \"0.1.0\" }\n",
    );
    let util = package.join("src/util.tn");
    write(&util, "export function value(): i32 { return 1; }\n");
    let root = package.join("src/main.tn");
    write(
        &root,
        "import util.value;\n\
         function main(): void { let a = value(); let b = value(); }\n",
    );
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&root);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");

    let references = session.references(&root, position(1, 32), true);
    assert_eq!(references.len(), 3, "{references:#?}");
    assert!(references[0].path.ends_with("main.tn"));
    assert_eq!(references[0].range, range((1, 32), (1, 37)));
    assert_eq!(references[1].range, range((1, 49), (1, 54)));
    assert!(references[2].path.ends_with("util.tn"));
    assert_eq!(references[2].range, range((0, 16), (0, 21)));

    // The declaration is in another file, so it is not part of this file's
    // highlights; only the two uses are.
    let highlights = session.document_highlights(&root, position(1, 32));
    let highlighted: Vec<Range> = highlights.iter().map(|highlight| highlight.range).collect();
    assert_eq!(
        highlighted,
        vec![range((1, 32), (1, 37)), range((1, 49), (1, 54))],
        "{highlights:#?}"
    );

    // Asked at the declaration in the other file, the highlights are its
    // declaration plus no use of this file.
    let declaration = session.document_highlights(&util, position(0, 16));
    assert_eq!(declaration.len(), 1, "{declaration:#?}");
    assert_eq!(declaration[0].range, range((0, 16), (0, 21)));
}

#[test]
fn formatting_replaces_the_buffer_and_refuses_a_broken_one() {
    let scratch = Scratch::new("lsp-formatting");
    let path = scratch.path().join("main.tn");
    write(&path, "function main(){print(1);}\n");
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");

    let edits = session.formatting(&path);
    assert_eq!(edits.len(), 1, "{edits:#?}");
    assert_eq!(edits[0].new_text, "function main() {\n    print(1);\n}\n");
    assert_eq!(edits[0].range, range((0, 0), (1, 0)));

    // The query formats the unsaved buffer, not the disk text.
    let mut overlay = Overlay::default();
    overlay.set(&path, "function main(){print(2);}\n");
    session.analyze_frontend(2, &overlay).expect("front end");
    let edits = session.formatting(&path);
    assert_eq!(edits.len(), 1);
    assert!(
        edits[0].new_text.contains("print(2);"),
        "{}",
        edits[0].new_text
    );

    // A buffer the parser rejects is left alone.
    overlay.set(&path, "function main( {\n");
    session.analyze_frontend(3, &overlay);
    assert!(session.formatting(&path).is_empty());
}

#[test]
fn range_formatting_and_the_editor_options() {
    let scratch = Scratch::new("lsp-formatting-range");
    let path = scratch.path().join("main.tn");
    let text = "function main() {\n    let x = 1;\n}\nfunction other(){print(2);}\n";
    write(&path, text);
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");

    // The first function is already canonical; the range over the second
    // returns only its hunk.
    let edits = session.formatting_with(
        &path,
        Some(range((3, 0), (3, 28))),
        FormatOptions::default(),
    );
    assert_eq!(edits.len(), 1, "{edits:#?}");
    assert_eq!(
        edits[0].new_text, "\nfunction other() {\n    print(2);\n}\n",
        "{edits:#?}"
    );
    assert_eq!(edits[0].range, range((3, 0), (4, 0)));

    // Tabs and no final newline are the editor options, not the canonical
    // style; the whole-document request honors them.
    let options = FormatOptions {
        insert_spaces: false,
        insert_final_newline: false,
        ..FormatOptions::default()
    };
    let edits = session.formatting_with(&path, None, options);
    assert_eq!(edits.len(), 1, "{edits:#?}");
    assert!(
        edits[0].new_text.contains("\n\tlet x = 1;"),
        "{}",
        edits[0].new_text
    );
    assert!(!edits[0].new_text.ends_with('\n'), "{}", edits[0].new_text);

    // A range that covers only an already-canonical line returns nothing.
    assert!(session
        .formatting_with(&path, Some(range((1, 0), (1, 5))), FormatOptions::default())
        .is_empty());
}

#[test]
fn call_hierarchy_maps_the_declaration_and_its_calls() {
    let scratch = Scratch::new("lsp-call-hierarchy");
    let path = scratch.path().join("main.tn");
    let text = "function leaf(): i32 { return 1; }\n\
                function middle(): i32 { return leaf(); }\n\
                function main(): void { let x = middle(); }\n";
    write(&path, text);
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");

    let leaf = session.prepare_call_hierarchy(&path, position(0, 10));
    assert_eq!(leaf.len(), 1, "{leaf:?}");
    assert_eq!(leaf[0].name, "leaf");
    assert_eq!(leaf[0].kind, analysis::SymbolKind::Function);
    assert!(leaf[0].path.ends_with("main.tn"));
    assert_eq!(
        session.call_hierarchy_builds(),
        1,
        "the first query builds the index"
    );
    let incoming = session.incoming_calls(&leaf[0].data);
    assert_eq!(incoming.len(), 1, "{incoming:?}");
    assert_eq!(incoming[0].from.name, "middle");
    assert_eq!(incoming[0].from_ranges.len(), 1, "{incoming:?}");
    assert_eq!(incoming[0].from_ranges[0].start, position(1, 32));

    let middle = session.prepare_call_hierarchy(&path, position(1, 10));
    let outgoing = session.outgoing_calls(&middle[0].data);
    assert_eq!(outgoing.len(), 1, "{outgoing:?}");
    assert_eq!(outgoing[0].to.name, "leaf");
    assert_eq!(outgoing[0].from_ranges.len(), 1, "{outgoing:?}");
    assert!(session
        .prepare_call_hierarchy(&path, position(2, 24))
        .is_empty());
    assert!(session.incoming_calls("not-a-definition").is_empty());
    assert_eq!(
        session.call_hierarchy_builds(),
        1,
        "repeated queries at one generation reuse the index"
    );

    // A new front end is a new generation: the index is rebuilt once.
    session
        .analyze_frontend(2, &Overlay::default())
        .expect("second front end");
    let leaf = session.prepare_call_hierarchy(&path, position(0, 10));
    assert_eq!(leaf.len(), 1, "{leaf:?}");
    assert_eq!(
        session.call_hierarchy_builds(),
        2,
        "a new generation builds one new index"
    );
}

#[test]
fn the_type_cache_survives_analysis_generations() {
    let scratch = Scratch::new("lsp-type-cache");
    let path = scratch.path().join("main.tn");
    let text = "struct Point { x: i32 }\nfunction main(): void { let p = Point { x: 1 }; }\n";
    write(&path, text);
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("first front end");
    assert!(
        session.analyze_semantics(1).is_some(),
        "the first generation lowers"
    );
    let first = session.type_cache_stats();
    assert_eq!(first.misses, 1, "{first:?}");
    assert_eq!(first.entries, 1, "{first:?}");

    session
        .analyze_frontend(2, &Overlay::default())
        .expect("second front end");
    assert!(
        session.analyze_semantics(2).is_some(),
        "the cached front end lowers for the second generation"
    );
    let second = session.type_cache_stats();
    assert_eq!(second.misses, first.misses, "{second:?}");
    assert_eq!(second.hits, 1, "{second:?}");

    // One edited file changes the compilation fingerprint.
    write(
        &path,
        "struct Point { x: i32 }\nfunction main(): void { let p = Point { x: 2 }; }\n",
    );
    session
        .analyze_frontend(3, &Overlay::default())
        .expect("third front end");
    let third = session.type_cache_stats();
    assert_eq!(third.misses, second.misses + 1, "{third:?}");
    assert_eq!(
        third.incremental, 1,
        "a body-only edit reuses the unchanged declarations: {third:?}"
    );
    assert!(
        session.analyze_semantics(3).is_some(),
        "the merged front end lowers for the third generation"
    );

    // Reverting hits the retained first entry without a new type check.
    write(&path, text);
    session
        .analyze_frontend(4, &Overlay::default())
        .expect("reverted front end");
    let reverted = session.type_cache_stats();
    assert_eq!(reverted.misses, third.misses, "{reverted:?}");
}

#[test]
fn the_parse_cache_survives_analysis_generations() {
    let scratch = Scratch::new("lsp-parse-cache");
    let path = scratch.path().join("main.tn");
    let text = "struct Point { x: i32 }\nfunction main(): void { let p = Point { x: 1 }; }\n";
    write(&path, text);
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("first front end");
    let first = session.parse_cache_stats();
    assert!(first.misses >= 1, "{first:?}");

    // A new generation with the same text reuses the parsed module.
    session
        .analyze_frontend(2, &Overlay::default())
        .expect("second front end");
    let second = session.parse_cache_stats();
    assert_eq!(second.misses, first.misses, "{second:?}");
    assert!(second.hits > first.hits, "{second:?}");

    // One edited file is exactly one miss.
    write(
        &path,
        "struct Point { x: i32 }\nfunction main(): void { let p = Point { x: 2 }; }\n",
    );
    session
        .analyze_frontend(3, &Overlay::default())
        .expect("third front end");
    let third = session.parse_cache_stats();
    assert_eq!(third.misses, second.misses + 1, "{third:?}");
}

#[test]
fn workspace_symbols_filter_across_modules_and_keep_the_container() {
    let scratch = Scratch::new("lsp-workspace-symbols");
    let package = scratch.path().join("demo");
    std::fs::create_dir_all(package.join("src")).unwrap();
    write(
        &package.join("package.tn.json"),
        "{ \"name\": \"demo\", \"version\": \"0.1.0\" }\n",
    );
    let util = package.join("src/util.tn");
    write(
        &util,
        "export struct Widget { size: i32 }\n\
         export function make_widget(): Widget { return Widget { size: 1 }; }\n",
    );
    let root = package.join("src/main.tn");
    write(
        &root,
        "import util.Widget;\n\
         import util.make_widget;\n\
         struct Local { value: i32 }\n\
         function main(): void {\n\
         \x20   let w = make_widget();\n\
         \x20   let x = w.size;\n\
         }\n",
    );
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&root);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");

    let symbols = session.workspace_symbols("wid");
    let names: Vec<&str> = symbols.iter().map(|symbol| symbol.name.as_str()).collect();
    assert_eq!(names.len(), 2, "{symbols:#?}");
    assert!(names.contains(&"Widget"), "{names:?}");
    assert!(names.contains(&"make_widget"), "{names:?}");
    for symbol in &symbols {
        assert!(symbol.location.path.ends_with("util.tn"), "{symbol:#?}");
    }

    let all = session.workspace_symbols("");
    let size = all
        .iter()
        .find(|symbol| symbol.name == "size")
        .expect("the field");
    assert_eq!(size.container.as_deref(), Some("Widget"));
    assert_eq!(size.kind, analysis::SymbolKind::Field);
    assert!(session.workspace_symbols("print").is_empty());
}

#[test]
fn workspace_symbols_rank_a_camel_case_abbreviation() {
    let scratch = Scratch::new("lsp-workspace-rank");
    let path = scratch.path().join("main.tn");
    let text = "struct Widget { size: i32 }\n\
                function make_widget(): Widget { return Widget { size: 1 }; }\n\
                function makeWidget(): Widget { return Widget { size: 2 }; }\n\
                function main(): void { }\n";
    write(&path, text);
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");

    let names = |query: &str| -> Vec<String> {
        session
            .workspace_symbols(query)
            .into_iter()
            .map(|symbol| symbol.name)
            .collect()
    };
    // A prefix wins, then the two word-boundary runs, the shorter name first.
    assert_eq!(names("wid"), vec!["Widget", "makeWidget", "make_widget"]);
    // `mw` is an abbreviation across the camel/snake word starts; the camel
    // name skips fewer characters.
    assert_eq!(names("mw"), vec!["makeWidget", "make_widget"]);
    assert!(names("gwd").is_empty());
}

#[test]
fn an_outside_root_rename_is_configured_on_the_session() {
    let scratch = Scratch::new("lsp-rename-outside-root");
    let app = scratch.path().join("app");
    std::fs::create_dir_all(app.join("dep")).unwrap();
    write(
        &app.join("package.tn.json"),
        r#"{ "name": "app", "version": "0.1.0", "dependencies": { "dep": { "path": "./dep" } } }"#,
    );
    write(
        &app.join("dep").join("package.tn.json"),
        r#"{ "name": "dep", "version": "0.1.0" }"#,
    );
    let dependency_file = app.join("dep").join("thing.tn");
    write(&dependency_file, "export struct Thing { n: i32 }\n");
    let root = app.join("main.tn");
    write(
        &root,
        "import dep.thing.Thing;\nfunction main(): void { let x: Thing = Thing { n: 1 }; }\n",
    );

    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&root);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");
    let refused = session
        .rename(&dependency_file, position(0, 16), "Other")
        .expect_err("outside the root package by default");
    assert!(
        matches!(refused, RenameError::OutsideRootPackage),
        "{refused:?}"
    );

    let mut session = Session::new(AnalysisOptions::default());
    session.configure_rename(true, false);
    session.set_input(&root);
    session
        .analyze_frontend(2, &Overlay::default())
        .expect("front end");
    let edits = session
        .rename(&dependency_file, position(0, 16), "Other")
        .expect("the opt-in accepts the dependency source");
    assert_eq!(edits.len(), 2, "{edits:?}");
    assert!(
        edits.iter().any(|(path, _)| path.ends_with("thing.tn")),
        "{edits:?}"
    );
    let root_edits = edits
        .iter()
        .find(|(path, _)| path.ends_with("main.tn"))
        .map(|(_, edits)| edits)
        .expect("the root file");
    assert_eq!(root_edits.len(), 3, "{root_edits:?}");
    assert!(root_edits.iter().all(|edit| edit.new_text == "Other"));
}

#[test]
fn a_shared_implementer_splits_when_configured_on_the_session() {
    let scratch = Scratch::new("lsp-rename-split");
    let path = scratch.path().join("main.tn");
    let text = "interface A { function run(read self): i32; }\n\
                interface B { function run(read self): i32; }\n\
                struct S { n: i32 }\n\
                S implements A, B {\n\
                \x20   function run(read self): i32 { return self.n; }\n\
                }\n\
                function useA(read a: A): i32 { return a.run(); }\n\
                function useB(read b: B): i32 { return b.run(); }\n\
                function main(): void { let s = S(7); print(useA(s)); print(useB(s)); }\n";
    write(&path, text);
    let mut session = Session::new(AnalysisOptions::default());
    session.configure_rename(false, true);
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");

    let edits = session
        .rename(&path, position(0, 25), "walk")
        .expect("the contract splits the shared implementer");
    let (_, edits) = edits.first().expect("one file");
    assert_eq!(edits.len(), 3, "{edits:?}");
    let duplicated: Vec<_> = edits
        .iter()
        .filter(|edit| edit.new_text.contains("function walk"))
        .collect();
    assert_eq!(duplicated.len(), 1, "{edits:?}");
    assert!(duplicated[0].new_text.contains("function run"));

    // The shared implementer itself is ambiguous: select the contract.
    let refused = session
        .rename(&path, position(4, 13), "walk")
        .expect_err("a shared implementer is ambiguous");
    assert!(
        matches!(refused, RenameError::Unsupported(ref kind) if kind.contains("shared implementer")),
        "{refused:?}"
    );
    let prepared = session
        .prepare_rename(&path, position(4, 13))
        .expect_err("prepare agrees with rename");
    assert!(
        matches!(prepared, RenameError::Unsupported(ref kind) if kind.contains("shared implementer")),
        "{prepared:?}"
    );
}

#[test]
fn type_definition_goes_to_the_nominal_type_and_looks_through_wrappers() {
    let scratch = Scratch::new("lsp-type-definition");
    let path = scratch.path().join("main.tn");
    let text = "struct Point {\n    x: i32,\n    y: i32,\n}\n\
                function main(): void {\n\
                \x20   let p = Point(1, 2);\n\
                \x20   let o: Point? = p;\n\
                \x20   let n = 3;\n\
                \x20   println(p.x);\n\
                \x20   println(n);\n\
                \x20   println(o is Point);\n\
                }\n";
    write(&path, text);
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");

    // A use of a struct value goes to the struct declaration.
    let at_p = session
        .type_definition(&path, position(8, 12))
        .expect("type definition of p");
    assert_eq!(at_p.range, range((0, 7), (0, 12)));
    // An optional binding is looked through to the payload type.
    let at_o = session
        .type_definition(&path, position(6, 8))
        .expect("type definition of o");
    assert_eq!(at_o.range, range((0, 7), (0, 12)));
    // A primitive has no declaration.
    assert!(session.type_definition(&path, position(9, 12)).is_none());
}

#[test]
fn folding_ranges_are_lexical_and_survive_a_broken_buffer() {
    let scratch = Scratch::new("lsp-folding");
    let path = scratch.path().join("main.tn");
    write(
        &path,
        "function main(): void {\n    let x = 1;\n    let y = 2;\n}\n",
    );
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    let ranges = session.folding_ranges(&path);
    assert_eq!(ranges.len(), 1);
    assert_eq!((ranges[0].start_line, ranges[0].end_line), (0, 2));

    // An unclosed block still answers (no panic, nothing to fold).
    write(
        &path,
        "function main(): void {\n    let x = 1;\n    let y = 2;\n",
    );
    assert!(session.folding_ranges(&path).is_empty());
}

#[test]
fn code_lenses_sit_on_tests_and_main_and_survive_a_broken_buffer() {
    let scratch = Scratch::new("lsp-code-lens");
    let path = scratch.path().join("main.tn");
    write(
        &path,
        "@test\nfunction adds(): void {\n}\nfunction main(): void {\n}\n",
    );
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    let lenses = session.code_lenses(&path);
    assert_eq!(lenses.len(), 2);
    assert_eq!(lenses[0].function, "adds");
    assert_eq!(lenses[0].kind, analysis::LensKind::Test);
    assert_eq!(lenses[0].range, range((1, 9), (1, 13)));
    assert_eq!(lenses[1].kind, analysis::LensKind::Main);
    assert_eq!(lenses[1].range, range((3, 9), (3, 13)));

    write(&path, "@test\nfunction adds(: void {\n");
    assert_eq!(session.code_lenses(&path).len(), 1);
}

#[test]
fn a_child_note_with_a_span_becomes_related_information_with_its_text() {
    // E4509 carries `note[N0000]: `g` is program storage declared here` as a
    // child anchored at the declaration (A45-05). The editor must keep both the
    // note's text and its location; an empty related-information message loses
    // the explanation the command-line renderer prints.
    let text = include_str!("../../../tests/drop/global_callee_read_after_move_e4509.tn");
    let scratch = Scratch::new("lsp-related-note");
    let path = scratch.path().join("moved_global.tn");
    write(&path, text);
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");
    let semantic = session.analyze_semantics(1).expect("semantics");
    let diagnostic = semantic
        .values()
        .flatten()
        .find(|diagnostic| diagnostic.code == "E4509")
        .expect("E4509");
    let related = diagnostic
        .related
        .iter()
        .find(|related| related.message.starts_with("note[N0000]:"))
        .expect("the declaration note is related information");
    assert_eq!(
        related.message,
        "note[N0000]: `g` is program storage declared here"
    );
    assert_eq!(related.location.range.start.line, 15, "line 16, 0-based");
}

#[test]
fn a_child_note_without_a_span_is_appended_to_the_message() {
    // E1102's remediation note has no source span (the checker has no location
    // for "copy one argument"); Section 5.5 appends it to the message text.
    let scratch = Scratch::new("lsp-spanless-note");
    let path = scratch.path().join("main.tn");
    write(
        &path,
        "function two(write a: i32, write b: i32): void {\n\
         \x20   a = a + 1;\n\
         \x20   b = b + 1;\n\
         }\n\
         function main(): void {\n\
         \x20   let write x: i32 = 1;\n\
         \x20   two(x, x);\n\
         \x20   print(x);\n\
         }\n",
    );
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");
    let semantic = session.analyze_semantics(1).expect("semantics");
    let diagnostic = semantic
        .values()
        .flatten()
        .find(|diagnostic| diagnostic.code == "E1102")
        .expect("E1102");
    assert!(
        diagnostic
            .message
            .contains("note[N0000]: copy one argument into a local before the call"),
        "the spanless note is appended: {:?}",
        diagnostic.message
    );
    assert!(
        diagnostic.related.is_empty(),
        "a spanless note has no related location: {:?}",
        diagnostic.related
    );
}

#[test]
fn import_completion_offers_an_export_in_a_broken_buffer() {
    // The editor sends the unsaved buffer while the user types the last
    // segment; the trailing dot makes the buffer incoherent, so completion
    // must fall back to the retained front end and still offer `Array`.
    let scratch = Scratch::new("lsp-import-export-completion");
    let path = scratch.path().join("main.tn");
    write(&path, "import alloc.array;\nfunction main(): void { }\n");
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");
    session.analyze_semantics(1).expect("semantics");

    let broken = "import alloc.array.";
    let mut overlay = Overlay::default();
    overlay.set(&path, broken);
    session
        .analyze_frontend(2, &overlay)
        .expect("broken front end");
    let candidates = session.completion(&path, position(0, broken.len() as u32));
    let array = candidates
        .iter()
        .find(|candidate| candidate.label == "Array")
        .unwrap_or_else(|| {
            panic!(
                "`Array` is not in {:?}",
                candidates
                    .iter()
                    .map(|candidate| candidate.label.as_str())
                    .collect::<Vec<_>>()
            )
        });
    assert_eq!(array.kind, analysis::CompletionKind::Struct);
    assert_eq!(
        array.range,
        range((0, broken.len() as u32), (0, broken.len() as u32))
    );
}

#[test]
fn a_stdlib_definition_opens_the_virtual_document() {
    let scratch = Scratch::new("lsp-stdlib-definition");
    let path = scratch.path().join("main.tn");
    let text = "import alloc.array;\n\
                function main(): void {\n\
                \x20   let a: alloc.array.Array<i32> = alloc.array.Array<i32>.new();\n\
                }\n";
    write(&path, text);
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");

    let column = text.lines().nth(2).unwrap().find("Array").unwrap() as u32;
    let location = session
        .definition(&path, position(2, column))
        .expect("definition of Array");
    assert_eq!(
        location.uri.as_deref(),
        Some(
            format!(
                "typednative-stdlib:/alloc.array?origin={}&generation=1",
                session.navigation_origin()
            )
            .as_str()
        ),
        "{location:?}"
    );
    assert!(location.path.as_os_str().is_empty(), "{location:?}");
    let source = session
        .stdlib_source("typednative-stdlib:/alloc.array")
        .expect("embedded source");
    assert!(source.contains("struct Array"), "{}", &source[..200]);
    assert!(session.stdlib_source("file:///tmp/main.tn").is_none());
}

#[test]
fn implementation_and_type_hierarchy_answer_from_the_nominal_tables() {
    let scratch = Scratch::new("lsp-navigation");
    let path = scratch.path().join("main.tn");
    let text = "interface Shape {\n\
                \x20   function area(read self): i32;\n\
                }\n\
                struct Circle { r: i32 }\n\
                Circle implements Shape {\n\
                \x20   function area(read self): i32 { return self.r; }\n\
                }\n\
                function main(): void { }\n";
    write(&path, text);
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");

    let declaration = session
        .declaration(&path, position(0, 11))
        .expect("declaration of Shape");
    assert_eq!(declaration.range.start, position(0, 10));
    let implementations = session.implementations(&path, position(0, 11));
    assert_eq!(implementations.len(), 1, "{implementations:?}");
    assert_eq!(implementations[0].range.start, position(3, 7));
    let method_implementations = session.implementations(&path, position(1, 14));
    assert_eq!(
        method_implementations.len(),
        1,
        "{method_implementations:?}"
    );
    assert_eq!(method_implementations[0].range.start, position(5, 13));

    let circle = session
        .prepare_type_hierarchy(&path, position(3, 9))
        .into_iter()
        .next()
        .expect("Circle hierarchy item");
    assert_eq!(circle.name, "Circle");
    let supertypes = session.type_hierarchy_supertypes(&circle.data);
    assert_eq!(supertypes.len(), 1, "{supertypes:?}");
    assert_eq!(supertypes[0].name, "Shape");

    let shape = session
        .prepare_type_hierarchy(&path, position(0, 11))
        .into_iter()
        .next()
        .expect("Shape hierarchy item");
    assert_eq!(
        session
            .type_hierarchy_subtypes(&shape.data)
            .into_iter()
            .map(|entry| entry.name)
            .collect::<Vec<_>>(),
        vec!["Circle"]
    );

    let selection = session
        .selection_ranges(&path, &[position(5, 13)])
        .into_iter()
        .next()
        .expect("selection range");
    assert_eq!(selection.range.start.line, 5);
    assert!(selection.parent.is_some());
}

#[test]
fn selection_ranges_survive_a_broken_buffer() {
    let scratch = Scratch::new("lsp-selection-broken");
    let path = scratch.path().join("main.tn");
    write(&path, "function main(): void { let value = 1; }\n");
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");
    session.analyze_semantics(1).expect("semantics");

    let broken = "function main(): void {\n    let value = ;\n}\n";
    let mut overlay = Overlay::default();
    overlay.set(&path, broken);
    session
        .analyze_frontend(2, &overlay)
        .expect("broken front end");
    let ranges = session.selection_ranges(&path, &[position(1, 8)]);
    let range = ranges.first().expect("lexical selection range");
    assert_eq!(range.range.start, position(1, 8));
    assert_eq!(range.range.end, position(1, 13));
    assert!(range.parent.is_some(), "{range:?}");
}

#[test]
fn document_links_cover_a_c_header_and_the_standard_library() {
    let scratch = Scratch::new("lsp-document-links");
    let package = scratch.path().join("app");
    std::fs::create_dir_all(package.join("src")).unwrap();
    write(
        &package.join("package.tn.json"),
        "{ \"name\": \"app\", \"version\": \"0.1.0\" }\n",
    );
    let header = package.join("helper.h");
    write(&header, "#define VALUE 1\n");
    let path = package.join("src/main.tn");
    write(
        &path,
        "import c \"helper.h\" as h;\n\
         import alloc.array;\n\
         function main(): void { }\n",
    );
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");

    let links = session.document_links(&path);
    assert_eq!(links.len(), 2, "{links:?}");
    assert_eq!(links[0].target, Some(LinkTarget::File(header)));
    assert_eq!(
        links[1].target,
        Some(LinkTarget::Virtual(format!(
            "typednative-stdlib:/alloc.array?origin={}&generation=1",
            session.navigation_origin()
        )))
    );
}

#[test]
fn signature_help_for_a_function_value_over_the_session() {
    let scratch = Scratch::new("lsp-signature-function-value");
    let path = scratch.path().join("main.tn");
    let text = "function main(): void {\n\
                \x20   let g: function(i32) -> i32 = (x: i32) => x;\n\
                \x20   let n = g(1);\n\
                }\n";
    write(&path, text);
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session
        .analyze_frontend(1, &Overlay::default())
        .expect("front end");

    let help = session
        .signature_help(&path, position(2, 14))
        .expect("inside g(1)");
    assert_eq!(help.candidates[0].label, "function g(i32): i32");
    assert_eq!(help.active_parameter, Some(0));
}

#[test]
fn stdlib_api_docs_reach_hover_and_completion() {
    let scratch = Scratch::new("lsp-api-reference");
    let path = scratch.path().join("main.tn");
    let text =
        "import std.json as json;\nfunction main(): void { let doc = json.parse(\"null\"); }\n";
    write(&path, text);
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session.analyze_frontend(1, &Overlay::default()).unwrap();
    let col = text.lines().nth(1).unwrap().find("parse").unwrap() as u32;
    let entry = &analysis::stdlib_api::module("std.json").unwrap().exports["parse"];
    let hover = session
        .hover(&path, position(1, col + 1))
        .expect("parse hover");
    assert!(
        hover.contents.contains(&entry.signature),
        "{}",
        hover.contents
    );
    assert!(hover
        .contents
        .contains(entry.documentation.as_ref().unwrap()));
    let items = session.completion(&path, position(1, col));
    let parse = items
        .iter()
        .find(|i| i.label == "parse")
        .expect("parse completion");
    assert_eq!(
        parse.documentation.as_deref(),
        Some(entry.description().as_str())
    );
}

#[test]
fn rewrite_only_real_literals_and_inferred_bindings() {
    let scratch = Scratch::new("lsp-rewrites");
    let path = scratch.path().join("main.tn");
    let text = "function main(): void { let n = 42; let m: i32 = 0x2A; println(\"42\"); } // 42\n";
    write(&path, text);
    let mut session = Session::new(AnalysisOptions::default());
    session.set_input(&path);
    session.analyze_frontend(1, &Overlay::default()).unwrap();
    for (needle, offset, expected) in [
        ("n =", 0, Some(": i32")),
        ("42;", 1, Some("0x2A")),
        ("0x", 1, Some("42")),
        ("m:", 0, None),
        ("\"42", 1, None),
        ("//", 3, None),
    ] {
        let col = text.find(needle).unwrap() as u32 + offset;
        let actions = session.code_actions(&path, range((0, col), (0, col)));
        let rewrite = actions.iter().find(|a| a.diagnostic.is_none());
        assert_eq!(
            rewrite.map(|a| a.files[0].1[0].new_text.as_str()),
            expected,
            "{needle}"
        );
    }
}
