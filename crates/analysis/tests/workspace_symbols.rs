//! Workspace-symbol conformance (Phase 56 section 5.19, T56.8.37).

use std::path::Path;

use analysis::{AnalysisOptions, Overlay, Project, SymbolKind};
use test_support::scratch::Scratch;

fn write(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
}

#[test]
fn workspace_symbols_filter_across_modules_and_keep_the_container() {
    let scratch = Scratch::new("analysis-workspace-symbols");
    let package = scratch.path().join("demo");
    std::fs::create_dir_all(package.join("src")).unwrap();
    write(
        &package.join("package.tn.json"),
        "{ \"name\": \"demo\", \"version\": \"0.1.0\" }\n",
    );
    write(
        &package.join("src/util.tn"),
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
    let project = Project::new(&root, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );

    let all = frontend.workspace_symbols("");
    let names: Vec<&str> = all.iter().map(|symbol| symbol.name.as_str()).collect();
    for expected in ["Widget", "make_widget", "Local", "main", "size"] {
        assert!(
            names.contains(&expected),
            "missing `{expected}` in {names:?}"
        );
    }
    assert_eq!(
        all.iter()
            .find(|symbol| symbol.name == "Widget")
            .unwrap()
            .kind,
        SymbolKind::Struct
    );
    let size = all.iter().find(|symbol| symbol.name == "size").unwrap();
    assert_eq!(size.kind, SymbolKind::Field);
    assert_eq!(size.container.as_deref(), Some("Widget"));

    let filtered = frontend.workspace_symbols("wid");
    let filtered_names: Vec<&str> = filtered.iter().map(|symbol| symbol.name.as_str()).collect();
    assert!(filtered_names.contains(&"Widget"), "{filtered_names:?}");
    assert!(
        filtered_names.contains(&"make_widget"),
        "{filtered_names:?}"
    );
    assert!(!filtered_names.contains(&"Local"), "{filtered_names:?}");
    assert!(!filtered_names.contains(&"main"), "{filtered_names:?}");

    // A name only the standard library declares is not a workspace symbol.
    assert!(frontend.workspace_symbols("print").is_empty());
    assert!(frontend.workspace_symbols("zzz-missing").is_empty());
}

#[test]
fn workspace_symbols_rank_exact_prefix_word_and_fuzzy_matches() {
    let scratch = Scratch::new("analysis-workspace-symbols-rank");
    let path = scratch.path().join("main.tn");
    let text = "struct Widget { size: i32 }\n\
                struct MyWidget { size: i32 }\n\
                function make_widget(): Widget { return Widget { size: 1 }; }\n\
                function makeWidget(): Widget { return Widget { size: 2 }; }\n\
                function main(): void { }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );

    // `wid` is a prefix of `Widget`, a camel/snake word run in `MyWidget` and
    // both `make*` functions, and no other declaration matches.
    let names = |query: &str| -> Vec<String> {
        frontend
            .workspace_symbols(query)
            .into_iter()
            .map(|symbol| symbol.name)
            .collect()
    };
    assert_eq!(
        names("wid"),
        vec!["Widget", "MyWidget", "makeWidget", "make_widget"],
        "prefix before word-boundary runs, then the shorter name"
    );

    // `mw` is a camel-case (and snake-case) abbreviation. `MyWidget` has the
    // fewest skipped characters, then `makeWidget`, then `make_widget`.
    assert_eq!(
        names("mw"),
        vec!["MyWidget", "makeWidget", "make_widget"],
        "an abbreviation across word starts"
    );

    // `wgt` only matches as a gap-tolerant subsequence; the shorter name wins
    // when the skipped-character count ties.
    assert_eq!(
        names("wgt"),
        vec!["Widget", "MyWidget", "makeWidget", "make_widget"],
        "subsequence ranking"
    );

    // The query is case-insensitive and an out-of-order or absent character
    // yields no match.
    assert_eq!(names("WID"), names("wid"));
    assert!(names("gwd").is_empty(), "{:?}", names("gwd"));

    // An empty query keeps source order (each struct's field follows it in the
    // file, before the next struct).
    let all = names("");
    assert_eq!(
        &all[..4],
        &["Widget", "size", "MyWidget", "size"],
        "{all:?}"
    );
}
