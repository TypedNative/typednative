//! The persistent parse cache (Phase 56 rev 60): one analysis parses each
//! source, later analyses reuse it, and a changed file is the only miss.
//!
//! The type checker still runs over the whole crate; this cache covers the
//! parse stage, which is the per-file stage of the front end.

use analysis::{AnalysisOptions, Overlay, Project};
use test_support::scratch::Scratch;

fn write(path: &std::path::Path, text: &str) {
    std::fs::write(path, text).unwrap();
}

#[test]
fn a_second_analysis_hits_the_parse_cache_and_a_changed_file_misses_once() {
    let scratch = Scratch::new("analysis-parse-cache");
    let root = scratch.path().join("demo");
    std::fs::create_dir_all(root.join("src")).unwrap();
    write(
        &root.join("package.tn.json"),
        "{\"name\":\"demo\",\"version\":\"0.1.0\"}\n",
    );
    write(
        &root.join("src/main.tn"),
        "import lib.Thing;\nfunction main(): void { let x = Thing { n: 1 }; }\n",
    );
    let lib = root.join("src/lib.tn");
    write(&lib, "export struct Thing { n: i32 }\n");

    let project = Project::new(root.join("src/main.tn"), AnalysisOptions::default());
    let first = project.analyze_frontend(&Overlay::default());
    assert!(
        first.data.is_some(),
        "the first analysis is coherent: {:?}",
        first.diagnostics
    );
    let first_stats = project.parse_cache_stats();
    assert!(
        first_stats.misses >= 2,
        "the root and the imported module are parsed: {first_stats:?}"
    );
    assert!(first_stats.entries >= 2, "{first_stats:?}");

    let second = project.analyze_frontend(&Overlay::default());
    assert!(second.data.is_some(), "{:?}", second.diagnostics);
    let second_stats = project.parse_cache_stats();
    assert_eq!(
        second_stats.misses, first_stats.misses,
        "an unchanged analysis parses nothing: {second_stats:?}"
    );
    assert!(
        second_stats.hits > first_stats.hits,
        "the second analysis reuses the parsed modules: {second_stats:?}"
    );

    // Only the changed module is a miss; the root and the standard library
    // stay cached.
    write(
        &lib,
        "export struct Thing { n: i32 }\nexport function added(): i32 { return 7; }\n",
    );
    let third = project.analyze_frontend(&Overlay::default());
    assert!(third.data.is_some(), "{:?}", third.diagnostics);
    let third_stats = project.parse_cache_stats();
    assert_eq!(
        third_stats.misses,
        second_stats.misses + 1,
        "only the edited file is reparsed: {third_stats:?}"
    );
    assert!(
        third
            .workspace_symbols("added")
            .iter()
            .any(|symbol| symbol.name == "added"),
        "the reparse is visible to the queries"
    );
    assert!(third.source_id(&lib).is_some());

    // An overlay is a different content key. Removing it returns to the disk
    // text, whose entry is still cached: no reparse.
    let mut overlay = Overlay::new();
    overlay.set(
        root.join("src/main.tn"),
        "import lib.Thing;\nfunction main(): void { let x = Thing { n: 2 }; }\n",
    );
    let overlayed = project.analyze_frontend(&overlay);
    assert!(overlayed.data.is_some(), "{:?}", overlayed.diagnostics);
    let overlay_stats = project.parse_cache_stats();
    assert_eq!(
        overlay_stats.misses,
        third_stats.misses + 1,
        "the overlaid root is reparsed: {overlay_stats:?}"
    );
    let restored = project.analyze_frontend(&Overlay::default());
    assert!(restored.data.is_some(), "{:?}", restored.diagnostics);
    let restored_stats = project.parse_cache_stats();
    assert_eq!(
        restored_stats.misses, overlay_stats.misses,
        "the disk text is still in the cache: {restored_stats:?}"
    );
}

#[test]
fn a_second_analysis_hits_the_type_cache_and_a_changed_file_misses_once() {
    let scratch = Scratch::new("analysis-type-cache");
    let root = scratch.path().join("demo");
    std::fs::create_dir_all(root.join("src")).unwrap();
    write(
        &root.join("package.tn.json"),
        "{\"name\":\"demo\",\"version\":\"0.1.0\"}\n",
    );
    let lib = root.join("src/lib.tn");
    write(&lib, "export struct Thing { n: i32 }\n");
    write(
        &root.join("src/main.tn"),
        "import lib.Thing;\nfunction main(): void { let x = Thing { n: 1 }; }\n",
    );
    let project = Project::new(root.join("src/main.tn"), AnalysisOptions::default());
    let first = project.analyze_frontend(&Overlay::default());
    assert!(first.data.is_some(), "{:?}", first.diagnostics);
    let first_stats = project.type_cache_stats();
    assert_eq!(first_stats.misses, 1, "{first_stats:?}");
    assert_eq!(first_stats.entries, 1, "{first_stats:?}");

    let second = project.analyze_frontend(&Overlay::default());
    assert!(second.data.is_some(), "{:?}", second.diagnostics);
    let second_stats = project.type_cache_stats();
    assert_eq!(second_stats.misses, first_stats.misses, "{second_stats:?}");
    assert_eq!(second_stats.hits, 1, "{second_stats:?}");

    // A changed module changes the compilation fingerprint; reverting it can
    // hit the retained older entry without a new type check.
    write(
        &lib,
        "export struct Thing { n: i32 }\nexport function added(): i32 { return 7; }\n",
    );
    let third = project.analyze_frontend(&Overlay::default());
    assert!(third.data.is_some(), "{:?}", third.diagnostics);
    let third_stats = project.type_cache_stats();
    assert_eq!(
        third_stats.misses,
        second_stats.misses + 1,
        "{third_stats:?}"
    );
    assert!(
        third
            .workspace_symbols("added")
            .iter()
            .any(|symbol| symbol.name == "added"),
        "the changed module is checked"
    );
    write(&lib, "export struct Thing { n: i32 }\n");
    let reverted = project.analyze_frontend(&Overlay::default());
    assert!(reverted.data.is_some(), "{:?}", reverted.diagnostics);
    let reverted_stats = project.type_cache_stats();
    assert_eq!(
        reverted_stats.misses, third_stats.misses,
        "the reverted source hits the retained entry: {reverted_stats:?}"
    );
    assert!(
        reverted.workspace_symbols("added").is_empty(),
        "the reverted compilation no longer has the symbol"
    );
}

#[test]
fn a_body_only_edit_reuses_the_unchanged_modules_type_result() {
    let scratch = Scratch::new("analysis-incremental-type");
    let root = scratch.path().join("demo");
    std::fs::create_dir_all(root.join("src")).unwrap();
    write(
        &root.join("package.tn.json"),
        "{\"name\":\"demo\",\"version\":\"0.1.0\"}\n",
    );
    let lib = root.join("src/lib.tn");
    write(
        &lib,
        "export struct Thing { n: i32 }\n\
         export struct Pair<T> { value: T }\n\
         export function value(): i32 { return 1; }\n\
         @deprecated(\"use value\")\n\
         export function old(): i32 { return 0; }\n",
    );
    let main = root.join("src/main.tn");
    write(
        &main,
        "import lib.Thing;\n\
         import lib.Pair;\n\
         import lib.value;\n\
         import lib.old;\n\
         function main(): void {\n\
             let x = Thing { n: value() };\n\
             let p = Pair { value: x.n };\n\
             print(p.value + old());\n\
         }\n",
    );

    let project = Project::new(main.clone(), AnalysisOptions::default());
    let first = project.analyze_frontend(&Overlay::default());
    assert!(first.data.is_some(), "{:?}", first.diagnostics);
    assert!(
        first
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "W3202"),
        "the deprecated use is reported: {:?}",
        first.diagnostics
    );
    let first_stats = project.type_cache_stats();
    assert_eq!(first_stats.incremental, 0, "{first_stats:?}");

    // The second identical analysis is the exact compilation entry.
    let second = project.analyze_frontend(&Overlay::default());
    assert!(second.data.is_some(), "{:?}", second.diagnostics);
    let second_stats = project.type_cache_stats();
    assert_eq!(second_stats.hits, 1, "{second_stats:?}");

    // Only `value`'s body changes; its declarations are identical, so the
    // unchanged modules are reused instead of checked again. The edit does not
    // add or remove a local binding: locals carry crate-global `DefId`s, so a
    // body that changes their count falls back to the full check.
    write(
        &lib,
        "export struct Thing { n: i32 }\n\
         export struct Pair<T> { value: T }\n\
         export function value(): i32 { return 2; }\n\
         @deprecated(\"use value\")\n\
         export function old(): i32 { return 0; }\n",
    );
    let edited = project.analyze_frontend(&Overlay::default());
    assert!(edited.data.is_some(), "{:?}", edited.diagnostics);
    let edited_stats = project.type_cache_stats();
    assert_eq!(
        edited_stats.incremental, 1,
        "the body-only edit reuses the unchanged module: {edited_stats:?}"
    );
    assert!(
        edited
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "W3202"),
        "the unchanged module's warning survives: {:?}",
        edited.diagnostics
    );

    // A fresh full analysis of the same text reports the same diagnostics.
    let fresh = Project::new(main.clone(), AnalysisOptions::default());
    let reference = fresh.analyze_frontend(&Overlay::default());
    assert!(reference.data.is_some(), "{:?}", reference.diagnostics);
    let shape = |diagnostics: &[analysis::Diagnostic]| {
        type Shape = Vec<(String, String, Option<(u32, u32, u32)>)>;
        let mut shape: Shape = diagnostics
            .iter()
            .map(|diagnostic| {
                (
                    diagnostic.code.clone(),
                    diagnostic.message.clone(),
                    diagnostic
                        .labels
                        .first()
                        .map(|label| (label.span.src.0, label.span.lo.0, label.span.hi.0)),
                )
            })
            .collect();
        shape.sort();
        shape
    };
    assert_eq!(
        shape(&edited.diagnostics),
        shape(&reference.diagnostics),
        "the incremental run reports the full analysis's diagnostics"
    );

    // The merged front end lowers: the reused maps cover the unchanged module
    // and the fresh maps cover the edited one.
    match project.analyze(&Overlay::default()) {
        Ok(semantic) => assert!(
            semantic.mir.is_some(),
            "the incremental front end lowers to MIR"
        ),
        Err(panic) => panic!("the incremental analysis panicked: {}", panic.message),
    }

    // A body that adds a local changes the crate-wide `DefId` sequence, so it
    // is not reused: the full check runs and the result still matches a fresh
    // analysis.
    write(
        &lib,
        "export struct Thing { n: i32 }\n\
         export struct Pair<T> { value: T }\n\
         export function value(): i32 {\n    let two = 2;\n    return two;\n}\n\
         @deprecated(\"use value\")\n\
         export function old(): i32 { return 0; }\n",
    );
    let local = project.analyze_frontend(&Overlay::default());
    assert!(local.data.is_some(), "{:?}", local.diagnostics);
    assert_eq!(
        project.type_cache_stats().incremental,
        1,
        "a body that changes the local DefIds falls back to the full check"
    );
    let fresh_local = Project::new(main.clone(), AnalysisOptions::default());
    let fresh_local = fresh_local.analyze_frontend(&Overlay::default());
    assert_eq!(
        shape(&local.diagnostics),
        shape(&fresh_local.diagnostics),
        "the fallback reports the full analysis's diagnostics"
    );

    // A declaration edit (the function is renamed) is not a body-only edit;
    // the full check runs and the incremental counter does not rise.
    write(
        &lib,
        "export struct Thing { n: i32 }\n\
         export struct Pair<T> { value: T }\n\
         export function renamed(): i32 { return 2; }\n\
         @deprecated(\"use value\")\n\
         export function old(): i32 { return 0; }\n",
    );
    let renamed = project.analyze_frontend(&Overlay::default());
    assert!(renamed.data.is_none(), "the import is unresolved");
    assert_eq!(
        project.type_cache_stats().incremental,
        1,
        "a declaration change does not reuse bodies"
    );
}

#[test]
fn incremental_reuse_covers_the_synthetic_prelude() {
    let scratch = Scratch::new("analysis-incremental-prelude");
    let root = scratch.path().join("demo");
    std::fs::create_dir_all(root.join("src")).unwrap();
    write(
        &root.join("package.tn.json"),
        "{\"name\":\"demo\",\"version\":\"0.1.0\"}\n",
    );
    let lib = root.join("src/lib.tn");
    write(&lib, "export function value(): i32 { return 1; }\n");
    let main = root.join("src/main.tn");
    write(
        &main,
        "import lib.value;\n\
         function main(): void {\n\
             let ok: Result<i32, i32> = Ok(value());\n\
             let mapped = ok.map_error((move e) => { return e + 1; });\n\
             match (mapped) { Ok(v) => { print(v); }, Err(e) => { print(e); } }\n\
         }\n",
    );

    let project = Project::new(main.clone(), AnalysisOptions::default());
    let first = project.analyze_frontend(&Overlay::default());
    assert!(first.data.is_some(), "{:?}", first.diagnostics);

    write(&lib, "export function value(): i32 { return 2; }\n");
    let edited = project.analyze_frontend(&Overlay::default());
    assert!(edited.data.is_some(), "{:?}", edited.diagnostics);
    assert_eq!(
        project.type_cache_stats().incremental,
        1,
        "the body-only edit reuses the unchanged main"
    );

    match project.analyze(&Overlay::default()) {
        Ok(semantic) => assert!(
            semantic.mir.is_some(),
            "the synthetic `Result.map_error` body is checked on the new node ids"
        ),
        Err(panic) => panic!("the incremental analysis panicked: {}", panic.message),
    }
}

#[test]
fn a_type_cache_hit_survives_a_dependency_package() {
    let scratch = Scratch::new("analysis-type-cache-dep");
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
    let dependency = app.join("dep/thing.tn");
    write(&dependency, "export struct Thing { n: i32 }\n");
    let main = app.join("main.tn");
    write(
        &main,
        "import dep.thing.Thing;\nfunction main(): void { let x = Thing { n: 1 }; }\n",
    );
    let project = Project::new(&main, AnalysisOptions::default());
    let first = project.analyze_frontend(&Overlay::default());
    assert!(first.data.is_some(), "{:?}", first.diagnostics);
    let first_stats = project.type_cache_stats();
    assert_eq!(first_stats.misses, 1, "{first_stats:?}");

    let second = project.analyze_frontend(&Overlay::default());
    assert!(second.data.is_some(), "{:?}", second.diagnostics);
    let second_stats = project.type_cache_stats();
    assert_eq!(second_stats.misses, first_stats.misses, "{second_stats:?}");
    assert_eq!(second_stats.hits, 1, "{second_stats:?}");

    write(
        &dependency,
        "export struct Thing { n: i32 }\nexport function added(): i32 { return 7; }\n",
    );
    let third = project.analyze_frontend(&Overlay::default());
    assert!(third.data.is_some(), "{:?}", third.diagnostics);
    let third_stats = project.type_cache_stats();
    assert_eq!(
        third_stats.misses,
        second_stats.misses + 1,
        "{third_stats:?}"
    );
}

#[test]
fn a_source_that_left_the_compilation_is_not_a_query_source() {
    let scratch = Scratch::new("analysis-parse-cache-stale");
    let root = scratch.path().join("demo");
    std::fs::create_dir_all(root.join("src")).unwrap();
    write(
        &root.join("package.tn.json"),
        "{\"name\":\"demo\",\"version\":\"0.1.0\"}\n",
    );
    let main = root.join("src/main.tn");
    let helper = root.join("src/helper.tn");
    write(
        &main,
        "import helper.Helper;\nfunction main(): void { let x = Helper { n: 1 }; }\n",
    );
    write(&helper, "export struct Helper { n: i32 }\n");

    let project = Project::new(&main, AnalysisOptions::default());
    let first = project.analyze_frontend(&Overlay::default());
    assert!(first.data.is_some(), "{:?}", first.diagnostics);
    assert!(
        first
            .workspace_symbols("Helper")
            .iter()
            .any(|symbol| symbol.name == "Helper"),
        "the imported module is part of the compilation"
    );

    // Remove the import: the helper source stays in the persistent SourceMap
    // (its cached AST needs the id) but is no longer reachable from this
    // compilation, so the queries do not report it.
    write(&main, "function main(): void { }\n");
    let second = project.analyze_frontend(&Overlay::default());
    assert!(second.data.is_some(), "{:?}", second.diagnostics);
    assert!(
        second.workspace_symbols("Helper").is_empty(),
        "a source that left the graph is not a workspace symbol"
    );
    assert_eq!(
        second.source_id(&helper),
        None,
        "a stale source is not addressable by a query"
    );
    assert!(
        second.sources.files().count() > 1,
        "the cached source id is retained for the cache"
    );
}
