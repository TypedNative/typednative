use analysis::{AnalysisOptions, Frontend, Overlay, Project};
use test_support::scratch::Scratch;

fn fixture(tag: &str) -> (Scratch, std::path::PathBuf, Frontend) {
    let scratch = Scratch::new(tag);
    let root = scratch.path().join("main.tn");
    std::fs::write(
        &root,
        "import bridge;\nfunction main(): void { let item = bridge.make(); print(item.show()); }\n",
    )
    .unwrap();
    std::fs::write(scratch.path().join("owner.tn"), "export interface Show { function show(read self): i32; }\nexport struct Item { value: i32 }\nItem implements Show { function show(read self): i32 { return self.value; } }\nexport function make(): Item { return Item(7); }\n").unwrap();
    std::fs::write(
        scratch.path().join("bridge.tn"),
        "import owner;\nexport function make(): owner.Item { return owner.make(); }\n",
    )
    .unwrap();
    let frontend =
        Project::new(&root, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
    assert!(frontend.data.is_some(), "{:?}", frontend.diagnostics);
    (scratch, root, frontend)
}

#[test]
fn e4305_imports_the_implements_methods_defining_module_and_rechecks() {
    let (_scratch, root, frontend) = fixture("actions-extension-import");
    let diagnostic = frontend
        .diagnostics
        .iter()
        .find(|d| d.code == "E4305")
        .expect("transitively reached implements method");
    let span = diagnostic.labels.iter().find(|l| l.primary).unwrap().span;
    let candidates = frontend.code_actions(span.src, span.lo.0, diagnostic, span);
    assert_eq!(candidates.len(), 1, "{candidates:?}");
    assert_eq!(candidates[0].title, "Import owner");
    assert!(candidates[0].preferred);
    assert_eq!(candidates[0].edits.len(), 1);
    let edit = &candidates[0].edits[0];
    assert_eq!(edit.span.src, span.src);
    assert_eq!(edit.new_text, "\nimport owner;");
    let file = frontend.sources.file(edit.span.src);
    let mut patched = file.text().to_string();
    patched.replace_range(
        edit.span.lo.to_usize()..edit.span.hi.to_usize(),
        &edit.new_text,
    );
    std::fs::write(&root, patched).unwrap();
    let again =
        Project::new(&root, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
    assert!(!again.has_errors(), "{:?}", again.diagnostics);
}

#[test]
fn extension_import_uses_note_span_not_diagnostic_message() {
    let (_scratch, _root, frontend) = fixture("actions-extension-note");
    let mut diagnostic = frontend
        .diagnostics
        .iter()
        .find(|d| d.code == "E4305")
        .unwrap()
        .clone();
    let span = diagnostic.labels.iter().find(|l| l.primary).unwrap().span;
    diagnostic.message = "deliberately unrelated wording".into();
    diagnostic.children[0].message = "do not parse a module path from this text".into();
    let candidates = frontend.code_actions(span.src, span.lo.0, &diagnostic, span);
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].title, "Import owner");
    diagnostic.children.clear();
    assert!(frontend
        .code_actions(span.src, span.lo.0, &diagnostic, span)
        .is_empty());
}

#[test]
fn extension_import_refuses_a_conflicting_local_binding_and_rechecks_when_free() {
    let (_scratch, root, _) = fixture("actions-extension-binding-conflict");
    for caller in [
        "import bridge as owner;\nfunction main(): void { let item = owner.make(); print(item.show()); }\n",
        "import bridge;\nconst owner: i32 = 1;\nfunction main(): void { let item = bridge.make(); print(item.show()); }\n",
        "import bridge;\nexport struct owner {}\nfunction main(): void { let item = bridge.make(); print(item.show()); }\n",
    ] {
        std::fs::write(&root, caller).unwrap();
        let frontend =
            Project::new(&root, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
        let diagnostic = frontend.diagnostics.iter().find(|d| d.code == "E4305").unwrap();
        assert!(!frontend.diagnostics.iter().any(|d| d.code == "E4304"));
        let span = diagnostic.labels.iter().find(|l| l.primary).unwrap().span;
        let actions = frontend.code_actions(span.src, span.lo.0, diagnostic, span);

        // Applying the old suggestion fails reanalysis with a binding conflict.
        std::fs::write(&root, format!("{caller}\nimport owner;\n")).unwrap();
        let broken =
            Project::new(&root, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
        assert!(broken.diagnostics.iter().any(|d| d.code == "E4304"));
        // An import/import collision is rejected during discovery, before method checking.
        assert!(actions.is_empty(), "{caller}\n{actions:?}");
    }

    std::fs::write(&root, "import bridge as factory;\nfunction main(): void { let item = factory.make(); print(item.show()); }\n").unwrap();
    let frontend =
        Project::new(&root, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
    let diagnostic = frontend
        .diagnostics
        .iter()
        .find(|d| d.code == "E4305")
        .unwrap();
    let span = diagnostic.labels.iter().find(|l| l.primary).unwrap().span;
    let actions = frontend.code_actions(span.src, span.lo.0, diagnostic, span);
    assert_eq!(actions.len(), 1);
    let edit = &actions[0].edits[0];
    let mut text = frontend.sources.file(span.src).text().to_string();
    text.replace_range(
        edit.span.lo.to_usize()..edit.span.hi.to_usize(),
        &edit.new_text,
    );
    std::fs::write(&root, text).unwrap();
    let again =
        Project::new(&root, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
    assert!(!again.has_errors(), "{:?}", again.diagnostics);
}

#[test]
fn extension_import_never_treats_named_pack_activation_as_e4305() {
    let (_scratch, _root, frontend) = fixture("actions-extension-pack");
    let mut diagnostic = frontend
        .diagnostics
        .iter()
        .find(|d| d.code == "E4305")
        .unwrap()
        .clone();
    let span = diagnostic.labels.iter().find(|l| l.primary).unwrap().span;
    diagnostic.code = "E4806".into();
    assert!(frontend
        .code_actions(span.src, span.lo.0, &diagnostic, span)
        .is_empty());
}

#[test]
fn extension_import_refuses_an_already_imported_module_alias() {
    let (_scratch, _root, mut frontend) = fixture("actions-extension-duplicate");
    let diagnostic = frontend
        .diagnostics
        .iter()
        .find(|d| d.code == "E4305")
        .unwrap()
        .clone();
    let span = diagnostic.labels.iter().find(|l| l.primary).unwrap().span;
    let graph = frontend
        .data
        .as_mut()
        .unwrap()
        .module_graph
        .as_mut()
        .unwrap();
    let caller = graph
        .modules
        .iter_mut()
        .find(|m| m.source == span.src)
        .unwrap();
    let mut alias = caller.imports[0].clone();
    alias.path = vec![symbol::sym("owner")];
    alias.local_name = symbol::sym("O");
    caller.imports.push(alias);
    assert!(frontend
        .code_actions(span.src, span.lo.0, &diagnostic, span)
        .is_empty());
}

#[test]
fn extension_import_refuses_generated_callers() {
    let (scratch, root, frontend) = fixture("actions-extension-generated");
    let generated = scratch.path().join(".tn-generated");
    std::fs::create_dir(&generated).unwrap();
    for name in ["main.tn", "bridge.tn", "owner.tn"] {
        std::fs::copy(scratch.path().join(name), generated.join(name)).unwrap();
    }
    drop(frontend);
    let generated_root = generated.join(root.file_name().unwrap());
    let frontend = Project::new(&generated_root, AnalysisOptions::default())
        .analyze_frontend(&Overlay::default());
    let diagnostic = frontend
        .diagnostics
        .iter()
        .find(|d| d.code == "E4305")
        .unwrap();
    let span = diagnostic.labels.iter().find(|l| l.primary).unwrap().span;
    assert!(frontend
        .code_actions(span.src, span.lo.0, diagnostic, span)
        .is_empty());
}

#[test]
fn extension_import_dependency_edits_require_the_existing_opt_in() {
    let scratch = Scratch::new("actions-extension-dependency");
    let app = scratch.path().join("app");
    let dep = scratch.path().join("dep");
    std::fs::create_dir(&app).unwrap();
    std::fs::create_dir(&dep).unwrap();
    std::fs::write(
        app.join("package.tn.json"),
        r#"{"name":"app","version":"0.1.0","dependencies":{"dep":{"path":"../dep"}}}"#,
    )
    .unwrap();
    std::fs::write(
        dep.join("package.tn.json"),
        r#"{"name":"dep","version":"0.1.0"}"#,
    )
    .unwrap();
    std::fs::write(
        app.join("main.tn"),
        "import dep.calls; function main(): void { dep.calls.run(); }",
    )
    .unwrap();
    std::fs::write(dep.join("owner.tn"), "export interface Show { function show(read self): i32; } export struct Item { value: i32 } Item implements Show { function show(read self): i32 { return self.value; } } export function make(): Item { return Item(7); }").unwrap();
    std::fs::write(
        dep.join("bridge.tn"),
        "import dep.owner; export function make(): dep.owner.Item { return dep.owner.make(); }",
    )
    .unwrap();
    std::fs::write(dep.join("calls.tn"), "import dep.bridge; export function run(): void { let item = dep.bridge.make(); print(item.show()); }").unwrap();
    for opt_in in [false, true] {
        let options = AnalysisOptions {
            rename_outside_root_package: opt_in,
            ..AnalysisOptions::default()
        };
        let frontend =
            Project::new(app.join("main.tn"), options).analyze_frontend(&Overlay::default());
        let diagnostic = frontend
            .diagnostics
            .iter()
            .find(|d| d.code == "E4305")
            .unwrap_or_else(|| panic!("{:?}", frontend.diagnostics));
        let span = diagnostic.labels.iter().find(|l| l.primary).unwrap().span;
        let candidates = frontend.code_actions(span.src, span.lo.0, diagnostic, span);
        assert_eq!(candidates.len(), usize::from(opt_in), "{candidates:?}");
        if let Some(candidate) = candidates.first() {
            assert_eq!(candidate.title, "Import dep.owner");
            assert_eq!(candidate.edits[0].span.src, span.src);
            assert!(frontend.sources.file(span.src).name().ends_with("calls.tn"));
        }
    }
}

#[test]
fn extension_import_can_target_a_declared_dependency_without_editing_it() {
    let scratch = Scratch::new("actions-extension-import-dependency");
    let app = scratch.path().join("app");
    let dep = scratch.path().join("dep");
    std::fs::create_dir(&app).unwrap();
    std::fs::create_dir(&dep).unwrap();
    std::fs::write(
        app.join("package.tn.json"),
        r#"{"name":"app","version":"0.1.0","dependencies":{"dep":{"path":"../dep"}}}"#,
    )
    .unwrap();
    std::fs::write(
        dep.join("package.tn.json"),
        r#"{"name":"dep","version":"0.1.0"}"#,
    )
    .unwrap();
    let root = app.join("main.tn");
    std::fs::write(&root, "import dep.bridge; function main(): void { let item = dep.bridge.make(); print(item.show()); }").unwrap();
    let owner_text = "export interface Show { function show(read self): i32; } export struct Item { value: i32 } Item implements Show { function show(read self): i32 { return self.value; } } export function make(): Item { return Item(7); }";
    std::fs::write(dep.join("owner.tn"), owner_text).unwrap();
    std::fs::write(
        dep.join("bridge.tn"),
        "import dep.owner; export function make(): dep.owner.Item { return dep.owner.make(); }",
    )
    .unwrap();
    let frontend =
        Project::new(&root, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
    let diagnostic = frontend
        .diagnostics
        .iter()
        .find(|d| d.code == "E4305")
        .unwrap_or_else(|| panic!("{:?}", frontend.diagnostics));
    let span = diagnostic.labels.iter().find(|l| l.primary).unwrap().span;
    let candidates = frontend.code_actions(span.src, span.lo.0, diagnostic, span);
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].title, "Import dep.owner");
    assert_eq!(candidates[0].edits[0].span.src, span.src);
    let file = frontend.sources.file(span.src);
    assert!(file.name().ends_with("main.tn"));
    let edit = &candidates[0].edits[0];
    let mut text = file.text().to_string();
    text.replace_range(
        edit.span.lo.to_usize()..edit.span.hi.to_usize(),
        &edit.new_text,
    );
    std::fs::write(&root, text).unwrap();
    let again =
        Project::new(&root, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
    assert!(!again.has_errors(), "{:?}", again.diagnostics);
    assert_eq!(
        std::fs::read_to_string(dep.join("owner.tn")).unwrap(),
        owner_text
    );
}

#[test]
fn extension_import_never_edits_a_read_only_library_source_even_with_opt_in() {
    let (_scratch, _root, mut frontend) = fixture("actions-extension-readonly");
    let mut diagnostic = frontend
        .diagnostics
        .iter()
        .find(|d| d.code == "E4305")
        .unwrap()
        .clone();
    let mut span = diagnostic.labels.iter().find(|l| l.primary).unwrap().span;
    span.src = frontend
        .sources
        .add("<std.example>", "function f(): void {}");
    diagnostic
        .labels
        .iter_mut()
        .find(|l| l.primary)
        .unwrap()
        .span = span;
    frontend.options.rename_outside_root_package = true;
    assert!(frontend
        .code_actions(span.src, span.lo.0, &diagnostic, span)
        .is_empty());
}
