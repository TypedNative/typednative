use std::path::{Path, PathBuf};

use analysis::{AnalysisOptions, CodeActionCandidate, Frontend, Overlay, Project, Span};
use test_support::scratch::Scratch;

fn write(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
}

fn analyze(tag: &str, files: &[(&str, &str)]) -> (Scratch, PathBuf, Frontend) {
    let scratch = Scratch::new(tag);
    let root = scratch.path().join("main.tn");
    for (name, text) in files {
        write(&scratch.path().join(name), text);
    }
    let project = Project::new(&root, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.data.is_some() || frontend.actions.is_some(),
        "the fixture must reach the action stage: {:?}",
        frontend.diagnostics
    );
    (scratch, root, frontend)
}

fn primary(frontend: &Frontend, code: &str) -> Span {
    let diagnostic = frontend
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == code)
        .unwrap_or_else(|| {
            panic!(
                "expected {code}, got {:?}",
                frontend
                    .diagnostics
                    .iter()
                    .map(|diagnostic| diagnostic.code.clone())
                    .collect::<Vec<_>>()
            )
        });
    diagnostic
        .labels
        .iter()
        .find(|label| label.primary)
        .expect("primary label")
        .span
}

fn actions(frontend: &Frontend, code: &str, span: Span) -> Vec<CodeActionCandidate> {
    let diagnostic = frontend
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == code)
        .unwrap_or_else(|| panic!("expected {code}"));
    frontend.code_actions(span.src, span.lo.0, diagnostic, span)
}

fn edited(frontend: &Frontend, candidate: &CodeActionCandidate) -> Vec<(String, String)> {
    candidate
        .edits
        .iter()
        .map(|edit| {
            let file = frontend.sources.file(edit.span.src);
            let text = file.text();
            (
                text[edit.span.lo.to_usize()..edit.span.hi.to_usize()].to_string(),
                edit.new_text.clone(),
            )
        })
        .collect()
}

#[test]
fn e0201_offers_an_import_of_an_exported_name() {
    let (scratch, _root, frontend) = analyze(
        "actions-import",
        &[
            (
                "main.tn",
                "import lib.Thing;\nfunction main(): void { let x = widget(); }\n",
            ),
            (
                "lib.tn",
                "export struct Thing { }\nexport function widget(): i32 { return 1; }\n",
            ),
        ],
    );
    let span = primary(&frontend, "E0201");
    let candidates = actions(&frontend, "E0201", span);
    assert_eq!(candidates.len(), 1, "{candidates:#?}");
    let candidate = &candidates[0];
    assert_eq!(candidate.title, "Import lib.widget");
    assert!(candidate.preferred);
    let edits = edited(&frontend, candidate);
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0].0, "");
    assert_eq!(edits[0].1, "\nimport lib.widget;");
    drop(scratch);
}

#[test]
fn e0201_offers_a_qualified_name_through_a_module_binding() {
    let (scratch, _root, frontend) = analyze(
        "actions-qualify",
        &[
            (
                "main.tn",
                "import lib;\nfunction main(): void { let x = widget(); }\n",
            ),
            ("lib.tn", "export function widget(): i32 { return 1; }\n"),
        ],
    );
    let span = primary(&frontend, "E0201");
    let candidates = actions(&frontend, "E0201", span);
    let titles: Vec<&str> = candidates
        .iter()
        .map(|candidate| candidate.title.as_str())
        .collect();
    assert!(titles.contains(&"Import lib.widget"), "{titles:?}");
    assert!(titles.contains(&"Qualify as lib.widget"), "{titles:?}");
    assert!(candidates.iter().all(|candidate| !candidate.preferred));
    let qualify = candidates
        .iter()
        .find(|candidate| candidate.title == "Qualify as lib.widget")
        .unwrap();
    let edits = edited(&frontend, qualify);
    assert_eq!(
        edits,
        vec![("widget".to_string(), "lib.widget".to_string())]
    );
    drop(scratch);
}

#[test]
fn w1101_inserts_the_write_mark() {
    let (scratch, _root, frontend) = analyze(
        "actions-write",
        &[(
            "main.tn",
            "function bump(write value: i32): void { value = value + 1; }\n\
             function main(): void { let n = 0; bump(n); }\n",
        )],
    );
    let span = primary(&frontend, "W1101");
    let candidates = actions(&frontend, "W1101", span);
    assert_eq!(candidates.len(), 1, "{candidates:#?}");
    assert_eq!(candidates[0].title, "Add the `write` mark");
    assert!(candidates[0].preferred);
    let edits = edited(&frontend, &candidates[0]);
    assert_eq!(edits, vec![("".to_string(), "write ".to_string())]);
    assert_eq!(
        candidates[0].edits[0].span.lo, span.lo,
        "the mark goes before the argument"
    );
    drop(scratch);
}

#[test]
fn e4614_removes_the_leading_dot_of_the_pattern() {
    let (scratch, _root, frontend) = analyze(
        "actions-dot",
        &[(
            "main.tn",
            "function main(): void {\n\
             let o: i32? = 5;\n\
             match (o) { .some(v) => { println(v); }, .none => {} }\n\
             }\n",
        )],
    );
    let span = primary(&frontend, "E4614");
    let candidates = actions(&frontend, "E4614", span);
    assert_eq!(candidates.len(), 1, "{candidates:#?}");
    assert_eq!(candidates[0].title, "Remove the leading dot");
    assert!(candidates[0].preferred);
    let edits = edited(&frontend, &candidates[0]);
    assert_eq!(edits, vec![(".".to_string(), String::new())]);
    drop(scratch);
}

#[test]
fn w0302_discards_a_non_trailing_result() {
    let (scratch, _root, frontend) = analyze(
        "actions-result",
        &[(
            "main.tn",
            "function f(): Result<i32, i32> { return Ok(1); }\n\
             function main(): void { f(); let x = 1; }\n",
        )],
    );
    let span = primary(&frontend, "W0302");
    let candidates = actions(&frontend, "W0302", span);
    assert_eq!(candidates.len(), 1, "{candidates:#?}");
    assert_eq!(candidates[0].title, "Discard the Result explicitly");
    let edits = edited(&frontend, &candidates[0]);
    assert_eq!(edits, vec![("".to_string(), "let _ = ".to_string())]);
    assert_eq!(candidates[0].edits[0].span.lo, span.lo);
    drop(scratch);
}

#[test]
fn w3201_replaces_only_the_attribute_name() {
    let (scratch, _root, frontend) = analyze(
        "actions-attribute",
        &[(
            "main.tn",
            "@repp(C)\n\
             struct Pair { x: i32 }\n\
             function main(): void { let p = Pair { x: 1 }; }\n",
        )],
    );
    let span = primary(&frontend, "W3201");
    let candidates = actions(&frontend, "W3201", span);
    assert_eq!(candidates.len(), 1, "{candidates:#?}");
    assert_eq!(candidates[0].title, "Replace with @repr");
    assert!(candidates[0].preferred);
    let edits = edited(&frontend, &candidates[0]);
    assert_eq!(edits, vec![("repp".to_string(), "repr".to_string())]);
    drop(scratch);
}

#[test]
fn an_unrelated_code_has_no_actions() {
    let (scratch, _root, frontend) = analyze(
        "actions-unrelated",
        &[("main.tn", "function main(): void { let x: i32 = true; }\n")],
    );
    let span = primary(&frontend, "E0301");
    assert!(actions(&frontend, "E0301", span).is_empty());
    drop(scratch);
}

#[test]
fn e4305_makes_a_same_package_declaration_internal_in_its_own_file() {
    let (scratch, root, frontend) = analyze(
        "actions-private-internal",
        &[
            (
                "package.tn.json",
                "{ \"name\": \"pkg\", \"version\": \"0.1.0\" }\n",
            ),
            (
                "main.tn",
                "import lib.Thing;\nfunction main(): void { let x = Thing { v: 1 }; }\n",
            ),
            ("lib.tn", "struct Thing { v: i32 }\n"),
        ],
    );
    let span = primary(&frontend, "E4305");
    let candidates = actions(&frontend, "E4305", span);
    assert_eq!(candidates.len(), 1, "{candidates:#?}");
    assert_eq!(candidates[0].title, "Make `Thing` `internal`");
    assert!(candidates[0].preferred);
    let edit = &candidates[0].edits[0];
    let file = frontend.sources.file(edit.span.src);
    assert!(file.name().ends_with("lib.tn"), "{}", file.name());
    assert_eq!(edit.span.lo.0, 0, "the declaration keyword begins the file");
    assert_eq!(edit.new_text, "internal ");
    let rebuilt = format!("internal {}", file.text());
    write(&scratch.path().join("lib.tn"), &rebuilt);
    let again =
        Project::new(&root, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
    assert!(
        !again
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E4305"),
        "{:?}",
        again.diagnostics
    );
}

#[test]
fn e4305_exports_a_private_declaration_of_a_dependency_package() {
    let scratch = Scratch::new("actions-private-export");
    let app = scratch.path().join("app");
    let lib = scratch.path().join("dep");
    std::fs::create_dir_all(&app).unwrap();
    std::fs::create_dir_all(&lib).unwrap();
    write(
        &app.join("package.tn.json"),
        "{ \"name\": \"app\", \"version\": \"0.1.0\", \"dependencies\": { \"dep\": { \"path\": \"../dep\" } } }\n",
    );
    write(
        &lib.join("package.tn.json"),
        "{ \"name\": \"dep\", \"version\": \"0.1.0\" }\n",
    );
    write(
        &app.join("main.tn"),
        "import dep.lib.Hidden;\nfunction main(): void { let x = Hidden { v: 1 }; }\n",
    );
    write(&lib.join("lib.tn"), "struct Hidden { v: i32 }\n");
    let root = app.join("main.tn");
    let frontend =
        Project::new(&root, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
    assert!(
        frontend.data.is_some() || frontend.actions.is_some(),
        "{:?}",
        frontend.diagnostics
    );
    let span = primary(&frontend, "E4305");
    let candidates = actions(&frontend, "E4305", span);
    assert_eq!(candidates.len(), 1, "{candidates:#?}");
    assert_eq!(candidates[0].title, "Export `Hidden`");
    let edit = &candidates[0].edits[0];
    let file = frontend.sources.file(edit.span.src);
    assert!(file.name().ends_with("lib.tn"), "{}", file.name());
    assert_eq!(edit.new_text, "export ");
    let rebuilt = format!("export {}", file.text());
    write(&lib.join("lib.tn"), &rebuilt);
    let again =
        Project::new(&root, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
    assert!(
        !again
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E4305"),
        "{:?}",
        again.diagnostics
    );
}
