use analysis::{AnalysisOptions, Overlay, Project};
use span::SourceId;
use test_support::scratch::Scratch;

fn write(path: &std::path::Path, text: &str) {
    std::fs::write(path, text).unwrap();
}

#[test]
fn a_virtual_input_ignores_a_manifest_above_its_path() {
    let scratch = Scratch::new("analysis-virtual-input");
    let source = scratch.path().join("src");
    std::fs::create_dir_all(&source).unwrap();
    write(
        &scratch.path().join("package.tn.json"),
        "{ \"name\": \"pkg\", \"version\": \"0.1.0\", \"semantics\": { \"no_gc\": true } }\n",
    );
    let path = source.join("untitled_1.tn");
    let text = "class Holder { value: i32 }\n\
                function main(): void {\n\
                \x20   let holder = Holder { value: 1 };\n\
                \x20   print(holder.value);\n\
                }\n";
    let mut overlay = Overlay::default();
    overlay.set(&path, text);

    // The ordinary project finds `package.tn.json` and applies `no_gc`, which
    // rejects the class-backed value.
    let regular = Project::new(&path, AnalysisOptions::default())
        .analyze(&overlay)
        .expect("regular analysis");
    assert!(
        regular
            .all_diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code == "E2004"),
        "the manifest above the path applies to an ordinary input: {:?}",
        regular
            .all_diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code.clone())
            .collect::<Vec<_>>()
    );

    // An untitled buffer is its own synthetic package: the manifest above the
    // virtual path must not apply.
    let virtual_project = Project::new_virtual(&path, AnalysisOptions::default())
        .analyze(&overlay)
        .expect("virtual analysis");
    assert!(
        !virtual_project
            .all_diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code == "E2004"),
        "a virtual input ignores the manifest: {:?}",
        virtual_project
            .all_diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code.clone())
            .collect::<Vec<_>>()
    );
    assert!(virtual_project.data().is_some(), "the buffer analyzes");
}

#[test]
fn frontend_reports_a_type_error() {
    let scratch = Scratch::new("analysis-frontend");
    let path = scratch.path().join("main.tn");
    write(
        &path,
        "struct P { x: i32 }\nfunction f(read p: P): i32 { return p.x + true; }\n",
    );
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E0301"),
        "expected E0301, got {:?}",
        frontend
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code.clone())
            .collect::<Vec<_>>()
    );
}

#[test]
fn hover_reports_documentation_and_nominal_type_text() {
    let scratch = Scratch::new("analysis-hover-docs");
    let path = scratch.path().join("main.tn");
    let text = "// A point with an x coordinate.\n\
                struct Point { x: i32 }\n\
                // Adds one to the value.\n\
                // The second line is documentation too.\n\
                function add(read value: i32): i32 { return value + 1; }\n\
                // Fast add.\n\
                @fast_math\n\
                function fast_add(read value: f64): f64 { return value; }\n\
                function main(): void {\n\
                \x20   let p = Point { x: 1 };\n\
                \x20   let q = p;\n\
                \x20   let y = add(q.x);\n\
                \x20   let z = fast_add(1.0);\n\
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

    let add = (text.rfind("add(q.x)").unwrap()) as u32;
    let hover = frontend.hover(src, add).expect("hover on add");
    assert_eq!(
        hover.documentation.as_deref(),
        Some("Adds one to the value.\nThe second line is documentation too.")
    );
    assert!(
        hover
            .declaration
            .as_deref()
            .is_some_and(|line| line.contains("function add")),
        "{hover:?}"
    );

    let fast = text.rfind("fast_add(1.0)").unwrap() as u32;
    let hover = frontend.hover(src, fast).expect("hover on fast_add");
    assert_eq!(
        hover.documentation.as_deref(),
        Some("Fast add."),
        "the attribute line is skipped"
    );

    let point_use = (text.rfind("q = p").unwrap() + "q = ".len()) as u32;
    let hover = frontend.hover(src, point_use).expect("hover on p");
    assert_eq!(
        hover.type_name.as_deref(),
        Some("Point"),
        "the nominal type is named, not its kind: {hover:?}"
    );
    assert_eq!(
        hover.documentation, None,
        "a local has no preceding documentation block"
    );
}

#[test]
fn hover_documentation_stops_at_a_blank_line_or_directive() {
    let scratch = Scratch::new("analysis-hover-docs-boundary");
    let path = scratch.path().join("main.tn");
    let text = "// Detached from the function.\n\
                \n\
                function first(): i32 { return 1; }\n\
                //@ run-pass\n\
                function second(): i32 { return 2; }\n\
                function main(): void { let a = first(); let b = second(); }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&path).expect("source id");
    let first = text.find("first()").unwrap() as u32;
    assert_eq!(
        frontend.hover(src, first).expect("first").documentation,
        None,
        "a blank line ends the block"
    );
    let second = (text.rfind("second()").unwrap()) as u32;
    assert_eq!(
        frontend.hover(src, second).expect("second").documentation,
        None,
        "a directive is not documentation"
    );
}

#[test]
fn hover_documents_block_comments_and_a_type_only_position() {
    let scratch = Scratch::new("analysis-hover-block-docs");
    let path = scratch.path().join("main.tn");
    let text = "/**\n\
                \x20* A point.\n\
                \x20*/\n\
                struct Point { x: i32 }\n\
                /* Creates a point. */\n\
                function make(): Point { return Point { x: 1 }; }\n\
                function main(): void {\n\
                \x20   let p = make();\n\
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

    let point = frontend
        .hover(
            src,
            text.find("struct Point").unwrap() as u32 + "struct ".len() as u32,
        )
        .expect("hover on Point");
    assert_eq!(point.documentation.as_deref(), Some("A point."));

    let make = frontend
        .hover(src, text.find("make()").unwrap() as u32)
        .expect("hover on make");
    assert_eq!(make.documentation.as_deref(), Some("Creates a point."));

    let call_end = (text.rfind("make()").unwrap() + "make(".len()) as u32;
    let call = frontend
        .hover(src, call_end)
        .expect("hover on the call result");
    assert_eq!(call.def, None);
    assert_eq!(call.type_name.as_deref(), Some("Point"), "{call:?}");
    assert_eq!(
        call.documentation.as_deref(),
        Some("A point."),
        "a type-only position documents the nominal type"
    );
}

#[test]
fn queries_find_the_field_declaration_and_its_type() {
    let scratch = Scratch::new("analysis-queries");
    let path = scratch.path().join("main.tn");
    let text = "struct Point { value: i32 }\n\
                function read_value(read p: Point): i32 {\n\
                    let total = p.value;\n\
                    return total;\n\
                }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let data = frontend.data.as_ref().expect("front-end data");
    let src = SourceId(0);

    let point = data
        .defs
        .iter()
        .find(|definition| definition.name.as_ref() == "Point")
        .expect("Point definition");
    let declaration = frontend.declaration_span(point.id).expect("name span");
    assert_eq!(
        &text[declaration.lo.to_usize()..declaration.hi.to_usize()],
        "Point"
    );
    let point_byte = text.find("Point").unwrap() as u32;
    assert_eq!(frontend.def_at(src, point_byte), Some(point.id));
    let hover = frontend.hover(src, point_byte).expect("hover");
    assert_eq!(hover.def, Some(point.id));
    assert!(hover
        .declaration
        .as_deref()
        .unwrap_or("")
        .contains("struct Point"));

    let field_byte = (text.find("p.value").unwrap() + "p.".len()) as u32;
    let field = frontend.def_at(src, field_byte).expect("field at");
    assert_eq!(data.defs.get(field).name.as_ref(), "value");
    let field_ty = frontend.type_at(src, field_byte).expect("field type");
    assert_eq!(data.check.cx.display(field_ty), "i32");

    let parameter = data
        .defs
        .iter()
        .find(|definition| definition.name.as_ref() == "p")
        .expect("parameter");
    let p_byte = text.find("read p").unwrap() as u32 + "read ".len() as u32;
    assert_eq!(frontend.def_at(src, p_byte), Some(parameter.id));
    assert!(!frontend.references(parameter.id).is_empty());

    let total = data
        .defs
        .iter()
        .find(|definition| definition.name.as_ref() == "total")
        .expect("local");
    assert_eq!(frontend.references(total.id).len(), 1);
}

#[test]
fn an_overlay_buffer_wins_over_the_disk_and_the_same_text_is_identical() {
    let scratch = Scratch::new("analysis-overlay");
    let root = scratch.path().join("main.tn");
    let util = scratch.path().join("util.tn");
    write(
        &root,
        "import util.value;\nfunction main(): void { let x = value(); }\n",
    );
    write(&util, "export function value(): i32 { return 1; }\n");
    let project = Project::new(&root, AnalysisOptions::default());

    let disk = project.analyze_frontend(&Overlay::default());
    assert!(disk.diagnostics.is_empty(), "{:?}", disk.diagnostics);

    let mut same = Overlay::default();
    same.set(&util, "export function value(): i32 { return 1; }\n");
    let same_result = project.analyze_frontend(&same);
    assert!(
        same_result.diagnostics.is_empty(),
        "same text must behave like disk: {:?}",
        same_result.diagnostics
    );

    let mut broken = Overlay::default();
    broken.set(&util, "export function value(): i32 { return missing; }\n");
    let broken_result = project.analyze_frontend(&broken);
    assert!(
        broken_result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E0201"),
        "expected E0201 from the overlay, got {:?}",
        broken_result
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code.clone())
            .collect::<Vec<_>>()
    );
}

#[test]
fn semantic_analysis_reports_a_use_after_move() {
    let scratch = Scratch::new("analysis-semantic");
    let path = scratch.path().join("main.tn");
    write(
        &path,
        "import core.ops;\n\
         struct H { v: i32 }\n\
         H implements ops.Drop { function drop(read self): void { } }\n\
         function take(move h: H): i32 { return h.v; }\n\
         function main(): void {\n\
             let h = H(1);\n\
             let a = take(move h);\n\
             let b = take(move h);\n\
             print(a);\n\
             print(b);\n\
         }\n",
    );
    let project = Project::new(&path, AnalysisOptions::default());
    let semantic = project.analyze(&Overlay::default()).expect("analysis");
    let all = semantic.all_diagnostics();
    assert!(
        all.iter()
            .any(|diagnostic| diagnostic.code.starts_with("E08")),
        "expected a move error, got {:?} (frontend {:?}, semantic {:?})",
        all.iter()
            .map(|diagnostic| diagnostic.code.clone())
            .collect::<Vec<_>>(),
        semantic
            .frontend
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code.clone())
            .collect::<Vec<_>>(),
        semantic
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code.clone())
            .collect::<Vec<_>>()
    );
}

#[test]
fn a_clean_program_analyzes_without_panicking() {
    let scratch = Scratch::new("analysis-clean");
    let path = scratch.path().join("main.tn");
    write(
        &path,
        "struct P { x: i32 }\nfunction main(): void { let p = P(1); print(p.x); }\n",
    );
    let project = Project::new(&path, AnalysisOptions::default());
    let semantic = project.analyze(&Overlay::default()).expect("analysis");
    assert!(
        semantic.all_diagnostics().is_empty(),
        "{:?}",
        semantic.all_diagnostics()
    );
    assert!(semantic.hir.is_some());
    assert!(semantic.mir.is_some());
}

#[test]
fn a_package_manifest_and_its_modules_are_analyzed() {
    let scratch = Scratch::new("analysis-package");
    let package = scratch.path().join("demo");
    std::fs::create_dir_all(package.join("src")).unwrap();
    write(
        &package.join("package.tn.json"),
        "{ \"name\": \"demo\", \"version\": \"0.1.0\" }\n",
    );
    write(
        &package.join("src/main.tn"),
        "import util.value;\nfunction main(): void { let x = value(); print(x); }\n",
    );
    write(
        &package.join("src/util.tn"),
        "export function value(): i32 { return 1; }\n",
    );
    let project = Project::new(package.join("src/main.tn"), AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    assert!(frontend.data.is_some());

    let mut broken = Overlay::default();
    broken.set(
        package.join("src/util.tn"),
        "export function value(): i32 { return missing; }\n",
    );
    let broken = project.analyze_frontend(&broken);
    assert!(
        broken
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E0201"),
        "{:?}",
        broken
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code.clone())
            .collect::<Vec<_>>()
    );
}

#[test]
fn an_integrated_c_import_generates_its_namespace() {
    let scratch = Scratch::new("analysis-cimport");
    let package = scratch.path().join("app");
    std::fs::create_dir_all(package.join("src")).unwrap();
    write(
        &package.join("package.tn.json"),
        "{ \"name\": \"app\", \"version\": \"0.1.0\" }\n",
    );
    write(&package.join("mathx.h"), "int add(int a, int b);\n");
    write(
        &package.join("src/main.tn"),
        "import c \"mathx.h\" as mathx;\nfunction main(): void { let x: i32 = mathx.add(1, 2); }\n",
    );
    let project = Project::new(package.join("src/main.tn"), AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend
            .diagnostics
            .iter()
            .map(|diagnostic| (diagnostic.code.clone(), diagnostic.message.clone()))
            .collect::<Vec<_>>()
    );
    assert!(frontend.data.is_some());
}

#[test]
fn source_id_resolves_the_root_and_a_discovered_module() {
    let scratch = Scratch::new("analysis-source-id");
    let root = scratch.path().join("main.tn");
    let util = scratch.path().join("util.tn");
    write(
        &root,
        "import util.value;\nfunction main(): void { let x = value(); }\n",
    );
    write(&util, "export function value(): i32 { return 1; }\n");
    let project = Project::new(&root, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let root_id = frontend.source_id(&root).expect("root source id");
    let util_id = frontend.source_id(&util).expect("module source id");
    assert_ne!(root_id, util_id);
    assert!(frontend.sources.file(util_id).name().ends_with("util.tn"));
    let folded = scratch.path().join("nested").join("..").join("main.tn");
    assert_eq!(frontend.source_id(&folded), Some(root_id));
}

#[test]
fn an_explicit_import_alias_marks_its_uses() {
    let scratch = Scratch::new("analysis-alias");
    let root = scratch.path().join("main.tn");
    let lib = scratch.path().join("lib.tn");
    write(
        &root,
        "import lib.Name as Alias;\n\
         import lib.Name2;\n\
         function main(): void {\n\
             let a = Alias { x: 1 };\n\
             let b = Name2 { y: 2 };\n\
         }\n",
    );
    write(
        &lib,
        "export struct Name { x: i32 }\nexport struct Name2 { y: i32 }\n",
    );
    let project = Project::new(&root, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let data = frontend.data.as_ref().expect("front-end data");
    let find = |name: &str| {
        data.defs
            .iter()
            .find(|def| def.name.as_ref() == name && def.kind == analysis::DefKind::Struct)
            .unwrap_or_else(|| panic!("definition `{name}`"))
            .id
    };
    let text_of = |span: analysis::Span| {
        let file = frontend.sources.file(span.src);
        &file.text()[span.lo.to_usize()..span.hi.to_usize()]
    };

    let name = find("Name");
    let alias_uses: Vec<bool> = frontend
        .references(name)
        .iter()
        .filter(|site| text_of(site.span) == "Alias")
        .map(|site| site.via_alias)
        .collect();
    assert!(!alias_uses.is_empty(), "the struct literal names the alias");
    assert!(
        alias_uses.iter().all(|via_alias| *via_alias),
        "{alias_uses:?}"
    );

    let name2 = find("Name2");
    let plain_uses: Vec<bool> = frontend
        .references(name2)
        .iter()
        .filter(|site| text_of(site.span) == "Name2")
        .map(|site| site.via_alias)
        .collect();
    assert!(!plain_uses.is_empty(), "the struct literal names Name2");
    assert!(
        plain_uses.iter().all(|via_alias| !*via_alias),
        "{plain_uses:?}"
    );
}

#[test]
fn hover_reports_a_parameter_and_local_type_without_a_builtin_declaration() {
    let scratch = Scratch::new("analysis-hover-parameter");
    let path = scratch.path().join("main.tn");
    let text = "// User documentation.\n\
                function twice(\n\
                \x20   value: i32,\n\
                ): i32 {\n\
                \x20   return value * 2;\n\
                }\n\
                function main(): void {\n\
                \x20   let n = twice(1);\n\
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
    let src = frontend.source_id(&path).expect("source id");

    let parameter = text.find("value: i32").unwrap() as u32;
    let hover = frontend.hover(src, parameter).expect("parameter hover");
    assert_eq!(hover.type_name.as_deref(), Some("i32"), "{hover:?}");
    assert!(
        hover
            .declaration
            .as_deref()
            .is_some_and(|line| line.trim_start().starts_with("value: i32")),
        "{hover:?}"
    );

    let local = text.find("n = twice").unwrap() as u32;
    let hover = frontend.hover(src, local).expect("local hover");
    assert_eq!(hover.type_name.as_deref(), Some("i32"), "{hover:?}");
    assert!(
        hover
            .declaration
            .as_deref()
            .is_some_and(|line| line.contains("let n = twice(1)")),
        "{hover:?}"
    );

    let print = text.find("print(n)").unwrap() as u32;
    let hover = frontend.hover(src, print).expect("print hover");
    assert!(
        hover
            .type_name
            .as_deref()
            .is_some_and(|ty| ty.contains("function")),
        "{hover:?}"
    );
    assert!(
        !hover
            .declaration
            .as_deref()
            .is_some_and(|line| line.contains("User documentation")),
        "a builtin must not report the user's first line: {hover:?}"
    );
    assert!(
        hover
            .documentation
            .as_deref()
            .is_some_and(|text| !text.contains("User documentation")),
        "a builtin must not report the user's first line as documentation: {hover:?}"
    );
}
