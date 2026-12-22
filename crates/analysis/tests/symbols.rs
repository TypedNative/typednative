//! Document-symbol conformance (Phase 56 section 5.11, T56.8.13).

use analysis::{AnalysisOptions, DocumentSymbol, Overlay, Project, SourceId, SymbolKind};
use test_support::scratch::Scratch;

fn write(path: &std::path::Path, text: &str) {
    std::fs::write(path, text).unwrap();
}

fn names(symbols: &[DocumentSymbol]) -> Vec<&str> {
    symbols.iter().map(|symbol| symbol.name.as_str()).collect()
}

fn find<'a>(symbols: &'a [DocumentSymbol], name: &str) -> &'a DocumentSymbol {
    symbols
        .iter()
        .find(|symbol| symbol.name == name)
        .unwrap_or_else(|| panic!("`{name}` is not in {:?}", names(symbols)))
}

#[test]
fn the_outline_is_hierarchical_and_uses_exact_selection_ranges() {
    let scratch = Scratch::new("analysis-symbols");
    let path = scratch.path().join("main.tn");
    let text = "const LIMIT: i32 = 3;\n\
                let counter: i32 = 0;\n\
                type Alias = i32;\n\
                distinct Id = u64;\n\
                struct Point {\n\
                \x20   x: i32,\n\
                \x20   y: i32,\n\
                \x20   function sum(read self): i32 { return self.x + self.y; }\n\
                }\n\
                extension Point {\n\
                \x20   function scaled(read self): i32 { return self.x * 2; }\n\
                }\n\
                class Dog {\n\
                \x20   name: string,\n\
                \x20   function bark(read self): void { }\n\
                }\n\
                interface Animal {\n\
                \x20   function sound(read self): string;\n\
                }\n\
                enum Color { Red, Green }\n\
                function pick = overload { pick_one, pick_two };\n\
                function pick_one(): i32 { return 1; }\n\
                function pick_two(): i32 { return 2; }\n\
                function main(): void { }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&path).expect("source id");
    let symbols = frontend.document_symbols(src);
    let top = names(&symbols);
    for expected in [
        "LIMIT", "counter", "Alias", "Id", "Point", "Dog", "Animal", "Color", "pick", "main",
    ] {
        assert!(top.contains(&expected), "missing `{expected}` in {top:?}");
    }
    assert_eq!(find(&symbols, "LIMIT").kind, SymbolKind::Constant);
    assert_eq!(find(&symbols, "counter").kind, SymbolKind::Variable);
    assert_eq!(find(&symbols, "Alias").kind, SymbolKind::TypeAlias);
    assert_eq!(find(&symbols, "Id").kind, SymbolKind::Distinct);
    assert_eq!(find(&symbols, "pick").kind, SymbolKind::Overload);

    let point = find(&symbols, "Point");
    assert_eq!(point.kind, SymbolKind::Struct);
    assert_eq!(names(&point.children), vec!["x", "y", "sum"]);
    assert_eq!(find(&point.children, "x").kind, SymbolKind::Field);
    assert_eq!(find(&point.children, "sum").kind, SymbolKind::Method);

    let dog = find(&symbols, "Dog");
    assert_eq!(dog.kind, SymbolKind::Class);
    assert_eq!(names(&dog.children), vec!["name", "bark"]);

    let animal = find(&symbols, "Animal");
    assert_eq!(animal.kind, SymbolKind::Interface);
    assert_eq!(names(&animal.children), vec!["sound"]);

    let color = find(&symbols, "Color");
    assert_eq!(color.kind, SymbolKind::Enum);
    assert_eq!(names(&color.children), vec!["Red", "Green"]);
    assert_eq!(find(&color.children, "Red").kind, SymbolKind::EnumMember);

    let extension = symbols
        .iter()
        .find(|symbol| symbol.kind == SymbolKind::Extension)
        .expect("the extension block is a symbol");
    assert_eq!(names(&extension.children), vec!["scaled"]);

    // Selection ranges cover exactly the declared identifier.
    for symbol in &symbols {
        if symbol.kind == SymbolKind::Overload {
            continue;
        }
        assert_eq!(
            &text[symbol.selection.lo.0 as usize..symbol.selection.hi.0 as usize],
            symbol.name,
            "selection of `{}`",
            symbol.name
        );
    }
    for child in point
        .children
        .iter()
        .chain(&dog.children)
        .chain(&animal.children)
    {
        assert_eq!(
            &text[child.selection.lo.0 as usize..child.selection.hi.0 as usize],
            child.name,
            "selection of `{}`",
            child.name
        );
    }
}

#[test]
fn a_discovered_module_reports_its_own_items() {
    let scratch = Scratch::new("analysis-symbols-module");
    let root = scratch.path().join("main.tn");
    let util = scratch.path().join("util.tn");
    write(
        &root,
        "import util.value;\nfunction main(): void { let x = value(); }\n",
    );
    write(
        &util,
        "export struct Pair { left: i32, right: i32 }\nexport function value(): i32 { return 1; }\n",
    );
    let project = Project::new(&root, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let util_src = frontend.source_id(&util).expect("module source id");
    let symbols = frontend.document_symbols(util_src);
    assert_eq!(names(&symbols), vec!["Pair", "value"]);
    assert_eq!(
        names(&find(&symbols, "Pair").children),
        vec!["left", "right"]
    );

    let root_src = frontend.source_id(&root).expect("root source id");
    assert_eq!(names(&frontend.document_symbols(root_src)), vec!["main"]);
    assert!(frontend.document_symbols(SourceId(9999)).is_empty());
}
