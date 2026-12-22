use analysis::{AnalysisOptions, Overlay, Project};
use test_support::scratch::Scratch;

#[test]
fn remote_manifest_dependency_namespace_and_custom_root_are_real_packages() {
    let scratch = Scratch::new("remote-package-graph");
    let app = scratch.path().join("authority/app");
    let dep = scratch.path().join("authority/math");
    let main = app.join("code/main.tn");
    let mut files = Overlay::new();
    files.set(app.join("package.tn.json"), r#"{"name":"app","version":"1.0.0","dependencies":{"calc":{"package":"math","path":"../math"}}}"#);
    files.set(
        dep.join("package.tn.json"),
        r#"{"name":"math","version":"1.2.0"}"#,
    );
    files.set(app.join("build.tn"), "import std.build; export function build(write b: build.Context) { let d = b.dependency(\"calc\"); let t = b.executable(\"app\", b.source(\"code/main.tn\")); t.namespace(\"numbers\", d.namespace()); t.namespace_path(\"helpers\", \"extra\"); }");
    files.set(&main, "import numbers.value; import helpers.tool; function main(): i32 { return value.answer() + tool.answer(); }");
    files.set(
        dep.join("src/value.tn"),
        "export function answer(): i32 { return 40; }",
    );
    files.set(
        app.join("extra/tool.tn"),
        "export function answer(): i32 { return 2; }",
    );
    let result = Project::new_snapshot(&main, AnalysisOptions::default()).analyze_frontend(&files);
    assert!(!result.has_errors(), "{:?}", result.diagnostics);
    let graph = &result.data.as_ref().unwrap().package_graph;
    assert!(!graph.is_synthetic());
    assert_eq!(graph.len(), 2);
    assert_eq!(graph.get(graph.root()).metadata.name.as_ref(), "app");
    assert!(result.source_id(&dep.join("src/value.tn")).is_some());
    assert!(!main.exists());
}

#[test]
fn remote_metadata_is_validated_and_never_ignored_like_untitled() {
    let scratch = Scratch::new("remote-invalid-manifest");
    let main = scratch.path().join("app/src/main.tn");
    let mut files = Overlay::new();
    files.set(&main, "function main(): void {}");
    files.set(scratch.path().join("app/package.tn.json"), "broken json");
    let result = Project::new_snapshot(&main, AnalysisOptions::default()).analyze_frontend(&files);
    assert!(
        result.diagnostics.iter().any(|d| d.code == "E4401"),
        "{:?}",
        result.diagnostics
    );
    let untitled = Project::new_virtual(&main, AnalysisOptions::default()).analyze_frontend(&files);
    assert!(!untitled.has_errors(), "{:?}", untitled.diagnostics);
}

#[test]
fn remote_locks_require_snapshot_metadata_and_track_source_hashes() {
    let scratch = Scratch::new("remote-locks");
    let app = scratch.path().join("app");
    let main = app.join("src/main.tn");
    let mut files = Overlay::new();
    files.set(&main, "function main(): void {}");
    files.set(
        app.join("package.tn.json"),
        r#"{"name":"app","version":"1.0.0"}"#,
    );
    let opts = AnalysisOptions {
        locked: true,
        ..AnalysisOptions::default()
    };
    let project = Project::new_snapshot(&main, opts);
    let missing = project.analyze_frontend(&files);
    assert!(
        missing.diagnostics.iter().any(|d| d.code == "E4408"),
        "{:?}",
        missing.diagnostics
    );
    let unlocked =
        Project::new_snapshot(&main, AnalysisOptions::default()).analyze_frontend(&files);
    let graph = &unlocked
        .data
        .as_ref()
        .expect("unlocked package")
        .package_graph;
    files.set(
        app.join("tn.lock"),
        pkg::Lockfile::from_graph(graph, &app).to_json(),
    );
    let valid = project.analyze_frontend(&files);
    assert!(!valid.has_errors(), "{:?}", valid.diagnostics);
    files.set(&main, "function main(): void { let changed = 1; }");
    let drift = project.analyze_frontend(&files);
    assert!(
        drift.diagnostics.iter().any(|d| d.code == "E4409"),
        "{:?}",
        drift.diagnostics
    );
    files.set(app.join("tn.lock"), "not json");
    let corrupt = Project::new_snapshot(&main, AnalysisOptions::default()).analyze_frontend(&files);
    assert!(
        corrupt.diagnostics.iter().any(|d| d.code == "E4401"),
        "{:?}",
        corrupt.diagnostics
    );
}

#[test]
fn remote_missing_dependency_does_not_read_host_manifest() {
    let scratch = Scratch::new("remote-host-isolation");
    let app = scratch.path().join("app");
    let main = app.join("src/main.tn");
    let dep = scratch.path().join("dep");
    std::fs::create_dir_all(dep.join("src")).unwrap();
    std::fs::write(
        dep.join("package.tn.json"),
        r#"{"name":"dep","version":"1.0.0"}"#,
    )
    .unwrap();
    std::fs::write(
        dep.join("src/value.tn"),
        "export function answer(): i32 { return 42; }",
    )
    .unwrap();
    let mut files = Overlay::new();
    files.set(&main, "function main(): void {}");
    files.set(
        app.join("package.tn.json"),
        r#"{"name":"app","version":"1.0.0","dependencies":{"dep":{"path":"../dep"}}}"#,
    );
    let project = Project::new_snapshot(&main, AnalysisOptions::default());
    let result = project.analyze_frontend(&files);
    assert!(
        result.diagnostics.iter().any(|d| d.code == "E4406"),
        "{:?}",
        result.diagnostics
    );
    files.set(
        dep.join("package.tn.json"),
        r#"{"name":"dep","version":"1.0.0"}"#,
    );
    files.set(
        dep.join("src/value.tn"),
        "export function answer(): i32 { return 42; }",
    );
    let restored = project.analyze_frontend(&files);
    assert!(!restored.has_errors(), "{:?}", restored.diagnostics);
    files.remove(dep.join("package.tn.json"));
    let removed = project.analyze_frontend(&files);
    assert!(
        removed.diagnostics.iter().any(|d| d.code == "E4406"),
        "{:?}",
        removed.diagnostics
    );
}

#[test]
fn remote_workspace_member_uses_shared_lock_and_nested_package_identity() {
    let scratch = Scratch::new("remote-workspace");
    let ws = scratch.path().join("workspace");
    let app = ws.join("members/app");
    let dep = app.join("vendor/lib");
    let main = app.join("src/main.tn");
    let dep_source = dep.join("src/value.tn");
    let mut files = Overlay::new();
    files.set(
        ws.join("package.tn.json"),
        r#"{"name":"workspace","version":"1.0.0","workspaces":["members/*"]}"#,
    );
    files.set(
        app.join("package.tn.json"),
        r#"{"name":"app","version":"1.0.0","dependencies":{"lib":{"path":"vendor/lib"}}}"#,
    );
    files.set(
        dep.join("package.tn.json"),
        r#"{"name":"lib","version":"1.0.0"}"#,
    );
    files.set(app.join("build.tn"), "import std.build; export function build(write b: build.Context) { let d = b.dependency(\"lib\"); let t = b.executable(\"app\", b.source(\"src/main.tn\")); t.namespace(\"library\", d.namespace()); }");
    files.set(
        &main,
        "import library.value; function main(): i32 { return value.answer(); }",
    );
    files.set(&dep_source, "export function answer(): i32 { return 42; }");
    let project = Project::new_snapshot(&main, AnalysisOptions::default());
    let result = project.analyze_frontend(&files);
    assert!(!result.has_errors(), "{:?}", result.diagnostics);
    let graph = &result.data.as_ref().unwrap().package_graph;
    assert_eq!(graph.len(), 3);
    assert_eq!(graph.get(graph.root()).metadata.name.as_ref(), "workspace");
    let app_id = graph.package_for_path(&main).unwrap();
    let dep_id = graph.package_for_path(&dep_source).unwrap();
    assert_ne!(app_id, dep_id);
    let index = pkg::graph::PackageIndex::from_graph(graph);
    assert_eq!(index.package_for_path(&dep_source), Some(dep_id));
    files.set(
        ws.join("tn.lock"),
        pkg::Lockfile::from_graph(graph, &ws).to_json(),
    );
    let locked = Project::new_snapshot(
        &main,
        AnalysisOptions {
            locked: true,
            ..AnalysisOptions::default()
        },
    );
    let result = locked.analyze_frontend(&files);
    assert!(!result.has_errors(), "{:?}", result.diagnostics);
    files.set(
        &dep_source,
        "internal function answer(): i32 { return 42; }",
    );
    let hidden = project.analyze_frontend(&files);
    assert!(
        hidden.has_errors(),
        "a nested dependency's internal item cannot cross packages"
    );
}

#[test]
fn remote_dependency_errors_keep_canonical_package_diagnostics() {
    let scratch = Scratch::new("remote-package-errors");
    let app = scratch.path().join("app");
    let dep = scratch.path().join("dep");
    let main = app.join("src/main.tn");
    let mut files = Overlay::new();
    files.set(&main, "function main(): void {}");
    files.set(app.join("package.tn.json"), r#"{"name":"app","version":"1.0.0","dependencies":{"dep":{"path":"../dep","version":"^1.0.0"}}}"#);
    let project = Project::new_snapshot(&main, AnalysisOptions::default());
    for manifest in [
        r#"{"name":"wrong","version":"1.0.0"}"#,
        r#"{"name":"dep","version":"2.0.0"}"#,
    ] {
        files.set(dep.join("package.tn.json"), manifest);
        let result = project.analyze_frontend(&files);
        assert!(
            result.diagnostics.iter().any(|d| d.code == "E4405"),
            "{:?}",
            result.diagnostics
        );
    }
    files.set(
        dep.join("package.tn.json"),
        r#"{"name":"dep","version":"1.0.0","dependencies":{"app":{"path":"../app"}}}"#,
    );
    let cycle = project.analyze_frontend(&files);
    assert!(
        cycle.diagnostics.iter().any(|d| d.code == "E4407"),
        "{:?}",
        cycle.diagnostics
    );
}

#[test]
fn remote_source_and_root_input_never_fall_back_to_disk() {
    let scratch = Scratch::new("remote-module-isolation");
    let app = scratch.path().join("app");
    std::fs::create_dir_all(app.join("src")).unwrap();
    let main = app.join("src/main.tn");
    std::fs::write(app.join("package.tn.json"), "broken host manifest").unwrap();
    std::fs::write(&main, "function main(): void {}").unwrap();
    std::fs::write(
        app.join("src/host.tn"),
        "export function answer(): i32 { return 42; }",
    )
    .unwrap();
    let mut files = Overlay::new();
    files.set(
        &main,
        "import host; function main(): i32 { return host.answer(); }",
    );
    files.set(
        app.join("package.tn.json"),
        r#"{"name":"app","version":"1.0.0"}"#,
    );
    let project = Project::new_snapshot(&main, AnalysisOptions::default());
    let missing = project.analyze_frontend(&files);
    assert!(
        missing.diagnostics.iter().any(|d| d.code == "E4301"),
        "{:?}",
        missing.diagnostics
    );
    files.set(
        app.join("src/host.tn"),
        "export function answer(): i32 { return 42; }",
    );
    assert!(!project.analyze_frontend(&files).has_errors());
    files.remove(&main);
    let removed = project.analyze_frontend(&files);
    assert!(
        removed.diagnostics.iter().any(|d| d.code == "E4401"),
        "{:?}",
        removed.diagnostics
    );
}

#[test]
fn snapshot_hash_matches_disk_and_lock_structure_drift_is_rejected() {
    let scratch = Scratch::new("remote-hash-parity");
    let root = scratch.path().join("app");
    let main = root.join("src/main.tn");
    let sources = [
        (
            "package.tn.json",
            "{\"name\":\"app\",\"version\":\"1.0.0\"}\r\n",
        ),
        ("src/main.tn", "function main(): void {}\r\n"),
        ("src/target/kept.tn", "// included\r\n"),
        ("target/ignored.tn", "// omitted"),
        (".tn-generated/ignored.tn", "// omitted"),
        ("src/.git/ignored.tn", "// omitted"),
    ];
    let mut files = Overlay::new();
    for (path, text) in sources {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        files.set(path, text);
    }
    let result = Project::new_snapshot(&main, AnalysisOptions::default()).analyze_frontend(&files);
    assert!(!result.has_errors(), "{:?}", result.diagnostics);
    let graph = &result.data.as_ref().unwrap().package_graph;
    assert_eq!(
        graph.get(graph.root()).content_hash.as_deref(),
        Some(pkg::manifest::package_hash(&root).unwrap().as_str())
    );
    let lock = pkg::Lockfile::from_graph(graph, &root).to_json();
    files.set(root.join("tn.lock"), lock.replace("1.0.0", "1.0.1"));
    let result = Project::new_snapshot(
        &main,
        AnalysisOptions {
            locked: true,
            ..AnalysisOptions::default()
        },
    )
    .analyze_frontend(&files);
    assert!(
        result.diagnostics.iter().any(|d| d.code == "E4408"),
        "{:?}",
        result.diagnostics
    );
}

#[test]
fn snapshot_build_metadata_changes_namespace_roots_and_reports_invalid_builds() {
    let scratch = Scratch::new("remote-build-change");
    let root = scratch.path().join("app");
    let main = root.join("src/main.tn");
    let mut files = Overlay::new();
    files.set(
        &main,
        "import alias.value; function main(): i32 { return value.answer(); }",
    );
    files.set(
        root.join("package.tn.json"),
        r#"{"name":"app","version":"1.0.0"}"#,
    );
    files.set(
        root.join("extra/value.tn"),
        "export function answer(): i32 { return 42; }",
    );
    let build = "import std.build; export function build(write b: build.Context) { let t = b.executable(\"app\", b.source(\"src/main.tn\")); t.namespace_path(\"alias\", \"extra\"); }";
    files.set(root.join("build.tn"), build);
    let project = Project::new_snapshot(&main, AnalysisOptions::default());
    assert!(!project.analyze_frontend(&files).has_errors());
    files.set(root.join("build.tn"), build.replace("extra", "missing"));
    assert!(project.analyze_frontend(&files).has_errors());
    files.set(root.join("build.tn"), "function wrong(): void {}");
    let invalid = project.analyze_frontend(&files);
    assert!(
        invalid.diagnostics.iter().any(|d| d.code == "E4432"),
        "{:?}",
        invalid.diagnostics
    );
    files.set(root.join("build.tn"), build);
    assert!(!project.analyze_frontend(&files).has_errors());
}

#[test]
fn snapshot_c_import_requires_generated_bindings_without_executing_tools() {
    let scratch = Scratch::new("remote-cimport");
    let root = scratch.path().join("app");
    let main = root.join("src/main.tn");
    let mut files = Overlay::new();
    files.set(
        &main,
        "import c \"not-a-host-header.h\" as native; function main(): void {}",
    );
    files.set(
        root.join("package.tn.json"),
        r#"{"name":"app","version":"1.0.0"}"#,
    );
    let result = Project::new_snapshot(&main, AnalysisOptions::default()).analyze_frontend(&files);
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4432" && d.message.contains("host generation is disabled")),
        "{:?}",
        result.diagnostics
    );
    assert!(!root.exists());
}

#[test]
fn snapshot_build_actions_are_rejected_before_reading_inputs() {
    let scratch = Scratch::new("remote-action");
    let root = scratch.path().join("app");
    let main = root.join("src/main.tn");
    let mut files = Overlay::new();
    files.set(&main, "function main(): void {}");
    files.set(
        root.join("package.tn.json"),
        r#"{"name":"app","version":"1.0.0"}"#,
    );
    files.set(root.join("build.tn"), "import std.build; export function build(write b: build.Context) { let tool = b.system_tool(\"not-a-host-tool\"); let input = b.input_file(\"unavailable.json\"); b.action(tool, [input], [\"generated/output.tn\"], []); }");
    let result = Project::new_snapshot(&main, AnalysisOptions::default()).analyze_frontend(&files);
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4432" && d.message.contains("build actions")),
        "{:?}",
        result.diagnostics
    );
    assert!(!root.exists());
}

#[test]
fn remote_namespace_bindings_are_target_scoped_and_aliases_preserve_source_identity() {
    let scratch = Scratch::new("remote-target-roots");
    let root = scratch.path().join("app");
    let dep = scratch.path().join("dep");
    let first = root.join("first/main.tn");
    let second = root.join("second/main.tn");
    let dep_source = dep.join("src/value.tn");
    let mut files = Overlay::new();
    files.set(
        root.join("package.tn.json"),
        r#"{"name":"app","version":"1.0.0","dependencies":{"dep":{"path":"../dep"}}}"#,
    );
    files.set(
        dep.join("package.tn.json"),
        r#"{"name":"dep","version":"1.0.0"}"#,
    );
    files.set(root.join("build.tn"), "import std.build; export function build(write b: build.Context) { let d = b.dependency(\"dep\"); let one = b.executable(\"one\", b.source(\"first/main.tn\")); one.namespace(\"a\", d.namespace()); one.namespace(\"b\", d.namespace()); let two = b.executable(\"two\", b.source(\"second/main.tn\")); }");
    files.set(&first, "import a.value as left; import b.value as right; function main(): i32 { return left.answer() + right.answer(); }");
    files.set(
        &second,
        "import a.value; function main(): i32 { return value.answer(); }",
    );
    files.set(&dep_source, "export function answer(): i32 { return 21; }");
    let project = Project::new_snapshot(&first, AnalysisOptions::default());
    let result = project.analyze_frontend(&files);
    assert!(!result.has_errors(), "{:?}", result.diagnostics);
    let source = result.source_id(&dep_source).unwrap();
    let graph = result.data.as_ref().unwrap().module_graph.as_ref().unwrap();
    assert_eq!(
        graph
            .modules
            .iter()
            .filter(|module| module.source == source)
            .count(),
        1
    );
    let binding = resolve::modules::ModulePath::new([symbol::sym("a"), symbol::sym("value")]);
    assert_eq!(
        graph.source_root(&binding).unwrap().directory,
        pkg::fs::lexical_path(&dep.join("src"))
    );
    assert!(matches!(
        graph.source_owner(source),
        Some(resolve::loader::SourceOwner::Package(_))
    ));
    assert!(!graph.is_generated_source(source));
    let repeated = project.analyze_frontend(&files);
    assert!(!repeated.has_errors(), "{:?}", repeated.diagnostics);
    assert_eq!(repeated.source_id(&dep_source), Some(source));
    let cached_graph = repeated
        .data
        .as_ref()
        .unwrap()
        .module_graph
        .as_ref()
        .unwrap();
    assert_eq!(
        cached_graph.source_owner(source),
        graph.source_owner(source)
    );
    assert_eq!(
        cached_graph.source_root(&binding),
        graph.source_root(&binding)
    );

    let absent =
        Project::new_snapshot(&second, AnalysisOptions::default()).analyze_frontend(&files);
    assert!(
        absent.diagnostics.iter().any(|d| d.code == "E4301"),
        "{:?}",
        absent.diagnostics
    );
}

#[test]
fn remote_build_scopes_and_test_suites_use_supplied_sources() {
    let scratch = Scratch::new("remote-scope-test-suite");
    let root = scratch.path().join("app");
    let main = root.join("tests/check.tn");
    let mut files = Overlay::new();
    files.set(
        root.join("package.tn.json"),
        r#"{"name":"app","version":"1.0.0"}"#,
    );
    files.set(root.join("build.tn"), "import std.build; export function build(write b: build.Context) { let t = b.test_suite(\"checks\", b.source(\"tests\")); t.scope_path(\"assets\", \"data\"); }");
    files.set(&main, "//@ run-pass\nfunction main(): void {}");
    files.set(root.join("data/resource.txt"), "resource");
    let project = Project::new_snapshot(&main, AnalysisOptions::default());
    let result = project.analyze_frontend(&files);
    assert!(!result.has_errors(), "{:?}", result.diagnostics);
    files.remove(root.join("data/resource.txt"));
    let missing = project.analyze_frontend(&files);
    assert!(
        missing.diagnostics.iter().any(|d| d.code == "E4435"),
        "{:?}",
        missing.diagnostics
    );
    assert!(!root.exists());
}

#[test]
fn remote_namespace_bindings_stay_with_the_declaring_target() {
    let scratch = Scratch::new("remote-target-visibility");
    let root = scratch.path().join("app");
    let first = root.join("first/main.tn");
    let second = root.join("second/main.tn");
    let mut files = Overlay::new();
    files.set(
        root.join("package.tn.json"),
        r#"{"name":"app","version":"1.0.0"}"#,
    );
    files.set(root.join("build.tn"), "import std.build; export function build(write b: build.Context) { let one = b.executable(\"one\", b.source(\"first/main.tn\")); one.namespace_path(\"helper\", \"shared\"); let two = b.executable(\"two\", b.source(\"second/main.tn\")); }");
    let program = "import helper.value; function main(): i32 { return value.answer(); }";
    files.set(&first, program);
    files.set(&second, program);
    files.set(
        root.join("shared/value.tn"),
        "export function answer(): i32 { return 42; }",
    );
    let permitted =
        Project::new_snapshot(&first, AnalysisOptions::default()).analyze_frontend(&files);
    assert!(!permitted.has_errors(), "{:?}", permitted.diagnostics);
    let denied =
        Project::new_snapshot(&second, AnalysisOptions::default()).analyze_frontend(&files);
    assert!(
        denied.diagnostics.iter().any(|d| d.code == "E4301"),
        "{:?}",
        denied.diagnostics
    );
}

#[test]
fn explicit_empty_namespace_directory_survives_merge_and_removal_readdition() {
    use pkg::fs::FileSystem;
    let scratch = Scratch::new("remote-empty-namespace");
    let root = scratch.path().join("app");
    let main = root.join("src/main.tn");
    let namespace = root.join("empty");
    let missing = root.join("missing");
    let mut baseline = Overlay::new();
    baseline.set(&main, "function main(): void {}");
    baseline.set(
        root.join("package.tn.json"),
        r#"{"name":"app","version":"1.0.0"}"#,
    );
    baseline.set(root.join("build.tn"), "import std.build; export function build(write b: build.Context) { let t = b.executable(\"app\", b.source(\"src/main.tn\")); t.namespace_path(\"empty_namespace\", \"empty\"); t.scope_path(\"assets\", \"empty\"); }");
    let mut directory_metadata = Overlay::new();
    directory_metadata.add_directory(&namespace);
    baseline.merge(&directory_metadata);
    let snapshot = pkg::fs::Snapshot::with_directories(
        baseline
            .iter()
            .map(|(path, text)| (path.to_path_buf(), text.as_bytes().to_vec())),
        baseline.directories().map(std::path::Path::to_path_buf),
    );
    assert!(snapshot.is_dir(&namespace));
    assert!(snapshot.read_dir(&namespace).unwrap().is_empty());
    assert!(!snapshot.is_dir(&missing));
    assert!(snapshot.read_dir(&missing).is_err());
    let project = Project::new_snapshot(&main, AnalysisOptions::default());
    let present = project.analyze_frontend(&baseline);
    assert!(!present.has_errors(), "{:?}", present.diagnostics);
    assert!(baseline.remove_directory(&namespace));
    let removed = project.analyze_frontend(&baseline);
    assert!(
        removed.diagnostics.iter().any(|d| d.code == "E4435"),
        "{:?}",
        removed.diagnostics
    );
    baseline.add_directory(&namespace);
    let restored = project.analyze_frontend(&baseline);
    assert!(!restored.has_errors(), "{:?}", restored.diagnostics);
    assert!(!root.exists());
}

#[test]
fn directory_catalogue_preserves_file_overlay_behavior_and_package_digest() {
    use pkg::fs::FileSystem;
    let scratch = Scratch::new("remote-directory-catalogue");
    let root = scratch.path().join("app");
    let namespace = root.join("empty/deep");
    let mut files = Overlay::new();
    files.add_directory(namespace.join("../deep"));
    files.add_directory(&namespace);
    assert_eq!(files.directories().count(), 1);
    assert_eq!(files.len(), 0);
    assert!(files.is_empty());
    assert!(!files.contains(&namespace));
    assert_eq!(files.iter().count(), 0);
    files.set(
        root.join("package.tn.json"),
        r#"{"name":"app","version":"1.0.0"}"#,
    );
    let with_directories = pkg::fs::Snapshot::with_directories(
        files
            .iter()
            .map(|(path, text)| (path.to_path_buf(), text.as_bytes().to_vec())),
        files.directories().map(std::path::Path::to_path_buf),
    );
    let inferred_only = pkg::fs::Snapshot::new(
        files
            .iter()
            .map(|(path, text)| (path.to_path_buf(), text.as_bytes().to_vec())),
    );
    assert_eq!(
        pkg::manifest::package_hash_with_fs(&root, &with_directories).unwrap(),
        pkg::manifest::package_hash_with_fs(&root, &inferred_only).unwrap()
    );
    assert!(with_directories.is_dir(&root.join("empty")));
    assert_eq!(
        with_directories
            .read_dir(&root.join("empty"))
            .unwrap()
            .len(),
        1
    );
    assert!(!inferred_only.is_dir(&namespace));
    let root_only = pkg::fs::Snapshot::with_directories(std::iter::empty(), [root.clone()]);
    assert!(root_only.is_dir(&root));
    assert!(!root_only.is_file(&root));
    assert!(root_only.read_dir(&root).unwrap().is_empty());
    assert!(files.remove_directory(&namespace));
    assert!(!files.remove_directory(&namespace));
    assert_eq!(files.len(), 1);
    assert!(files.contains(root.join("package.tn.json")));
}

#[test]
fn synthetic_missing_source_retains_package_ownership_for_rename() {
    let scratch = Scratch::new("synthetic-rename-path-owner");
    let missing = scratch.path().join("untitled_1.tn");
    let resolution = pkg::resolve_synthetic(&missing.to_string_lossy());
    let graph = &resolution.graph;
    assert_eq!(graph.package_for_path(&missing), Some(graph.root()));
    let index = pkg::graph::PackageIndex::from_graph(graph);
    assert_eq!(index.package_for_path(&missing), Some(graph.root()));
    let normalized = analysis::normalize_path(&missing);
    assert_eq!(graph.package_for_path(&normalized), Some(graph.root()));
    assert_eq!(index.package_for_path(&normalized), Some(graph.root()));
    let outside = analysis::normalize_path(
        &scratch
            .path()
            .parent()
            .unwrap()
            .join("outside-synthetic-package.tn"),
    );
    assert_eq!(graph.package_for_path(&outside), None);
    assert_eq!(index.package_for_path(&outside), None);
    assert!(
        !missing.exists(),
        "ownership must not require materializing untitled text"
    );
}

#[test]
fn synthetic_missing_directory_retains_package_ownership_for_rename() {
    let scratch = Scratch::new("synthetic-missing-dir-owner");
    let missing = scratch
        .path()
        .join("not-materialized")
        .join("untitled_1.tn");
    // The server normalizes an untitled backing path before constructing its
    // synthetic package. Neither the file nor its immediate parent exists.
    let normalized = analysis::normalize_path(&missing);
    let resolution = pkg::resolve_synthetic(&normalized.to_string_lossy());
    let graph = &resolution.graph;
    let index = pkg::graph::PackageIndex::from_graph(graph);
    for path in [&missing, &normalized] {
        assert_eq!(graph.package_for_path(path), Some(graph.root()));
        assert_eq!(index.package_for_path(path), Some(graph.root()));
    }
    let outside = analysis::normalize_path(&scratch.path().join("outside.tn"));
    assert_eq!(graph.package_for_path(&outside), None);
    assert_eq!(index.package_for_path(&outside), None);
    assert!(!missing.parent().unwrap().exists());
}
