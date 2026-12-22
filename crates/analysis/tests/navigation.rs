//! Navigation queries: implementations, type hierarchy, selection ranges,
//! document links and synthetic standard-library documents (Phase 56 rev 33).

use analysis::{AnalysisOptions, Frontend, LinkTarget, Overlay, Project, SymbolKind};
use test_support::scratch::Scratch;

fn write(path: &std::path::Path, text: &str) {
    std::fs::write(path, text).unwrap();
}

fn at(frontend: &Frontend, path: &std::path::Path, needle: &str, nth: usize) -> u32 {
    let src = frontend.source_id(path).expect("source id");
    let text = frontend.sources.file(src).text();
    let mut offset = 0;
    let mut found = 0;
    while let Some(index) = text[offset..].find(needle) {
        if found == nth {
            return (offset + index) as u32;
        }
        found += 1;
        offset += index + 1;
    }
    panic!("`{needle}` occurrence {nth} not found");
}

fn frontend(tag: &str, text: &str) -> (Scratch, std::path::PathBuf, Frontend) {
    let scratch = Scratch::new(tag);
    let path = scratch.path().join("main.tn");
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    (scratch, path, frontend)
}

fn text_at(frontend: &Frontend, span: analysis::Span) -> String {
    let file = frontend.sources.file(span.src);
    file.text()[span.lo.to_usize()..span.hi.to_usize()].to_string()
}

#[test]
fn implementations_follow_interfaces_methods_and_class_subtypes() {
    let text = "interface Shape {\n\
                \x20   function area(read self): i32;\n\
                }\n\
                struct Circle { radius: i32 }\n\
                Circle implements Shape {\n\
                \x20   function area(read self): i32 { return self.radius; }\n\
                }\n\
                struct Square { side: i32 }\n\
                Square implements Shape {\n\
                \x20   function area(read self): i32 { return self.side * self.side; }\n\
                }\n\
                class Base {\n\
                \x20   virtual function name(read self): i32 { return 1; }\n\
                }\n\
                class Derived extends Base {\n\
                \x20   override function name(read self): i32 { return 2; }\n\
                }\n\
                function main(): void { let s = Circle { radius: 2 }; }\n";
    let (_scratch, path, frontend) = frontend("navigation-implementations", text);
    let src = frontend.source_id(&path).expect("source id");

    let shape = frontend
        .def_at(src, at(&frontend, &path, "Shape", 0))
        .expect("Shape definition");
    let implementers: Vec<String> = frontend
        .implementation_spans(shape)
        .into_iter()
        .map(|span| text_at(&frontend, span))
        .collect();
    assert_eq!(implementers, vec!["Circle", "Square"], "{implementers:?}");

    let area = frontend
        .def_at(src, at(&frontend, &path, "area", 0))
        .expect("area contract");
    let area_implementations: Vec<String> = frontend
        .implementation_spans(area)
        .into_iter()
        .map(|span| text_at(&frontend, span))
        .collect();
    assert_eq!(
        area_implementations,
        vec!["area", "area"],
        "{area_implementations:?}"
    );

    let base = frontend
        .def_at(src, at(&frontend, &path, "Base", 0))
        .expect("Base definition");
    assert_eq!(
        frontend
            .implementation_spans(base)
            .into_iter()
            .map(|span| text_at(&frontend, span))
            .collect::<Vec<_>>(),
        vec!["Derived"]
    );

    let name = frontend
        .def_at(src, at(&frontend, &path, "name", 0))
        .expect("Base.name");
    assert_eq!(
        frontend
            .implementation_spans(name)
            .into_iter()
            .map(|span| text_at(&frontend, span))
            .collect::<Vec<_>>(),
        vec!["name"]
    );
}

#[test]
fn the_type_hierarchy_reports_supertypes_and_subtypes() {
    let text = "interface Shape { function area(read self): i32; }\n\
                interface Round extends Shape { }\n\
                struct Circle { radius: i32 }\n\
                Circle implements Round {\n\
                \x20   function area(read self): i32 { return self.radius; }\n\
                }\n\
                class Base { }\n\
                class Derived extends Base { }\n\
                function main(): void { }\n";
    let (_scratch, path, frontend) = frontend("navigation-type-hierarchy", text);
    let src = frontend.source_id(&path).expect("source id");

    let circle = frontend
        .prepare_type_hierarchy(src, at(&frontend, &path, "Circle", 0))
        .expect("Circle hierarchy item");
    assert_eq!(circle.name, "Circle");
    assert_eq!(circle.kind, SymbolKind::Struct);
    assert_eq!(circle.data, circle.definition.0.to_string());

    let supertypes: Vec<String> = frontend
        .type_hierarchy_supertypes(circle.definition)
        .into_iter()
        .map(|entry| entry.name)
        .collect();
    assert_eq!(supertypes, vec!["Round"], "{supertypes:?}");

    let round = frontend
        .prepare_type_hierarchy(src, at(&frontend, &path, "Round", 0))
        .expect("Round hierarchy item");
    assert_eq!(
        frontend
            .type_hierarchy_supertypes(round.definition)
            .into_iter()
            .map(|entry| entry.name)
            .collect::<Vec<_>>(),
        vec!["Shape"]
    );
    let mut subtypes: Vec<String> = frontend
        .type_hierarchy_subtypes(round.definition)
        .into_iter()
        .map(|entry| entry.name)
        .collect();
    subtypes.sort();
    assert_eq!(subtypes, vec!["Circle"], "{subtypes:?}");

    let base = frontend
        .prepare_type_hierarchy(src, at(&frontend, &path, "Base", 0))
        .expect("Base hierarchy item");
    assert_eq!(base.kind, SymbolKind::Class);
    assert_eq!(
        frontend
            .type_hierarchy_subtypes(base.definition)
            .into_iter()
            .map(|entry| entry.name)
            .collect::<Vec<_>>(),
        vec!["Derived"]
    );
    assert!(frontend
        .prepare_type_hierarchy(src, at(&frontend, &path, "main", 0))
        .is_none());
}

#[test]
fn selection_ranges_nest_from_the_word_to_the_file() {
    let text = "function main(): void {\n\
                \x20   let value = 1;\n\
                \x20   print(value);\n\
                }\n";
    let (_scratch, path, frontend) = frontend("navigation-selection", text);
    let src = frontend.source_id(&path).expect("source id");
    let byte = at(&frontend, &path, "value", 0);
    let ranges = frontend.selection_ranges(src, byte);
    assert!(
        ranges.len() >= 4,
        "{ranges:?} items={:?}",
        frontend.data.as_ref().map(|data| data.flat_ast.items.len())
    );
    assert_eq!(text_at(&frontend, ranges[0]), "value");
    assert_eq!(
        ranges.last().map(|span| span.len()),
        Some(text.len() as u32)
    );
    for pair in ranges.windows(2) {
        assert!(
            pair[1].lo.0 <= pair[0].lo.0 && pair[0].hi.0 <= pair[1].hi.0,
            "{pair:?}"
        );
        assert!(pair[0].len() <= pair[1].len(), "{pair:?}");
    }
}

#[test]
fn document_links_resolve_c_headers_modules_and_the_stdlib() {
    let scratch = Scratch::new("navigation-links");
    let package = scratch.path().join("app");
    std::fs::create_dir_all(package.join("src")).unwrap();
    write(
        &package.join("package.tn.json"),
        "{ \"name\": \"app\", \"version\": \"0.1.0\" }\n",
    );
    let header = package.join("c/helper.h");
    std::fs::create_dir_all(header.parent().unwrap()).unwrap();
    write(&header, "#define HELPER 1\n");
    let path = package.join("src/main.tn");
    let text = "import c \"c/helper.h\" as h;\n\
                import alloc.array;\n\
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
    let links = frontend.document_links(src);
    assert_eq!(links.len(), 2, "{links:?}");
    assert_eq!(text_at(&frontend, links[0].span), "c/helper.h");
    assert_eq!(
        links[0].target,
        Some(LinkTarget::File(header.clone())),
        "{links:?}"
    );
    assert_eq!(text_at(&frontend, links[1].span), "alloc.array");
    assert_eq!(
        links[1].target,
        Some(LinkTarget::Virtual(
            "typednative-stdlib:/alloc.array".to_string()
        )),
        "{links:?}"
    );
}

#[test]
fn a_stdlib_module_is_a_synthetic_document() {
    let text = "import alloc.array;\n\
                import alloc.array.Array;\n\
                function main(): void {\n\
                \x20   let a: Array<i32> = Array<i32>.new();\n\
                }\n";
    let (_scratch, path, frontend) = frontend("navigation-stdlib", text);
    let source = frontend
        .stdlib_source("typednative-stdlib:/alloc.array")
        .expect("embedded alloc.array source");
    assert!(source.contains("struct Array"), "{}", &source[..200]);

    let src = frontend.source_id(&path).expect("source id");
    let definition = frontend
        .def_at(src, at(&frontend, &path, "Array", 1))
        .expect("Array definition");
    let span = frontend.declaration_span(definition).expect("declaration");
    let file = frontend.sources.file(span.src);
    assert_eq!(file.name(), "<stdlib:alloc.array>");
    assert!(frontend
        .stdlib_source("typednative-stdlib:/core.cmp")
        .is_some_and(|text| text.contains("Equatable")));
    assert!(frontend.stdlib_source("file:///tmp/main.tn").is_none());
}
