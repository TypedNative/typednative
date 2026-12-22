//! Completion conformance (Phase 56 section 5.14, T56.8.16-T56.8.18).

use analysis::{AnalysisOptions, CompletionKind, Overlay, Project};
use test_support::scratch::Scratch;

fn write(path: &std::path::Path, text: &str) {
    std::fs::write(path, text).unwrap();
}

fn names(candidates: &[analysis::CompletionCandidate]) -> Vec<&str> {
    candidates
        .iter()
        .map(|candidate| candidate.name.as_str())
        .collect()
}

fn find<'a>(
    candidates: &'a [analysis::CompletionCandidate],
    name: &str,
) -> &'a analysis::CompletionCandidate {
    candidates
        .iter()
        .find(|candidate| candidate.name == name)
        .unwrap_or_else(|| panic!("`{name}` is not in {:?}", names(candidates)))
}

#[test]
fn identifier_completion_offers_scope_module_imports_and_prelude() {
    let scratch = Scratch::new("analysis-completion");
    let path = scratch.path().join("main.tn");
    let text = "struct Point { x: i32, y: i32 }\n\
                function helper(read p: Point): i32 {\n\
                \x20   let first = 1;\n\
                \x20   let second = first + p.x;\n\
                \x20   return second;\n\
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
    let byte = (text.find("second;").unwrap() + "second".len()) as u32;
    let candidates = frontend.completion(src, byte);
    for expected in ["first", "second", "p", "helper", "Point", "i32", "print"] {
        assert!(
            candidates
                .iter()
                .any(|candidate| candidate.name == expected),
            "missing `{expected}` in {:?}",
            names(&candidates)
        );
    }
    let first = find(&candidates, "first");
    assert_eq!(first.kind, CompletionKind::Variable);
    assert_eq!(first.detail.as_deref(), Some("i32"));
    let word_start = text.find("second;").unwrap() as u32;
    assert_eq!(
        first.range,
        (word_start, word_start + "second".len() as u32)
    );
    assert_eq!(find(&candidates, "p").kind, CompletionKind::Parameter);
    assert_eq!(find(&candidates, "helper").kind, CompletionKind::Function);
    assert_eq!(find(&candidates, "Point").kind, CompletionKind::Struct);
    assert_eq!(find(&candidates, "i32").kind, CompletionKind::Type);
    assert_eq!(find(&candidates, "print").kind, CompletionKind::Function);
    // Locals rank before module names.
    assert_eq!(candidates[0].kind, CompletionKind::Variable);
}

#[test]
fn a_nominal_field_detail_names_the_type() {
    let scratch = Scratch::new("analysis-completion-nominal");
    let path = scratch.path().join("main.tn");
    let text = "struct Point { x: i32 }\n\
                struct Wrapper { p: Point }\n\
                function main(): void {\n\
                \x20   let w = Wrapper { p: Point { x: 1 } };\n\
                \x20   let value = w.p;\n\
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
    let dot = text.rfind("w.p").unwrap() + 1;
    let candidates = frontend.completion(src, (dot + 1) as u32);
    let field = find(&candidates, "p");
    assert_eq!(field.kind, CompletionKind::Field);
    assert_eq!(field.detail.as_deref(), Some("Point"));
}

#[test]
fn a_later_declaration_and_a_shadowed_name_are_not_offered_stale() {
    let scratch = Scratch::new("analysis-completion-shadow");
    let path = scratch.path().join("main.tn");
    let text = "function main(): void {\n\
                \x20   let value = 1;\n\
                \x20   if (true) {\n\
                \x20       let value = `inner`;\n\
                \x20       print(value);\n\
                \x20   }\n\
                \x20   let later = 3;\n\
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
    let byte = (text.find("print(value)").unwrap() + "print(value".len()) as u32;
    let candidates = frontend.completion(src, byte);
    let values: Vec<_> = candidates
        .iter()
        .filter(|candidate| candidate.name == "value")
        .collect();
    assert_eq!(values.len(), 1, "{candidates:?}");
    assert_eq!(
        values[0].detail.as_deref(),
        Some("string"),
        "the nearest declaration (the inner string binding) wins"
    );
    assert!(
        !names(&candidates).contains(&"later"),
        "a later declaration is not in scope yet: {:?}",
        names(&candidates)
    );
}

#[test]
fn module_member_completion_offers_the_module_exports() {
    let scratch = Scratch::new("analysis-completion-module");
    let util = scratch.path().join("util.tn");
    write(
        &util,
        "export struct Widget { n: i32 }\n\
         export function make(): Widget { return Widget { n: 1 }; }\n\
         internal function hidden(): i32 { return 1; }\n\
         const secret = 3;\n",
    );

    // A module import offers its exported declarations.
    let root = scratch.path().join("main.tn");
    write(
        &root,
        "import util;\nfunction main(): void { let value = 1; }\n",
    );
    let project = Project::new(&root, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&root).expect("source id");
    let context = "import util;\nfunction main(): void { util. }";
    let byte = (context.find("util.").unwrap() + "util.".len()) as u32;
    let candidates = frontend.completion_with_text(src, byte, context);
    let members = names(&candidates);
    assert_eq!(members.len(), 2, "{candidates:?}");
    assert!(members.contains(&"Widget"), "{candidates:?}");
    assert!(members.contains(&"make"), "{candidates:?}");
    assert!(!members.contains(&"hidden"), "{candidates:?}");
    assert!(!members.contains(&"secret"), "{candidates:?}");
    assert_eq!(find(&candidates, "Widget").kind, CompletionKind::Struct);
    assert_eq!(find(&candidates, "make").kind, CompletionKind::Function);
    assert_eq!(find(&candidates, "Widget").range, (byte, byte));

    // A module alias is the same module.
    let alias_root = scratch.path().join("alias_main.tn");
    write(
        &alias_root,
        "import util as U;\nfunction main(): void { let value = 1; }\n",
    );
    let alias_project = Project::new(&alias_root, AnalysisOptions::default());
    let alias_frontend = alias_project.analyze_frontend(&Overlay::default());
    assert!(
        alias_frontend.diagnostics.is_empty(),
        "{:?}",
        alias_frontend.diagnostics
    );
    let alias_src = alias_frontend.source_id(&alias_root).expect("source id");
    let aliased = "import util as U;\nfunction main(): void { U. }";
    let byte = (aliased.find("U.").unwrap() + "U.".len()) as u32;
    let candidates = alias_frontend.completion_with_text(alias_src, byte, aliased);
    assert_eq!(names(&candidates), vec!["Widget", "make"], "{candidates:?}");

    // A named-declaration import is not a module namespace.
    let named_root = scratch.path().join("named_main.tn");
    write(
        &named_root,
        "import util.Widget;\nfunction main(): void { let w = Widget { n: 1 }; }\n",
    );
    let named_project = Project::new(&named_root, AnalysisOptions::default());
    let named_frontend = named_project.analyze_frontend(&Overlay::default());
    assert!(
        named_frontend.diagnostics.is_empty(),
        "{:?}",
        named_frontend.diagnostics
    );
    let named_src = named_frontend.source_id(&named_root).expect("source id");
    let named = "import util.Widget;\nfunction main(): void { Widget. }";
    let byte = (named.find("Widget.").unwrap() + "Widget.".len()) as u32;
    let candidates = named_frontend.completion_with_text(named_src, byte, named);
    assert!(candidates.is_empty(), "{candidates:?}");
}

#[test]
fn a_local_value_shadows_a_module_name_in_completion() {
    let scratch = Scratch::new("analysis-completion-module-shadow");
    let root = scratch.path().join("main.tn");
    let text = "import util;\n\
                function main(): void {\n\
                \x20   let util = 1;\n\
                \x20   let value = util;\n\
                }\n";
    write(&root, text);
    write(
        &scratch.path().join("util.tn"),
        "export struct Widget { n: i32 }\n",
    );
    let project = Project::new(&root, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&root).expect("source id");
    let receiver = text.find("let value = util").unwrap() + "let value = ".len();
    let context = format!("{}.", &text[..receiver + "util".len()]);
    let byte = context.len() as u32;
    let candidates = frontend.completion_with_text(src, byte, &context);
    let members = names(&candidates);
    assert!(!members.contains(&"Widget"), "{candidates:?}");
    assert!(!members.contains(&"make"), "{candidates:?}");
    assert!(
        !members.contains(&"util"),
        "the value receiver wins over the module namespace: {candidates:?}"
    );
}

#[test]
fn member_completion_offers_fields_and_inherent_methods() {
    let scratch = Scratch::new("analysis-completion-fields");
    let path = scratch.path().join("main.tn");
    let text = "struct Point {\n\
                \x20   x: i32,\n\
                \x20   y: i32,\n\
                \x20   function sum(read self): i32 { return self.x + self.y; }\n\
                }\n\
                function main(): void {\n\
                \x20   let p = Point { x: 1, y: 2 };\n\
                \x20   let v = p.x;\n\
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
    let dot = text.rfind("p.x").unwrap() + 1;
    let candidates = frontend.completion(src, (dot + 1) as u32);
    let fields: Vec<_> = candidates
        .iter()
        .filter(|candidate| candidate.kind == CompletionKind::Field)
        .collect();
    assert_eq!(
        fields
            .iter()
            .map(|field| field.name.as_str())
            .collect::<Vec<_>>(),
        vec!["x", "y"],
        "{candidates:?}"
    );
    assert_eq!(fields[0].detail.as_deref(), Some("i32"));
    assert_eq!(fields[0].range, ((dot + 1) as u32, (dot + 1) as u32));
    let sum = find(&candidates, "sum");
    assert_eq!(sum.kind, CompletionKind::Method);
    assert_eq!(sum.detail.as_deref(), Some("function(): i32"));
    assert_eq!(
        names(&candidates),
        vec!["x", "y", "sum"],
        "fields rank before methods"
    );
}

#[test]
fn member_completion_offers_class_interface_bound_and_default_methods() {
    let scratch = Scratch::new("analysis-completion-methods");
    let path = scratch.path().join("main.tn");
    let text = "interface Named {\n\
                \x20   function label(read self): string;\n\
                \x20   function weight(read self): i32 { return 1; }\n\
                }\n\
                struct Point {\n\
                \x20   x: i32,\n\
                \x20   y: i32,\n\
                \x20   function sum(read self): i32 { return self.x + self.y; }\n\
                \x20   function scaled(read self, factor: i32): i32 { return self.sum() * factor; }\n\
                \x20   function origin(): Point { return Point { x: 0, y: 0 }; }\n\
                }\n\
                extension Point {\n\
                \x20   function doubled(read self): i32 { return self.sum() * 2; }\n\
                }\n\
                class Base {\n\
                \x20   base: i32,\n\
                \x20   function describe(read self): i32 { return self.base; }\n\
                \x20   function make(): Base { return Base(0); }\n\
                }\n\
                class Derived extends Base {\n\
                \x20   extra: i32,\n\
                \x20   function total(read self): i32 { return self.describe() + self.extra; }\n\
                }\n\
                extension Base {\n\
                \x20   function inherited(read self): i32 { return self.base + 1; }\n\
                }\n\
                struct Item {\n\
                \x20   id: i32,\n\
                }\n\
                Item implements Named {\n\
                \x20   function label(read self): string { return `item`; }\n\
                }\n\
                extension Named {\n\
                \x20   function boxed(read self): string { return `boxed`; }\n\
                }\n\
                function inspect_point(read p: Point): void {\n\
                \x20   let a = p.x;\n\
                }\n\
                function inspect_class(read d: Derived): void {\n\
                \x20   let a = d.extra;\n\
                }\n\
                function inspect_interface(read n: Named): void {\n\
                \x20   let a = n.label();\n\
                }\n\
                function inspect_bound<T: Named>(read t: T): void {\n\
                \x20   let a = t.label();\n\
                }\n\
                function inspect_item(read i: Item): void {\n\
                \x20   let a = i.id;\n\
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
    let member = |needle: &str| {
        let dot = text.find(needle).unwrap() + needle.find('.').unwrap();
        frontend.completion(src, (dot + 1) as u32)
    };

    let point = member("p.x");
    assert_eq!(
        names(&point),
        vec!["x", "y", "doubled", "scaled", "sum"],
        "{point:?}"
    );
    assert_eq!(
        find(&point, "scaled").detail.as_deref(),
        Some("function(factor: i32): i32")
    );
    assert_eq!(find(&point, "doubled").kind, CompletionKind::Method);
    assert!(
        !names(&point).contains(&"origin"),
        "a receiver-less method is an associated function: {point:?}"
    );

    let class = member("d.extra");
    assert_eq!(
        names(&class),
        vec!["base", "extra", "describe", "inherited", "total"],
        "{class:?}"
    );
    assert_eq!(
        find(&class, "inherited").detail.as_deref(),
        Some("function(): i32"),
        "an extension declared on the base class applies to the derived receiver"
    );
    assert!(
        !names(&class).contains(&"make"),
        "the inherited associated function is not a member: {class:?}"
    );

    let interface = member("n.label");
    assert_eq!(
        names(&interface),
        vec!["boxed", "label", "weight"],
        "{interface:?}"
    );
    assert_eq!(
        find(&interface, "weight").detail.as_deref(),
        Some("function(): i32")
    );

    let bound = member("t.label");
    assert_eq!(names(&bound), vec!["label", "weight"], "{bound:?}");

    let item = member("i.id");
    assert_eq!(
        names(&item),
        vec!["id", "boxed", "label", "weight"],
        "{item:?}"
    );
    assert!(
        names(&item).contains(&"weight"),
        "an unoverridden interface default is offered: {item:?}"
    );
}

#[test]
fn member_completion_offers_only_active_extensions() {
    let scratch = Scratch::new("analysis-completion-active-extension");
    let root = scratch.path().join("main.tn");
    write(
        &scratch.path().join("lib.tn"),
        "export struct Counter { value: i32 }\n",
    );
    write(
        &scratch.path().join("pack.tn"),
        "import lib.Counter;\n\
         export extension CounterExt for Counter {\n\
         \x20   function bumped(read self): i32 { return self.value + 1; }\n\
         }\n\
         export function helper(): i32 { return 0; }\n",
    );
    let text = "import lib.Counter;\n\
                import pack;\n\
                extension Counter {\n\
                \x20   function local(read self): i32 { return self.value + 2; }\n\
                }\n\
                function main(): void {\n\
                \x20   let c = Counter(1);\n\
                \x20   let v = c.value;\n\
                \x20   let h = pack.helper();\n\
                }\n";
    write(&root, text);
    let project = Project::new(&root, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&root).expect("source id");
    let dot = text.find("c.value").unwrap() + 1;
    let candidates = frontend.completion(src, (dot + 1) as u32);
    assert!(
        names(&candidates).contains(&"local"),
        "a local extension is active: {candidates:?}"
    );
    assert!(
        !names(&candidates).contains(&"bumped"),
        "an imported module does not activate its foreign named extension: {candidates:?}"
    );
}

#[test]
fn member_completion_offers_distinct_underlying_and_enum_extensions() {
    let scratch = Scratch::new("analysis-completion-non-callable");
    let path = scratch.path().join("main.tn");
    let text = "struct Point { x: i32, y: i32 }\n\
                distinct Meters = Point;\n\
                enum Color { Red, Blue }\n\
                extension Color {\n\
                \x20   function value(read self): i32 { return 1; }\n\
                }\n\
                function main(): void {\n\
                \x20   let m = Meters.distinct(Point { x: 1, y: 2 });\n\
                \x20   let a = m.x;\n\
                \x20   let c = Color.Red;\n\
                \x20   let b = c.value();\n\
                }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    let src = frontend.source_id(&path).expect("source id");
    let dot = text.find("m.x").unwrap() + 1;
    assert!(
        frontend.type_at(src, dot as u32 - 1).is_some(),
        "the receiver type is known"
    );
    let candidates = frontend.completion(src, (dot + 1) as u32);
    assert_eq!(
        names(&candidates),
        vec!["underlying"],
        "a `distinct` value offers only its representation accessor: {candidates:?}"
    );
    let dot = text.find("c.value").unwrap() + 1;
    let candidates = frontend.completion(src, (dot + 1) as u32);
    assert_eq!(names(&candidates), vec!["value"], "{candidates:?}");
}

#[test]
fn member_completion_offers_primitive_implementer_and_extension_methods() {
    let scratch = Scratch::new("analysis-completion-primitive");
    let path = scratch.path().join("main.tn");
    let text = "import core.cmp;\n\
                extension i32 {\n\
                \x20   function doubled(read self): i32 { return self * 2; }\n\
                }\n\
                function main(): void {\n\
                \x20   let n = 3;\n\
                \x20   let a = n.equals(n);\n\
                \x20   let b = n.doubled();\n\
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
    let dot = text.find("n.equals").unwrap() + 1;
    let candidates = frontend.completion(src, (dot + 1) as u32);
    assert_eq!(
        names(&candidates),
        vec!["compare", "doubled", "equals"],
        "{candidates:?}"
    );
    assert_eq!(
        find(&candidates, "equals").detail.as_deref(),
        Some("function(other: i32): bool")
    );
    assert_eq!(find(&candidates, "doubled").kind, CompletionKind::Method);
}

#[test]
fn member_completion_offers_the_builtin_string_slice_and_array_methods() {
    let scratch = Scratch::new("analysis-completion-builtins");
    let path = scratch.path().join("main.tn");
    let text = "function builtins(read s: string, read xs: Slice<i32>, fixed: [i32; 3]): void {\n\
                \x20   let a = s.len();\n\
                \x20   let b = xs.len();\n\
                \x20   let c = fixed.len();\n\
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
    let member = |needle: &str| {
        let dot = text.find(needle).unwrap() + needle.find('.').unwrap();
        frontend.completion(src, (dot + 1) as u32)
    };

    let string = member("s.len");
    assert_eq!(
        names(&string),
        vec!["clone", "is_empty", "len"],
        "{string:?}"
    );
    assert_eq!(
        find(&string, "len").detail.as_deref(),
        Some("function(): u64")
    );

    let slice = member("xs.len");
    assert_eq!(
        names(&slice),
        vec!["get_unchecked", "len", "tail"],
        "{slice:?}"
    );
    assert_eq!(
        find(&slice, "tail").detail.as_deref(),
        Some("function(start: u64): Slice<i32>")
    );

    let array = member("fixed.len");
    assert_eq!(names(&array), vec!["get_unchecked", "len"], "{array:?}");
    assert_eq!(
        find(&array, "len").detail.as_deref(),
        Some("function(): u64")
    );
}

#[test]
fn keywords_are_offered_only_at_a_line_start() {
    let scratch = Scratch::new("analysis-completion-keywords");
    let path = scratch.path().join("main.tn");
    let text = "function main(): void {\n\
                \x20   let value = 1;\n\
                \n\
                }\n\
                \n\
                ";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&path).expect("source id");
    let blank_inside = text.find("\n\n").unwrap() + 2;
    let inside = frontend.completion(src, blank_inside as u32);
    assert_eq!(find(&inside, "let").kind, CompletionKind::Keyword);
    assert_eq!(find(&inside, "return").kind, CompletionKind::Keyword);
    assert!(!names(&inside).contains(&"struct"));

    let blank_top = text.rfind("\n\n").unwrap() + 2;
    let top = frontend.completion(src, blank_top as u32);
    assert_eq!(find(&top, "function").kind, CompletionKind::Keyword);
    assert_eq!(find(&top, "struct").kind, CompletionKind::Keyword);
    assert!(!names(&top).contains(&"return"));

    let not_line_start = (text.find("value =").unwrap() + 1) as u32;
    let middle = frontend.completion(src, not_line_start);
    assert!(
        !middle
            .iter()
            .any(|candidate| candidate.kind == CompletionKind::Keyword),
        "no keywords mid-statement: {:?}",
        names(&middle)
    );
}

#[test]
fn import_completion_and_hover_cover_module_paths() {
    let scratch = Scratch::new("analysis-completion-imports");
    let path = scratch.path().join("main.tn");
    let text = "import core.cmp;\n\
                import alloc.array;\n\
                import alloc.array.Array;\n\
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

    let all = frontend.completion(
        src,
        (text.find("import ").unwrap() + "import ".len()) as u32,
    );
    for expected in ["core.cmp", "core.atomic", "alloc.array", "std.fs"] {
        assert!(
            names(&all).contains(&expected),
            "missing `{expected}` in {:?}",
            names(&all)
        );
    }

    let core = frontend.completion(
        src,
        (text.find("import core.").unwrap() + "import core.".len()) as u32,
    );
    for expected in ["core.cmp", "core.atomic", "core.iter"] {
        assert!(
            names(&core).contains(&expected),
            "missing `{expected}` in {:?}",
            names(&core)
        );
    }
    assert!(
        names(&core).iter().all(|name| name.starts_with("core.")),
        "{:?}",
        names(&core)
    );

    let module = frontend
        .hover(src, text.find("core.cmp").unwrap() as u32)
        .expect("module hover");
    assert_eq!(module.type_name.as_deref(), Some("module core.cmp"));
    assert_eq!(
        module.documentation.as_deref(),
        Some("Standard library module.")
    );

    let declaration = frontend
        .hover(src, text.find("Array").unwrap() as u32)
        .expect("declaration import hover");
    assert_eq!(
        declaration.type_name.as_deref(),
        Some("import alloc.array.Array")
    );
    assert_eq!(
        declaration.documentation.as_deref(),
        Some("Imported declaration.")
    );
}
#[test]
fn import_completion_offers_unimported_package_modules() {
    let scratch = Scratch::new("analysis-completion-import-package");
    let root = scratch.path().join("pkg");
    std::fs::create_dir_all(root.join("src/nested")).unwrap();
    write(
        &root.join("package.tn.json"),
        "{ \"name\": \"pkg\", \"version\": \"0.1.0\" }\n",
    );
    write(
        &root.join("src/lib.tn"),
        "export function helper(): i32 { return 1; }\n",
    );
    write(
        &root.join("src/extra.tn"),
        "export function other(): i32 { return 2; }\n",
    );
    write(
        &root.join("src/nested/util.tn"),
        "export function nested(): i32 { return 3; }\n",
    );
    let main = root.join("src/main.tn");
    let text = "import lib;\nfunction main(): void { }\n";
    write(&main, text);
    let project = Project::new(&main, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&main).expect("source id");

    let context = "import \nimport lib;\nfunction main(): void { }\n";
    let candidates = frontend.completion_with_text(src, "import ".len() as u32, context);
    for expected in ["lib", "extra", "nested.util"] {
        assert!(
            names(&candidates).contains(&expected),
            "missing `{expected}` in {:?}",
            names(&candidates)
        );
    }
}

#[test]
fn import_completion_offers_a_loaded_module_export_after_the_dot() {
    let scratch = Scratch::new("analysis-completion-import-export-loaded");
    let path = scratch.path().join("main.tn");
    let text = "import alloc.array;\nfunction main(): void { }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&path).expect("source id");

    let context = "import alloc.array.";
    let candidates = frontend.completion_with_text(src, context.len() as u32, context);
    let array = find(&candidates, "Array");
    assert_eq!(array.kind, CompletionKind::Struct);
    assert_eq!(
        array.range,
        (context.len() as u32, context.len() as u32),
        "only the segment after the last dot is replaced"
    );
}

#[test]
fn import_completion_offers_stdlib_exports_without_a_prior_import() {
    let scratch = Scratch::new("analysis-completion-import-export-stdlib");
    let path = scratch.path().join("main.tn");
    let text = "function main(): void { }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&path).expect("source id");

    let context = "import alloc.array.Arr";
    let candidates = frontend.completion_with_text(src, context.len() as u32, context);
    let array = find(&candidates, "Array");
    assert_eq!(array.kind, CompletionKind::Struct);
    assert_eq!(
        array.range,
        (("import alloc.array.".len()) as u32, context.len() as u32),
        "the typed segment is replaced by the export name"
    );
}
#[test]
fn import_completion_offers_an_unloaded_package_module_export() {
    let scratch = Scratch::new("analysis-completion-import-export-package");
    let root = scratch.path().join("pkg");
    std::fs::create_dir_all(root.join("src")).unwrap();
    write(
        &root.join("package.tn.json"),
        "{ \"name\": \"pkg\", \"version\": \"0.1.0\" }\n",
    );
    write(
        &root.join("src/lib.tn"),
        "export struct Thing { value: i32 }\n",
    );
    let main = root.join("src/main.tn");
    let text = "function main(): void { }\n";
    write(&main, text);
    let project = Project::new(&main, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&main).expect("source id");

    let context = "import lib.";
    let candidates = frontend.completion_with_text(src, context.len() as u32, context);
    let thing = find(&candidates, "Thing");
    assert_eq!(thing.kind, CompletionKind::Struct);
    assert_eq!(thing.range, (context.len() as u32, context.len() as u32));
}

#[test]
fn import_completion_offers_stdlib_exports_of_another_module() {
    let scratch = Scratch::new("analysis-completion-import-export-cmp");
    let path = scratch.path().join("main.tn");
    let text = "function main(): void { }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&path).expect("source id");

    let context = "import core.cmp.";
    let candidates = frontend.completion_with_text(src, context.len() as u32, context);
    for expected in ["Equatable", "Comparable", "Ordering"] {
        assert!(
            names(&candidates).contains(&expected),
            "missing `{expected}` in {:?}",
            names(&candidates)
        );
    }
}
#[test]
fn import_completion_keeps_the_export_name_of_a_complete_named_import() {
    let scratch = Scratch::new("analysis-completion-import-export-complete");
    let path = scratch.path().join("main.tn");
    let text = "import alloc.array.Array;\nfunction main(): void { }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&path).expect("source id");
    let end = text.find("Array;").expect("the named import") + "Array".len();
    let candidates = frontend.completion(src, end as u32);
    let array = find(&candidates, "Array");
    assert_eq!(array.kind, CompletionKind::Struct);
    assert_eq!(
        array.range,
        (("import alloc.array.".len()) as u32, end as u32)
    );
}

#[test]
fn import_completion_offers_group_exports_and_alias_suggestions() {
    let scratch = Scratch::new("analysis-completion-import-group");
    let path = scratch.path().join("main.tn");
    let text = "import alloc.array;\nfunction main(): void { }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&path).expect("source id");

    let open = "import alloc.array.{";
    let candidates = frontend.completion_with_text(src, open.len() as u32, open);
    assert!(
        names(&candidates).contains(&"Array"),
        "{:?}",
        names(&candidates)
    );
    let array = find(&candidates, "Array");
    assert_eq!(array.kind, CompletionKind::Struct);
    assert_eq!(array.range, (open.len() as u32, open.len() as u32));

    let second = "import alloc.array.{Array, ";
    let candidates = frontend.completion_with_text(src, second.len() as u32, second);
    assert!(
        !names(&candidates).contains(&"Array"),
        "{:?}",
        names(&candidates)
    );
    assert!(
        names(&candidates).contains(&"ArrayAccess"),
        "{:?}",
        names(&candidates)
    );

    let partial = "import alloc.array.{ArrayIter, Arr";
    let candidates = frontend.completion_with_text(src, partial.len() as u32, partial);
    let array = find(&candidates, "Array");
    assert_eq!(
        array.range,
        (
            ("import alloc.array.{ArrayIter, ".len()) as u32,
            partial.len() as u32
        )
    );

    let group_alias = "import alloc.array.{Array as ";
    let candidates = frontend.completion_with_text(src, group_alias.len() as u32, group_alias);
    let alias = find(&candidates, "Array");
    assert_eq!(alias.kind, CompletionKind::Module);
    assert_eq!(
        alias.range,
        (group_alias.len() as u32, group_alias.len() as u32)
    );

    let alias = "import alloc.array.Array as ";
    let candidates = frontend.completion_with_text(src, alias.len() as u32, alias);
    let suggested = find(&candidates, "Array");
    assert_eq!(suggested.range, (alias.len() as u32, alias.len() as u32));
}
#[test]
fn module_member_completion_reads_a_multi_segment_module_path() {
    let scratch = Scratch::new("analysis-completion-module-path");
    let path = scratch.path().join("main.tn");
    let text = "import core.cmp;\nfunction main(): void { }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&path).expect("source id");

    let context = "core.cmp.";
    let candidates = frontend.completion_with_text(src, context.len() as u32, context);
    for expected in ["Equatable", "Comparable", "Ordering"] {
        assert!(
            names(&candidates).contains(&expected),
            "missing `{expected}` in {:?}",
            names(&candidates)
        );
    }
    assert_eq!(
        find(&candidates, "Ordering").range,
        (context.len() as u32, context.len() as u32)
    );
}
#[test]
fn struct_literal_completion_offers_the_remaining_fields() {
    let scratch = Scratch::new("analysis-completion-struct-literal");
    let path = scratch.path().join("main.tn");
    let text = "struct Point { x: i32, y: i32 }\n\
                function main(): void {\n\
                \x20   let p = Point { x: 1, y: 2 };\n\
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
    let prefix = "struct Point { x: i32, y: i32 }\nfunction main(): void {\n    let p = Point { ";
    let candidates = frontend.completion_with_text(src, prefix.len() as u32, prefix);
    assert!(
        names(&candidates).contains(&"x"),
        "{:?}",
        names(&candidates)
    );
    assert!(
        names(&candidates).contains(&"y"),
        "{:?}",
        names(&candidates)
    );
    let x = find(&candidates, "x");
    assert_eq!(x.kind, CompletionKind::Field);
    assert_eq!(x.detail.as_deref(), Some("i32"));
    assert_eq!(x.range, (prefix.len() as u32, prefix.len() as u32));

    let after_x =
        "struct Point { x: i32, y: i32 }\nfunction main(): void {\n    let p = Point { x: 1, ";
    let candidates = frontend.completion_with_text(src, after_x.len() as u32, after_x);
    assert!(
        !names(&candidates).contains(&"x"),
        "{:?}",
        names(&candidates)
    );
    assert!(
        names(&candidates).contains(&"y"),
        "{:?}",
        names(&candidates)
    );

    let value = "struct Point { x: i32, y: i32 }\nfunction main(): void {\n    let p = Point { x: ";
    let candidates = frontend.completion_with_text(src, value.len() as u32, value);
    assert!(
        !candidates
            .iter()
            .any(|candidate| candidate.kind == CompletionKind::Field),
        "a field value is not a field-name position: {candidates:?}"
    );
}

#[test]
fn variants_complete_after_is_and_in_a_match_pattern() {
    let scratch = Scratch::new("analysis-completion-variants");
    let path = scratch.path().join("main.tn");
    let text = "enum Shape { Circle, Square }\n\
                function test(read s: Shape): bool {\n\
                \x20   return s is Shape.Circle;\n\
                }\n\
                function pick(read s: Shape): i32 {\n\
                \x20   return match (s) { .Circle => 1, .Square => 2, };\n\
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

    let is_prefix =
        "enum Shape { Circle, Square }\nfunction test(read s: Shape): bool {\n    return s is .";
    let candidates = frontend.completion_with_text(src, is_prefix.len() as u32, is_prefix);
    assert!(
        names(&candidates).contains(&"Circle"),
        "{:?}",
        names(&candidates)
    );
    assert!(
        names(&candidates).contains(&"Square"),
        "{:?}",
        names(&candidates)
    );
    let circle = find(&candidates, "Circle");
    assert_eq!(circle.kind, CompletionKind::EnumMember);
    assert_eq!(
        circle.range,
        (is_prefix.len() as u32, is_prefix.len() as u32)
    );

    let match_prefix = "enum Shape { Circle, Square }\nfunction test(read s: Shape): bool {\n    return s is Shape.Circle;\n}\nfunction pick(read s: Shape): i32 {\n    match (s) { ";
    let candidates = frontend.completion_with_text(src, match_prefix.len() as u32, match_prefix);
    assert!(
        names(&candidates).contains(&"Circle"),
        "{:?}",
        names(&candidates)
    );
    assert!(
        names(&candidates).contains(&"Square"),
        "{:?}",
        names(&candidates)
    );
}
#[test]
fn type_positions_filter_out_values_and_functions() {
    let scratch = Scratch::new("analysis-completion-type-position");
    let path = scratch.path().join("main.tn");
    let text = "struct Point { x: i32 }\nfunction helper(read p: Point): void { }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&path).expect("source id");

    for prefix in [
        "struct Point { x: i32 }\nfunction helper(p: ",
        "struct Point { x: i32 }\nfunction helper() -> ",
        "struct Point { x: i32 }\nfunction helper<T: ",
        "struct Point { x: i32 }\nfunction helper<T>(read p: T) where ",
        "struct Point { x: i32 }\nstruct Box<T> { value: T }\nfunction helper(b: Box<",
    ] {
        let candidates = frontend.completion_with_text(src, prefix.len() as u32, prefix);
        assert!(
            names(&candidates).contains(&"Point"),
            "{}: {:?}",
            prefix,
            names(&candidates)
        );
        assert!(
            !candidates
                .iter()
                .any(|candidate| candidate.kind == CompletionKind::Function),
            "{}: {:?}",
            prefix,
            names(&candidates)
        );
        assert!(
            !candidates
                .iter()
                .any(|candidate| candidate.kind == CompletionKind::Variable),
            "{}: {:?}",
            prefix,
            names(&candidates)
        );
    }
}

#[test]
fn binding_and_declaration_keywords_are_offered_in_context() {
    let scratch = Scratch::new("analysis-completion-modifier-keywords");
    let path = scratch.path().join("main.tn");
    let text = "function main(): void { let value = 1; }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    let src = frontend.source_id(&path).expect("source id");

    for name in ["read", "write", "move"] {
        let prefix = "function main(): void { let ";
        let candidates = frontend.completion_with_text(src, prefix.len() as u32, prefix);
        assert!(
            names(&candidates).contains(&name),
            "let: {:?}",
            names(&candidates)
        );
        let prefix = "function main(): void { for ";
        let candidates = frontend.completion_with_text(src, prefix.len() as u32, prefix);
        assert!(
            names(&candidates).contains(&name),
            "for: {:?}",
            names(&candidates)
        );
    }
    let top = "function main(): void {\n    ";
    let candidates = frontend.completion_with_text(src, top.len() as u32, top);
    assert!(
        names(&candidates).contains(&"else"),
        "{:?}",
        names(&candidates)
    );
    assert!(
        names(&candidates).contains(&"of"),
        "{:?}",
        names(&candidates)
    );
    assert!(
        names(&candidates).contains(&"in"),
        "{:?}",
        names(&candidates)
    );
    let module = "virtual ";
    let candidates = frontend.completion_with_text(src, module.len() as u32, module);
    assert!(
        names(&candidates).contains(&"function"),
        "{:?}",
        names(&candidates)
    );
}

#[test]
fn snippets_are_offered_at_the_top_level_only() {
    let scratch = Scratch::new("analysis-completion-snippets");
    let path = scratch.path().join("main.tn");
    let text = "struct S { x: i32 }\nfunction main(): void { }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    let src = frontend.source_id(&path).expect("source id");

    let top = "ma";
    let candidates = frontend.completion_with_text(src, top.len() as u32, top);
    let main = find(&candidates, "main");
    assert_eq!(main.kind, CompletionKind::Snippet);
    assert!(main
        .insert_text
        .as_deref()
        .unwrap_or("")
        .contains("function main"));

    let inside = "function main(): void {\n    ";
    let candidates = frontend.completion_with_text(src, inside.len() as u32, inside);
    assert!(
        !candidates
            .iter()
            .any(|candidate| candidate.kind == CompletionKind::Snippet),
        "{:?}",
        names(&candidates)
    );
}

#[test]
fn attribute_arguments_offer_repr_values_and_abi_major() {
    let scratch = Scratch::new("analysis-completion-attribute-args");
    let path = scratch.path().join("main.tn");
    let text = "struct S { x: i32 }\nfunction main(): void { }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    let src = frontend.source_id(&path).expect("source id");

    let repr = "@repr(";
    let candidates = frontend.completion_with_text(src, repr.len() as u32, repr);
    for expected in ["C", "packed", "public", "i32"] {
        assert!(
            names(&candidates).contains(&expected),
            "{:?}",
            names(&candidates)
        );
    }
    assert_eq!(find(&candidates, "packed").kind, CompletionKind::Constant);

    let partial = "@repr(pa";
    let candidates = frontend.completion_with_text(src, partial.len() as u32, partial);
    assert!(
        names(&candidates).contains(&"packed"),
        "{:?}",
        names(&candidates)
    );
    assert!(
        !names(&candidates).contains(&"C"),
        "{:?}",
        names(&candidates)
    );

    let abi = "@abi(";
    let candidates = frontend.completion_with_text(src, abi.len() as u32, abi);
    assert!(
        names(&candidates)
            .iter()
            .any(|name| name.starts_with('"') && name.ends_with('"')),
        "the package family is offered: {:?}",
        names(&candidates)
    );

    let abi = "@abi(\"pkg\", ";
    let candidates = frontend.completion_with_text(src, abi.len() as u32, abi);
    let major = find(&candidates, "major");
    assert_eq!(major.insert_text.as_deref(), Some("major = "));

    let abi = "@abi(\"pkg\", ma";
    let candidates = frontend.completion_with_text(src, abi.len() as u32, abi);
    assert!(
        names(&candidates).contains(&"major"),
        "{:?}",
        names(&candidates)
    );
}
#[test]
fn auto_import_offers_an_unresolved_name_with_an_import_edit() {
    let scratch = Scratch::new("analysis-completion-auto-import");
    let path = scratch.path().join("main.tn");
    let text = "function main(): void { }\n";
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&path).expect("source id");

    let context = "Arr";
    let candidates = frontend.completion_with_text(src, context.len() as u32, context);
    let array = find(&candidates, "Array");
    assert_eq!(array.kind, CompletionKind::Struct);
    assert_eq!(array.range, (0, context.len() as u32));
    assert_eq!(array.additional_edits.len(), 1, "{array:?}");
    assert!(
        array.additional_edits[0]
            .2
            .contains("import alloc.array.Array;"),
        "{array:?}"
    );

    let loaded = "import core.cmp;\nfunction main(): void { }\n";
    write(&path, loaded);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    let src = frontend.source_id(&path).expect("source id");
    let context = "Equ";
    let candidates = frontend.completion_with_text(src, context.len() as u32, context);
    let equatable = find(&candidates, "Equatable");
    assert!(
        equatable.additional_edits[0]
            .2
            .contains("import core.cmp.Equatable;"),
        "{equatable:?}"
    );
}

#[test]
fn experimental_attribute_names_and_options_are_suggested() {
    let scratch = Scratch::new("analysis-experimental-attrs");
    let path = scratch.path().join("main.tn");
    write(&path, "function main():void {}\n");
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    let src = frontend.source_id(&path).unwrap();
    for (text, expected) in [
        ("@exp", "experimental_opt"),
        ("@group", "group_attr"),
        ("@experimental_opt(", "dynamic_loop"),
        ("@experimental_opt(dynamic_loop, ", "owner_return_slots"),
    ] {
        let c = frontend.completion_with_text(src, text.len() as u32, text);
        assert!(names(&c).contains(&expected), "{text}: {:?}", names(&c));
    }
}

#[test]
fn cli_completion_includes_both_long_and_short_forms() {
    let scratch = Scratch::new("cli-method-groups");
    let path = scratch.path().join("main.tn");
    let text = r#"import std.cli;
function main(): void {
    let parser = cli.Parser.new("tool");
    let configured = parser.flag("verbose").option("jobs", "j");
}
"#;
    write(&path, text);
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&path).unwrap();
    let offset = text.find("parser.flag").unwrap() + "parser.".len();
    let items = frontend.completion_with_text(src, offset as u32, text);
    for name in ["flag", "option"] {
        let detail = find(&items, name).detail.as_deref().unwrap();
        assert!(
            detail.contains("long: string)") && detail.contains("short: string"),
            "{detail}"
        );
    }
}

#[test]
fn stdlib_completion_guides_common_tasks_and_keeps_low_level_access() {
    let scratch = Scratch::new("stdlib-task-completion");
    let path = scratch.path().join("main.tn");
    write(&path, "function main(): void {}\n");
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    let src = frontend.source_id(&path).unwrap();
    let complete = |text: &str| frontend.completion_with_text(src, text.len() as u32, text);
    let modules = complete("import std.");
    let paths = names(&modules);
    for name in [
        "std.net.http",
        "std.net.http.tls",
        "std.math",
        "std.csv",
        "std.locale",
    ] {
        assert!(paths.contains(&name), "{name}");
    }
    let index = |name| paths.iter().position(|p| *p == name).unwrap();
    assert!(index("std.stdio") < index("std.io"));
    assert!(index("std.net.http") < index("std.http"));
    assert!(find(&modules, "std.io")
        .detail
        .as_deref()
        .unwrap()
        .contains("std.stdio"));
    let http = complete("import std.net.http.");
    assert_eq!(http[0].name, "Client");
    assert!(http[0]
        .detail
        .as_deref()
        .unwrap()
        .contains("Client.builder"));
    assert!(names(&http).contains(&"request_upload_expect"));
    let secure = complete("import std.net.http.tls.ClientS");
    assert!(find(&secure, "ClientSecurity")
        .detail
        .as_deref()
        .unwrap()
        .contains(".tls"));
    let csv = complete("import std.csv.");
    assert_eq!(csv[0].name, "decoder");
    assert!(names(&csv).contains(&"limited_decoder"));
    assert!(!names(&csv).contains(&"start_decoder"));
}

#[test]
fn math_completion_prefers_public_groups_and_keeps_explicit_variants() {
    let scratch = Scratch::new("math-completion");
    let path = scratch.path().join("main.tn");
    for import in ["", "import std.math;\n"] {
        let text = format!("{import}function main(): void {{ }}\n");
        write(&path, &text);
        let project = Project::new(&path, AnalysisOptions::default());
        let frontend = project.analyze_frontend(&Overlay::default());
        assert!(
            frontend.diagnostics.is_empty(),
            "{:?}",
            frontend.diagnostics
        );
        let src = frontend.source_id(&path).unwrap();
        let complete = |suffix: &str| {
            let context = if import.is_empty() {
                format!("import std.math.{suffix}")
            } else {
                format!("{import}function main(): void {{ math.{suffix}")
            };
            frontend.completion_with_text(src, context.len() as u32, &context)
        };
        let visible = complete("");
        for name in ["sqrt", "clamp", "wrapping_add", "approx_equal", "round_to"] {
            assert_eq!(find(&visible, name).kind, CompletionKind::Function);
        }
        assert!(!names(&visible).contains(&"round_to_f32"));
        assert!(!names(&visible).contains(&"approx_equal_f32x3_vv_cols3"));
        assert!(names(&complete("round_to_f")).contains(&"round_to_f32"));
        assert!(names(&complete("approx_equal_f32x3")).contains(&"approx_equal_f32x3_vv_cols3"));
    }
}

#[test]
fn math_diagnostics_identify_the_argument_and_suggest_a_valid_call() {
    let scratch = Scratch::new("math-diagnostics");
    let path = scratch.path().join("main.tn");
    write(
        &path,
        r#"import std.math;
function main(): void {
    let a = math.pow(2.0, 3);
    let b = math.round_to(1.25, 1);
    let c = math.approx_equal(vec3(0.0), vec3(1.0), 0.02);
    let d = vec3(1.0).length();
    let e = vec3(1.0) * 2;
    let f = vec3(1.0) * mat3(1.0);
    let g = math.lerp(vec3(0.0), vec3(1.0), true);
}
"#,
    );
    let project = Project::new(&path, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    let diagnostics = &frontend.diagnostics;
    for (code, hint) in [
        ("E2701", "math.powi"),
        ("E2701", ".HalfEven"),
        ("E2701", "math.tolerance().absolute"),
        ("E2701", "lerp(start:"),
        ("E3004", "length(v)"),
        ("E0301", "floating-point literal"),
        ("E0301", "transpose(m) * v"),
    ] {
        assert!(
            diagnostics.iter().any(
                |d| d.code == code && d.children.iter().any(|note| note.message.contains(hint))
            ),
            "{code} {hint}: {diagnostics:?}"
        );
    }
}
