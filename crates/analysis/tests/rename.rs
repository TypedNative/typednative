use std::path::{Path, PathBuf};

use analysis::{AnalysisOptions, Frontend, Overlay, Project, RenamePlan, RenameRefusal};
use test_support::scratch::Scratch;

fn write(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
}

fn analyze(tag: &str, files: &[(&str, &str)]) -> (Scratch, PathBuf, Frontend) {
    analyze_with(tag, files, AnalysisOptions::default())
}

fn analyze_with(
    tag: &str,
    files: &[(&str, &str)],
    options: AnalysisOptions,
) -> (Scratch, PathBuf, Frontend) {
    let scratch = Scratch::new(tag);
    let root = scratch.path().join("main.tn");
    for (name, text) in files {
        write(&scratch.path().join(name), text);
    }
    let project = Project::new(&root, options);
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    (scratch, root, frontend)
}

/// The byte offset of the `nth` occurrence of `needle` in the named file.
fn at(frontend: &Frontend, path: &Path, needle: &str, nth: usize) -> u32 {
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
    panic!(
        "`{needle}` occurrence {nth} not found in {}",
        path.display()
    );
}

/// The edited source text of each file in the plan, in plan order, joined by
/// `|` (one element per edit, so an accidental empty edit is visible).
fn edited_texts(frontend: &Frontend, plan: &RenamePlan) -> Vec<(String, String)> {
    plan.files
        .iter()
        .map(|file| {
            let src = frontend.source_id(&file.path).expect("planned file");
            let text = frontend.sources.file(src).text();
            let name = file
                .path
                .file_name()
                .expect("file name")
                .to_string_lossy()
                .into_owned();
            let edits = file
                .edits
                .iter()
                .map(|edit| text[edit.span.lo.to_usize()..edit.span.hi.to_usize()].to_string())
                .collect::<Vec<_>>()
                .join("|");
            (name, edits)
        })
        .collect()
}

fn rename(frontend: &Frontend, path: &Path, byte: u32, name: &str) -> RenamePlan {
    frontend
        .rename_plan(frontend.source_id(path).expect("source id"), byte, name)
        .expect("rename plan")
}

fn refusal(frontend: &Frontend, path: &Path, byte: u32, name: &str) -> RenameRefusal {
    frontend
        .rename_plan(frontend.source_id(path).expect("source id"), byte, name)
        .expect_err("refused rename")
}

#[test]
fn a_local_rename_edits_the_declaration_and_its_uses() {
    let (scratch, root, frontend) = analyze(
        "rename-local",
        &[(
            "main.tn",
            "function main(): void {\n\
             let total = 1;\n\
             let doubled = total + total;\n\
             }\n",
        )],
    );
    let plan = rename(&frontend, &root, at(&frontend, &root, "total", 0), "amount");
    let texts = edited_texts(&frontend, &plan);
    assert_eq!(
        texts,
        vec![("main.tn".to_string(), "total|total|total".to_string())]
    );
    assert!(plan
        .files
        .iter()
        .flat_map(|file| &file.edits)
        .all(|edit| edit.text == "amount"));
    drop(scratch);
}

#[test]
fn a_field_rename_edits_the_literal_initializer_and_the_access() {
    let (scratch, root, frontend) = analyze(
        "rename-field",
        &[(
            "main.tn",
            "struct Point { x: i32 }\n\
             function main(): void {\n\
             let p = Point { x: 1 };\n\
             let y = p.x;\n\
             }\n",
        )],
    );
    let plan = rename(
        &frontend,
        &root,
        at(&frontend, &root, "x: i32", 0),
        "horizontal",
    );
    let texts = edited_texts(&frontend, &plan);
    assert_eq!(texts, vec![("main.tn".to_string(), "x|x|x".to_string())]);
    drop(scratch);
}

#[test]
fn a_variant_rename_edits_the_constructor_and_the_pattern() {
    let (scratch, root, frontend) = analyze(
        "rename-variant",
        &[(
            "main.tn",
            "enum Shape { Circle, Empty }\n\
             function pick(read s: Shape): i32 {\n\
             let c = Shape.Circle;\n\
             let t1 = s is Shape.Circle;\n\
             let t2 = s is .Circle;\n\
             match (s) { .Circle => { return 1; }, .Empty => { return 0; } }\n\
             }\n",
        )],
    );
    let plan = rename(&frontend, &root, at(&frontend, &root, "Circle", 0), "Round");
    let texts = edited_texts(&frontend, &plan);
    assert_eq!(
        texts,
        vec![(
            "main.tn".to_string(),
            "Circle|Circle|Circle|Circle|Circle".to_string()
        )]
    );
    drop(scratch);
}

#[test]
fn a_declaration_rename_edits_import_paths_and_leaves_an_alias_alone() {
    let (scratch, _root, frontend) = analyze(
        "rename-cross-module",
        &[
            (
                "main.tn",
                "import lib.Name as Alias;\n\
                 import lib.Name;\n\
                 function main(): void {\n\
                 let a = Alias { x: 1 };\n\
                 let b = Name { x: 2 };\n\
                 }\n",
            ),
            ("lib.tn", "export struct Name { x: i32 }\n"),
        ],
    );
    let lib = scratch.path().join("lib.tn");
    let plan = rename(&frontend, &lib, at(&frontend, &lib, "Name", 0), "Renamed");
    let texts = edited_texts(&frontend, &plan);
    assert_eq!(
        texts,
        vec![
            ("lib.tn".to_string(), "Name".to_string()),
            ("main.tn".to_string(), "Name|Name|Name".to_string()),
        ]
    );
    drop(scratch);
}

#[test]
fn an_alias_rename_edits_the_alias_and_its_uses_only() {
    let (scratch, root, frontend) = analyze(
        "rename-alias",
        &[
            (
                "main.tn",
                "import lib.Name as Alias;\n\
                 function main(): void {\n\
                 let a = Alias { x: 1 };\n\
                 let b = Alias { x: 2 };\n\
                 }\n",
            ),
            ("lib.tn", "export struct Name { x: i32 }\n"),
        ],
    );
    let plan = rename(&frontend, &root, at(&frontend, &root, "Alias", 0), "Other");
    let texts = edited_texts(&frontend, &plan);
    assert_eq!(
        texts,
        vec![("main.tn".to_string(), "Alias|Alias|Alias".to_string())]
    );
    drop(scratch);
}

#[test]
fn a_declaration_rename_from_the_import_path_segment_works() {
    let (scratch, root, frontend) = analyze(
        "rename-import-path",
        &[
            (
                "main.tn",
                "import lib.Name;\nfunction main(): void { let b = Name { x: 2 }; }\n",
            ),
            ("lib.tn", "export struct Name { x: i32 }\n"),
        ],
    );
    let import_segment = at(&frontend, &root, "lib.Name", 0) + 4;
    let plan = rename(&frontend, &root, import_segment, "Renamed");
    let texts = edited_texts(&frontend, &plan);
    assert_eq!(
        texts,
        vec![
            ("lib.tn".to_string(), "Name".to_string()),
            ("main.tn".to_string(), "Name|Name".to_string()),
        ]
    );
    drop(scratch);
}

#[test]
fn supported_categories_rename_locals_parameters_statics_generics_and_globals() {
    let (scratch, root, frontend) = analyze(
        "rename-categories",
        &[(
            "main.tn",
            "let counter: i32 = 0;\n\
             function id<T>(read value: T): T {\n\
             static let calls: i32 = 0;\n\
             return value;\n\
             }\n",
        )],
    );
    for (needle, nth, new_name) in [
        ("value", 0, "item"),
        ("calls", 0, "invocations"),
        ("counter", 0, "ticks"),
        ("T>", 0, "U"),
    ] {
        let plan = rename(
            &frontend,
            &root,
            at(&frontend, &root, needle, nth),
            new_name,
        );
        assert!(!plan.files.is_empty(), "{needle}");
    }
    drop(scratch);
}

#[test]
fn a_slot_rename_edits_the_contract_implementers_and_virtual_chain() {
    let (scratch, root, frontend) = analyze(
        "rename-slot",
        &[(
            "main.tn",
            "interface Shape { function area(read self): i32; }\n\
             struct Circle { r: i32 }\n\
             Circle implements Shape {\n\
             \x20   function area(read self): i32 { return self.r; }\n\
             }\n\
             class Base {\n\
             \x20   n: i32,\n\
             \x20   virtual function area(read self): i32 { return self.n; }\n\
             }\n\
             class Square extends Base implements Shape {\n\
             \x20   override function area(read self): i32 { return 2; }\n\
             }\n\
             class Derived extends Base {\n\
             \x20   override function area(read self): i32 { return 3; }\n\
             }\n\
             function main(): void {\n\
             \x20   let b = Base(1);\n\
             \x20   let s = Square(2);\n\
             \x20   let d = Derived(3);\n\
             \x20   let c = Circle { r: 4 };\n\
             \x20   let a = b.area();\n\
             \x20   let x = s.area();\n\
             \x20   let y = d.area();\n\
             \x20   let z = c.area();\n\
             }\n",
        )],
    );
    let all = "area|area|area|area|area|area|area|area|area".to_string();
    // From the contract, each implementer/override and the calls.
    for nth in 0..9 {
        let plan = rename(&frontend, &root, at(&frontend, &root, "area", nth), "size");
        assert_eq!(
            edited_texts(&frontend, &plan),
            vec![("main.tn".to_string(), all.clone())],
            "renaming occurrence {nth}"
        );
    }
    let src = frontend.source_id(&root).expect("source id");
    let target = frontend
        .prepare_rename(src, at(&frontend, &root, "area", 0))
        .expect("an interface slot is renameable");
    assert_eq!(target.name, "area");
    drop(scratch);
}

#[test]
fn a_virtual_slot_renames_the_base_and_every_override() {
    let (scratch, root, frontend) = analyze(
        "rename-virtual-slot",
        &[(
            "main.tn",
            "class Base {\n\
             \x20   n: i32,\n\
             \x20   virtual function tag(read self): i32 { return 1; }\n\
             }\n\
             class Mid extends Base {\n\
             \x20   override function tag(read self): i32 { return 2; }\n\
             }\n\
             class Leaf extends Mid {\n\
             \x20   override function tag(read self): i32 { return 3; }\n\
             }\n\
             function main(): void {\n\
             \x20   let b = Base(1);\n\
             \x20   let m = Mid(2);\n\
             \x20   let l = Leaf(3);\n\
             \x20   let x = b.tag();\n\
             \x20   let y = m.tag();\n\
             \x20   let z = l.tag();\n\
             }\n",
        )],
    );
    let all = "tag|tag|tag|tag|tag|tag".to_string();
    for nth in 0..6 {
        let plan = rename(&frontend, &root, at(&frontend, &root, "tag", nth), "label");
        assert_eq!(
            edited_texts(&frontend, &plan),
            vec![("main.tn".to_string(), all.clone())],
            "renaming occurrence {nth}"
        );
    }
    drop(scratch);
}

#[test]
fn a_default_slot_renames_the_default_and_its_calls() {
    let (scratch, root, frontend) = analyze(
        "rename-default-slot",
        &[(
            "main.tn",
            "interface Greeter {\n\
             \x20   function greet(read self): i32 { return 1; }\n\
             }\n\
             struct Polite { n: i32 }\n\
             Polite implements Greeter { }\n\
             function use(read g: Greeter): i32 { return g.greet(); }\n\
             function main(): void {\n\
             \x20   let p = Polite { n: 1 };\n\
             \x20   let x = p.greet();\n\
             \x20   let y = use(p);\n\
             }\n",
        )],
    );
    let plan = rename(
        &frontend,
        &root,
        at(&frontend, &root, "greet", 0),
        "welcome",
    );
    assert_eq!(
        edited_texts(&frontend, &plan),
        vec![("main.tn".to_string(), "greet|greet|greet".to_string())]
    );
    drop(scratch);
}

#[test]
fn a_slot_rename_crosses_modules() {
    let (scratch, _root, frontend) = analyze(
        "rename-slot-modules",
        &[
            (
                "main.tn",
                "import shapes.Shape;\n\
                 struct Square { w: i32 }\n\
                 Square implements Shape {\n\
                 \x20   function area(read self): i32 { return self.w; }\n\
                 }\n\
                 function main(): void {\n\
                 \x20   let s = Square { w: 2 };\n\
                 \x20   let a = s.area();\n\
                 }\n",
            ),
            (
                "shapes.tn",
                "export interface Shape { function area(read self): i32; }\n",
            ),
        ],
    );
    let shapes = scratch.path().join("shapes.tn");
    let plan = rename(
        &frontend,
        &shapes,
        at(&frontend, &shapes, "area", 0),
        "size",
    );
    assert_eq!(
        edited_texts(&frontend, &plan),
        vec![
            ("main.tn".to_string(), "area|area".to_string()),
            ("shapes.tn".to_string(), "area".to_string()),
        ]
    );
    drop(scratch);
}

#[test]
fn interfaces_sharing_one_implementer_rename_together() {
    let (scratch, root, frontend) = analyze(
        "rename-shared-slot",
        &[(
            "main.tn",
            "interface A { function run(read self): i32; }\n\
             interface B { function run(read self): i32; }\n\
             struct S { n: i32 }\n\
             S implements A, B {\n\
             \x20   function run(read self): i32 { return self.n; }\n\
             }\n\
             function useA(read a: A): i32 { return a.run(); }\n\
             function useB(read b: B): i32 { return b.run(); }\n\
             function main(): void { let s = S(7); print(useA(s)); print(useB(s)); }\n",
        )],
    );
    for nth in 0..5 {
        let plan = rename(&frontend, &root, at(&frontend, &root, "run", nth), "walk");
        assert_eq!(
            edited_texts(&frontend, &plan),
            vec![("main.tn".to_string(), "run|run|run|run|run".to_string())],
            "renaming occurrence {nth}"
        );
    }
    drop(scratch);
}

#[test]
fn a_shared_implementer_splits_when_the_option_is_on() {
    let options = AnalysisOptions {
        rename_split_shared_implementers: true,
        ..AnalysisOptions::default()
    };
    let (scratch, root, frontend) = analyze_with(
        "rename-split-shared-slot",
        &[(
            "main.tn",
            "interface A { function run(read self): i32; }\n\
             interface B { function run(read self): i32; }\n\
             struct S { n: i32 }\n\
             S implements A, B {\n\
             \x20   function run(read self): i32 { return self.n; }\n\
             }\n\
             function useA(read a: A): i32 { return a.run(); }\n\
             function useB(read b: B): i32 { return b.run(); }\n\
             function main(): void { let s = S(7); print(useA(s)); print(useB(s)); }\n",
        )],
        options.clone(),
    );
    // Renaming interface A's contract renames A and its dynamic call, leaves B
    // and its call alone, and duplicates the shared implementer: the original
    // keeps `run` for B and the copy takes `walk` for A.
    let plan = rename(&frontend, &root, at(&frontend, &root, "run", 0), "walk");
    let edits = &plan.files[0].edits;
    assert_eq!(edits.len(), 3, "{edits:#?}");
    let duplicated: Vec<_> = edits
        .iter()
        .filter(|edit| edit.text.contains("function walk"))
        .collect();
    assert_eq!(duplicated.len(), 1, "{edits:#?}");
    assert!(duplicated[0].text.contains("function run"), "{edits:#?}");
    assert_eq!(
        edits.iter().filter(|edit| edit.text == "walk").count(),
        2,
        "{edits:#?}"
    );

    // Apply the plan and re-analyze: both interfaces still conform.
    let src = frontend.source_id(&root).expect("source id");
    let original = frontend.sources.file(src).text().to_string();
    let mut edited = original.clone();
    for edit in edits.iter().rev() {
        edited.replace_range(edit.span.lo.to_usize()..edit.span.hi.to_usize(), &edit.text);
    }
    write(&root, &edited);
    let project = Project::new(&root, options);
    let rechecked = project.analyze_frontend(&Overlay::default());
    assert!(
        rechecked.diagnostics.is_empty(),
        "{:?}\n{edited}",
        rechecked.diagnostics
    );
    assert!(
        edited.contains("interface A { function walk(read self): i32; }"),
        "{edited}"
    );
    assert!(
        edited.contains("interface B { function run(read self): i32; }"),
        "{edited}"
    );
    assert!(
        edited.contains("function run(read self): i32 { return self.n; }"),
        "{edited}"
    );
    assert!(
        edited.contains("function walk(read self): i32 { return self.n; }"),
        "{edited}"
    );
    assert!(edited.contains("a.walk()"), "{edited}");
    assert!(edited.contains("b.run()"), "{edited}");

    // The shared implementer itself is ambiguous: select the contract.
    let implementer = at(&frontend, &root, "run", 2);
    let refused = refusal(&frontend, &root, implementer, "walk");
    assert!(
        matches!(refused, RenameRefusal::Unsupported(_)),
        "{refused:?}"
    );
    assert!(frontend.prepare_rename(src, implementer).is_err());
    let contract = frontend
        .prepare_rename(src, at(&frontend, &root, "run", 0))
        .expect("the contract is renameable");
    assert_eq!(contract.name, "run");
    drop(scratch);
}

#[test]
fn a_slot_that_reaches_a_standard_library_interface_is_refused() {
    let (scratch, root, frontend) = analyze(
        "rename-stdlib-slot",
        &[(
            "main.tn",
            "import core.ops;\n\
             struct H { id: i32 }\n\
             H implements ops.Drop {\n\
             \x20   function drop(read self): void { }\n\
             }\n\
             function main(): void { }\n",
        )],
    );
    let refused = refusal(&frontend, &root, at(&frontend, &root, "drop", 0), "release");
    assert_eq!(refused, RenameRefusal::OutsideRootPackage);
    drop(scratch);
}

#[test]
fn a_type_alias_rename_edits_the_declaration_and_its_uses() {
    let (scratch, root, frontend) = analyze(
        "rename-type-alias",
        &[(
            "main.tn",
            "type Number = i32;\n\
             struct Point { x: Number, y: Number }\n\
             function sum(read p: Point): Number { return p.x + p.y; }\n\
             function main(): void {\n\
             \x20   let p = Point { x: 1, y: 2 };\n\
             \x20   let n: Number = sum(p);\n\
             }\n",
        )],
    );
    let declaration = at(&frontend, &root, "Number", 0);
    let plan = rename(&frontend, &root, declaration, "Count");
    assert_eq!(
        edited_texts(&frontend, &plan),
        vec![(
            "main.tn".to_string(),
            "Number|Number|Number|Number|Number".to_string()
        )]
    );

    // A use position resolves to the same alias.
    let use_site = at(&frontend, &root, "Number", 2);
    let plan = rename(&frontend, &root, use_site, "Count");
    assert_eq!(
        edited_texts(&frontend, &plan),
        vec![(
            "main.tn".to_string(),
            "Number|Number|Number|Number|Number".to_string()
        )]
    );
    let src = frontend.source_id(&root).expect("source id");
    let target = frontend
        .prepare_rename(src, use_site)
        .expect("an alias use is renameable");
    assert_eq!(target.name, "Number");
    drop(scratch);
}

#[test]
fn a_type_alias_rename_stays_in_its_module() {
    let (scratch, root, frontend) = analyze(
        "rename-type-alias-module",
        &[
            (
                "main.tn",
                "import lib;\n\
                 type Number = i32;\n\
                 function main(): void { let n: Number = 1; }\n",
            ),
            (
                "lib.tn",
                "type Number = i64;\n\
                 export function size(): Number { return 2; }\n",
            ),
        ],
    );
    let plan = rename(&frontend, &root, at(&frontend, &root, "Number", 0), "Count");
    assert_eq!(
        edited_texts(&frontend, &plan),
        vec![("main.tn".to_string(), "Number|Number".to_string())]
    );
    // The same-name alias of the other module is not a use of this one.
    let lib = scratch.path().join("lib.tn");
    let plan = rename(&frontend, &lib, at(&frontend, &lib, "Number", 0), "Count");
    assert_eq!(
        edited_texts(&frontend, &plan),
        vec![("lib.tn".to_string(), "Number|Number".to_string())]
    );
    drop(scratch);
}

#[test]
fn a_method_rename_crosses_modules() {
    let (scratch, _root, frontend) = analyze(
        "rename-method-module",
        &[
            (
                "main.tn",
                "import lib.Widget;\n\
                 import lib.WidgetMethods;\n\
                 function main(): void {\n\
                 let w = Widget { n: 1 };\n\
                 let x = w.bumped();\n\
                 }\n",
            ),
            (
                "lib.tn",
                "export struct Widget { n: i32 }\n\
                 export extension WidgetMethods for Widget {\n\
                 function bumped(read self): i32 { return self.n; }\n\
                 }\n",
            ),
        ],
    );
    let lib = scratch.path().join("lib.tn");
    let plan = rename(&frontend, &lib, at(&frontend, &lib, "bumped", 0), "next");
    assert_eq!(
        edited_texts(&frontend, &plan),
        vec![
            ("lib.tn".to_string(), "bumped".to_string()),
            ("main.tn".to_string(), "bumped".to_string()),
        ]
    );
    drop(scratch);
}

#[test]
fn a_plain_method_and_an_extension_method_rename() {
    let (scratch, root, frontend) = analyze(
        "rename-methods",
        &[(
            "main.tn",
            "struct Counter { n: i32 }\n\
             extension Counter {\n\
             \x20   function bumped(read self): i32 { return self.n; }\n\
             \x20   function reset(write self): void { self.n = 0; }\n\
             }\n\
             class Plain {\n\
             \x20   n: i32,\n\
             \x20   function area(read self): i32 { return self.n; }\n\
             }\n\
             function main(): void {\n\
             \x20   let c = Counter { n: 1 };\n\
             \x20   let x = c.bumped();\n\
             \x20   c.reset();\n\
             \x20   let p = Plain(2);\n\
             \x20   let a = p.area();\n\
             }\n",
        )],
    );
    let bumped = rename(&frontend, &root, at(&frontend, &root, "bumped", 0), "next");
    assert_eq!(
        edited_texts(&frontend, &bumped),
        vec![("main.tn".to_string(), "bumped|bumped".to_string())]
    );
    let reset = rename(&frontend, &root, at(&frontend, &root, "reset", 1), "clear");
    assert_eq!(
        edited_texts(&frontend, &reset),
        vec![("main.tn".to_string(), "reset|reset".to_string())]
    );
    let area = rename(&frontend, &root, at(&frontend, &root, "area", 1), "size");
    assert_eq!(
        edited_texts(&frontend, &area),
        vec![("main.tn".to_string(), "area|area".to_string())]
    );
    drop(scratch);
}

#[test]
fn the_entry_main_and_extern_names_are_refused() {
    let (scratch, root, frontend) = analyze(
        "rename-entry",
        &[(
            "main.tn",
            "extern(C) function exported(): i32 { return 1; }\n\
             function helper(): i32 { return 2; }\n\
             function main(): void { let x = helper(); }\n",
        )],
    );
    let main = refusal(&frontend, &root, at(&frontend, &root, "main", 0), "start");
    assert!(matches!(main, RenameRefusal::Unsupported(ref kind) if kind.contains("entry")));

    let extern_fn = refusal(
        &frontend,
        &root,
        at(&frontend, &root, "exported", 0),
        "other",
    );
    assert!(matches!(extern_fn, RenameRefusal::Unsupported(ref kind) if kind.contains("external")));

    let helper = rename(&frontend, &root, at(&frontend, &root, "helper", 0), "other");
    let texts = edited_texts(&frontend, &helper);
    assert_eq!(
        texts,
        vec![("main.tn".to_string(), "helper|helper".to_string())]
    );
    drop(scratch);
}

#[test]
fn a_field_of_an_abi_record_is_refused() {
    let (scratch, root, frontend) = analyze(
        "rename-abi-field",
        &[(
            "main.tn",
            "@repr(C)\n\
             struct Pair { x: i32, y: i32 }\n\
             function main(): void { let p = Pair { x: 1, y: 2 }; let v = p.x; }\n",
        )],
    );
    let field = refusal(&frontend, &root, at(&frontend, &root, "x: i32", 0), "first");
    assert!(matches!(field, RenameRefusal::Unsupported(ref kind) if kind.contains("external")));
    drop(scratch);
}

#[test]
fn a_standard_library_declaration_is_outside_the_root_package() {
    let (scratch, root, frontend) = analyze(
        "rename-stdlib",
        &[(
            "main.tn",
            "import alloc.array.Array;\n\
             function main(): void { let xs: Array<i32> = Array<i32>.new(); }\n",
        )],
    );
    let refusal = refusal(
        &frontend,
        &root,
        at(&frontend, &root, "Array<i32>", 0),
        "Buffer",
    );
    assert_eq!(refusal, RenameRefusal::OutsideRootPackage);
    drop(scratch);
}

#[test]
fn a_module_alias_renames_its_declaration_and_qualified_uses() {
    let (scratch, root, frontend) = analyze(
        "rename-module-alias",
        &[
            (
                "main.tn",
                "import lib as m;\nfunction use(read b: m.Name): m.Name { return b; }\n",
            ),
            ("lib.tn", "export struct Name { x: i32 }\n"),
        ],
    );
    let alias = at(&frontend, &root, "as m;", 0) + 3;
    let plan = rename(&frontend, &root, alias, "other");
    assert_eq!(
        edited_texts(&frontend, &plan),
        vec![("main.tn".to_string(), "m|m|m".to_string())]
    );
    // Selecting a qualified use resolves to the same alias declaration.
    let use_position = at(&frontend, &root, "m.Name", 0);
    let src = frontend.source_id(&root).expect("source id");
    let target = frontend.prepare_rename(src, use_position).expect("prepare");
    assert_eq!(target.name, "m");
    let plan = rename(&frontend, &root, use_position, "other");
    assert_eq!(
        edited_texts(&frontend, &plan),
        vec![("main.tn".to_string(), "m|m|m".to_string())]
    );
    drop(scratch);
}

#[test]
fn invalid_and_reserved_names_are_refused_before_any_edit() {
    let (scratch, root, frontend) = analyze(
        "rename-invalid",
        &[(
            "main.tn",
            "function main(): void { let value = 1; let x = value; }\n",
        )],
    );
    let position = at(&frontend, &root, "value", 0);
    for name in ["", "1bad", "with space", "struct"] {
        assert!(
            matches!(
                refusal(&frontend, &root, position, name),
                RenameRefusal::InvalidName(_)
            ),
            "{name}"
        );
    }
    drop(scratch);
}

#[test]
fn a_rename_to_the_same_name_returns_the_same_edits() {
    let (scratch, root, frontend) = analyze(
        "rename-noop",
        &[(
            "main.tn",
            "function main(): void { let value = 1; let x = value; }\n",
        )],
    );
    let position = at(&frontend, &root, "value", 0);
    let plan = rename(&frontend, &root, position, "value");
    let texts = edited_texts(&frontend, &plan);
    assert_eq!(
        texts,
        vec![("main.tn".to_string(), "value|value".to_string())]
    );
    drop(scratch);
}

#[test]
fn declaration_categories_rename_types_functions_and_inherited_fields() {
    let (scratch, root, frontend) = analyze(
        "rename-declarations",
        &[(
            "main.tn",
            "distinct Meters = i32;\n\
             const LIMIT: i32 = 3;\n\
             class Animal { name: i32 }\n\
             class Dog extends Animal { breed: i32 }\n\
             function add(read x: i32): i32 { return x + LIMIT; }\n\
             function main(): void {\n\
             let d = Dog(1, 2);\n\
             let n = d.name;\n\
             let m: Meters = Meters.distinct(2);\n\
             let r = add(1);\n\
             }\n",
        )],
    );

    let meters = rename(&frontend, &root, at(&frontend, &root, "Meters", 0), "Feet");
    let texts = edited_texts(&frontend, &meters);
    assert_eq!(
        texts,
        vec![("main.tn".to_string(), "Meters|Meters|Meters".to_string())],
        "declaration, annotation and distinct constructor"
    );

    let limit = rename(&frontend, &root, at(&frontend, &root, "LIMIT", 0), "CAP");
    let texts = edited_texts(&frontend, &limit);
    assert_eq!(
        texts,
        vec![("main.tn".to_string(), "LIMIT|LIMIT".to_string())]
    );

    let add = rename(&frontend, &root, at(&frontend, &root, "add", 0), "plus");
    let texts = edited_texts(&frontend, &add);
    assert_eq!(
        texts,
        vec![("main.tn".to_string(), "add|add".to_string())],
        "the declaration and the call"
    );

    let name = rename(&frontend, &root, at(&frontend, &root, "name", 0), "label");
    let texts = edited_texts(&frontend, &name);
    assert_eq!(
        texts,
        vec![("main.tn".to_string(), "name|name".to_string())],
        "the base field declaration and the inherited access"
    );
    drop(scratch);
}

#[test]
fn a_dependency_declaration_and_its_use_are_outside_the_root_package() {
    let scratch = Scratch::new("rename-dependency");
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
    write(
        &app.join("dep").join("thing.tn"),
        "export struct Thing { n: i32 }\n",
    );
    let root = app.join("main.tn");
    write(
        &root,
        "import dep.thing.Thing;\nfunction main(): void { let x: Thing = Thing { n: 1 }; }\n",
    );
    let project = Project::new(&root, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );

    let dependency_file = app.join("dep").join("thing.tn");
    let declaration = refusal(
        &frontend,
        &dependency_file,
        at(&frontend, &dependency_file, "Thing", 0),
        "Other",
    );
    assert_eq!(declaration, RenameRefusal::OutsideRootPackage);

    let use_site = refusal(&frontend, &root, at(&frontend, &root, "Thing", 1), "Other");
    assert_eq!(use_site, RenameRefusal::OutsideRootPackage);
    drop(scratch);
}

#[test]
fn an_outside_root_rename_is_opt_in() {
    let scratch = Scratch::new("rename-dependency-opt-in");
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
    let options = AnalysisOptions {
        rename_outside_root_package: true,
        ..AnalysisOptions::default()
    };
    let project = Project::new(&root, options);
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );

    // The dependency declaration, the import path segment and both root uses
    // are one edit set; no edit is refused.
    let plan = rename(
        &frontend,
        &dependency_file,
        at(&frontend, &dependency_file, "Thing", 0),
        "Other",
    );
    assert_eq!(plan.files.len(), 2, "{plan:#?}");
    let declaration = plan
        .files
        .iter()
        .find(|file| file.path.ends_with("thing.tn"))
        .expect("the dependency file");
    assert_eq!(declaration.edits.len(), 1, "{declaration:#?}");
    let root_file = plan
        .files
        .iter()
        .find(|file| file.path.ends_with("main.tn"))
        .expect("the root file");
    assert_eq!(root_file.edits.len(), 3, "{root_file:#?}");
    assert!(root_file.edits.iter().all(|edit| edit.text == "Other"));
    assert_eq!(declaration.edits[0].text, "Other");
    drop(scratch);
}

#[test]
fn an_overload_group_and_its_members_rename() {
    let (scratch, root, frontend) = analyze(
        "rename-overload",
        &[(
            "main.tn",
            "function first(read x: i32): i32 { return x; }\n\
             function second(read x: i64): i64 { return x; }\n\
             function pick = overload { first, second };\n\
             function main(): void {\n\
             \x20   let a = pick(1);\n\
             \x20   let n: i64 = 2;\n\
             \x20   let b = pick(n);\n\
             \x20   let c = first(3);\n\
             }\n",
        )],
    );
    // The group rename edits its declaration and the call sites.
    let group = rename(&frontend, &root, at(&frontend, &root, "pick", 0), "choose");
    assert_eq!(
        edited_texts(&frontend, &group),
        vec![("main.tn".to_string(), "pick|pick|pick".to_string())]
    );
    // A member rename edits its declaration, the group's member list, its
    // direct calls and the group calls that selected it. `pick(n)` selected
    // `second`, so it is untouched.
    let member = rename(
        &frontend,
        &root,
        at(&frontend, &root, "first", 0),
        "initial",
    );
    assert_eq!(
        edited_texts(&frontend, &member),
        vec![("main.tn".to_string(), "first|first|pick|first".to_string())]
    );
    assert_eq!(
        member.files[0]
            .edits
            .iter()
            .map(|edit| edit.text.as_str())
            .collect::<Vec<_>>(),
        vec!["initial", "initial", "initial", "initial"]
    );
    let second = rename(
        &frontend,
        &root,
        at(&frontend, &root, "second", 0),
        "following",
    );
    assert_eq!(
        edited_texts(&frontend, &second),
        vec![("main.tn".to_string(), "second|second|pick".to_string())]
    );

    // References on the member include the group call that selected it; the
    // group list identifier is not a resolved use site.
    let src = frontend.source_id(&root).expect("source id");
    let first = frontend
        .def_at(src, at(&frontend, &root, "first", 0))
        .expect("first member");
    let references = frontend.references(first);
    assert_eq!(references.len(), 2, "{references:?}");
    let texts: Vec<&str> = references
        .iter()
        .map(|site| {
            let file = frontend.sources.file(site.span.src);
            &file.text()[site.span.lo.to_usize()..site.span.hi.to_usize()]
        })
        .collect();
    assert_eq!(texts, vec!["pick", "first"]);
    drop(scratch);
}

#[test]
fn prepare_rename_reports_the_identifier_at_a_declaration_and_a_use() {
    let (scratch, root, frontend) = analyze(
        "prepare-rename-target",
        &[(
            "main.tn",
            "function main(): void {\n\
             let value = 40;\n\
             println(value);\n\
             }\n",
        )],
    );
    let src = frontend.source_id(&root).expect("source id");

    let declaration = at(&frontend, &root, "value", 0);
    let target = frontend
        .prepare_rename(src, declaration)
        .expect("a local declaration is renameable");
    assert_eq!(target.name, "value");
    assert_eq!(
        (target.span.lo.0, target.span.hi.0),
        (declaration, declaration + 5)
    );

    let use_site = at(&frontend, &root, "value", 1);
    let target = frontend
        .prepare_rename(src, use_site)
        .expect("a use is renameable");
    assert_eq!(target.name, "value");
    assert_eq!(
        (target.span.lo.0, target.span.hi.0),
        (use_site, use_site + 5)
    );
    drop(scratch);
}

#[test]
fn prepare_rename_accepts_exactly_the_positions_rename_accepts() {
    let (scratch, root, frontend) = analyze(
        "prepare-rename-parity",
        &[(
            "main.tn",
            "class S { x: i32, virtual function bump(read self): i32 { return self.x; } }\n\
             class Plain { n: i32, function area(read self): i32 { return self.n; } }\n\
             function main(): void { let p = Plain(1); let a = p.area(); }\n",
        )],
    );
    let src = frontend.source_id(&root).expect("source id");

    // A virtual slot is accepted by both, and prepare reports its name.
    let method = at(&frontend, &root, "bump", 0);
    let target = frontend
        .prepare_rename(src, method)
        .expect("a virtual slot is renameable");
    assert_eq!(target.name, "bump");
    let plan = rename(&frontend, &root, method, "nudge");
    assert_eq!(
        edited_texts(&frontend, &plan),
        vec![("main.tn".to_string(), "bump".to_string())]
    );

    // The entry point is refused by both.
    let entry = at(&frontend, &root, "main", 0);
    assert_eq!(
        frontend.prepare_rename(src, entry).expect_err("refused"),
        refusal(&frontend, &root, entry, "start")
    );

    // A supported position is accepted by both.
    let field = at(&frontend, &root, "x", 0);
    let target = frontend.prepare_rename(src, field).expect("field");
    assert_eq!(target.name, "x");
    let _plan = rename(&frontend, &root, field, "y");

    // A plain method is accepted by both.
    let method = at(&frontend, &root, "area", 0);
    let target = frontend.prepare_rename(src, method).expect("plain method");
    assert_eq!(target.name, "area");
    let _plan = rename(&frontend, &root, method, "size");
    drop(scratch);
}

#[test]
fn a_cross_module_overload_call_is_a_reference_but_keeps_the_group_name() {
    let (scratch, root, frontend) = analyze(
        "rename-overload-cross-module",
        &[
            (
                "main.tn",
                "import lib.pick;\n\
                 function main(): void { let a = pick(1); let n: i64 = 2; let b = pick(n); }\n",
            ),
            (
                "lib.tn",
                "export function first(read x: i32): i32 { return x; }\n\
                 export function second(read x: i64): i64 { return x; }\n\
                 export function pick = overload { first, second };\n",
            ),
        ],
    );
    let lib = scratch.path().join("lib.tn");
    let first_at = at(&frontend, &lib, "first", 0);
    let plan = rename(&frontend, &lib, first_at, "initial");
    // `first` is private to `lib`; a caller can only use the exported group.
    // The rename edits the declaration and the group list, not `pick(1)`.
    assert_eq!(
        edited_texts(&frontend, &plan),
        vec![("lib.tn".to_string(), "first|first".to_string())]
    );

    // The group call is still a reference to the selected member, so the
    // editor lists it (without offering a direct-name edit).
    let src = frontend.source_id(&lib).expect("lib source");
    let first = frontend.def_at(src, first_at).expect("first member");
    let references = frontend.references(first);
    assert_eq!(references.len(), 1, "{references:?}");
    let site = &references[0];
    let main_src = frontend.source_id(&root).expect("main source");
    assert_eq!(site.span.src, main_src);
    let file = frontend.sources.file(site.span.src);
    assert_eq!(
        &file.text()[site.span.lo.to_usize()..site.span.hi.to_usize()],
        "pick"
    );
    drop(scratch);
}
