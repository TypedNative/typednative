//! File-operation query tests (Phase 56 rev 45).

use analysis::{AnalysisOptions, Overlay, Project};
use test_support::scratch::Scratch;

fn analyze(tag: &str, files: &[(&str, &str)]) -> (Scratch, std::path::PathBuf, analysis::Frontend) {
    let scratch = Scratch::new(tag);
    let root = scratch.path().join("main.tn");
    for (path, text) in files {
        let path = scratch.path().join(path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, text).unwrap();
    }
    let project = Project::new(&root, AnalysisOptions::default());
    let frontend = project.analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    (scratch, root, frontend)
}

#[test]
fn moving_a_module_rewrites_its_import_paths() {
    let (scratch, root, frontend) = analyze(
        "file-ops-module-move",
        &[
            (
                "main.tn",
                "import render.camera;\n\
                 import render.camera.Camera;\n\
                 function main(): void { camera.draw(); let c = Camera { x: 1 }; }\n",
            ),
            (
                "render/camera.tn",
                "export struct Camera { x: i32 }\n\
                 export function draw(): void { }\n",
            ),
        ],
    );
    let old = scratch.path().join("render/camera.tn");
    let new = scratch.path().join("render/optics.tn");
    let plan = frontend.module_move_plan(&old, &new);
    assert_eq!(plan.files.len(), 1, "{plan:?}");
    assert_eq!(plan.files[0].path, analysis::normalize_path(&root));
    assert_eq!(plan.files[0].edits.len(), 2, "{plan:?}");
    for edit in &plan.files[0].edits {
        assert_eq!(edit.text, "render.optics");
        let src = frontend.source_id(&root).expect("source");
        let file = frontend.sources.file(src);
        assert_eq!(
            &file.text()[edit.span.lo.0 as usize..edit.span.hi.0 as usize],
            "render.camera"
        );
    }

    // A file outside the module root and an unknown module produce no edit.
    let outside = scratch.path().join("..").join("outside.tn");
    assert!(frontend.module_move_plan(&old, &outside).files.is_empty());
    assert!(frontend
        .module_move_plan(&scratch.path().join("missing.tn"), &new)
        .files
        .is_empty());
}

#[test]
fn moving_a_folder_rewrites_nested_modules_without_matching_sibling_prefixes() {
    let (scratch, root, frontend) = analyze(
        "file-ops-folder-move",
        &[
            ("main.tn", "import render.camera;\nimport render.deep.light;\nimport renderer.other;\nfunction main(): void { camera.draw(); light.draw(); other.draw(); }\n"),
            ("render/camera.tn", "export function draw(): void { }\n"),
            ("render/deep/light.tn", "export function draw(): void { }\n"),
            ("renderer/other.tn", "export function draw(): void { }\n"),
        ],
    );
    let plan = frontend.module_move_plan(
        &scratch.path().join("render"),
        &scratch.path().join("graphics/new"),
    );
    assert_eq!(plan.files.len(), 1, "{plan:?}");
    assert_eq!(plan.files[0].path, analysis::normalize_path(&root));
    let replacements: Vec<_> = plan.files[0]
        .edits
        .iter()
        .map(|edit| edit.text.as_str())
        .collect();
    assert_eq!(
        replacements,
        ["graphics.new.camera", "graphics.new.deep.light"]
    );
}

fn aliased_project(tag: &str, source: &str) -> (Scratch, std::path::PathBuf, analysis::Frontend) {
    analyze(
        tag,
        &[
            ("package.tn.json", r#"{"name":"app","version":"0.1.0"}"#),
            ("main.tn", source),
            ("lib/sub/camera.tn", "export struct Camera { value: i32 }\n"),
            (
                "build.tn",
                "import std.build;\n\
                export function build(write b: build.Context) {\n\
                    let app = b.executable(\"app\", b.source(\"main.tn\"));\n\
                    app.namespace_path(\"tools\", \"lib\");\n\
                    app.namespace_path(\"aux\", \"lib\");\n\
                    app.namespace_path(\"narrow\", \"lib/sub\");\n\
                }\n",
            ),
        ],
    )
}

fn apply_plan(plan: &analysis::RenamePlan) {
    for file in &plan.files {
        let mut text = std::fs::read_to_string(&file.path).unwrap();
        for edit in file.edits.iter().rev() {
            text.replace_range(edit.span.lo.to_usize()..edit.span.hi.to_usize(), &edit.text);
        }
        std::fs::write(&file.path, text).unwrap();
    }
}

#[test]
fn moving_a_module_preserves_each_alias_of_the_same_module_identity() {
    let (scratch, root, frontend) = aliased_project(
        "file-ops-shared-aliases",
        "import tools.sub.camera.Camera as First;\n\
         import aux.sub.camera.Camera as Second;\n\
         function main(): void { let a = First(1); let b = Second(2); }\n",
    );
    let graph = frontend
        .data
        .as_ref()
        .unwrap()
        .module_graph
        .as_ref()
        .unwrap();
    let module = |name: &str| {
        graph
            .by_path
            .iter()
            .find_map(|(path, module)| (path.to_string() == name).then_some(*module))
            .unwrap()
    };
    assert_eq!(module("tools.sub.camera"), module("aux.sub.camera"));
    let old = scratch.path().join("lib/sub/camera.tn");
    let new = scratch.path().join("lib/sub/optics.tn");
    let plan = frontend.module_move_plan(&old, &new);
    assert_eq!(plan.files.len(), 1, "{plan:?}");
    assert_eq!(plan.files[0].path, analysis::normalize_path(&root));
    assert_eq!(
        plan.files[0]
            .edits
            .iter()
            .map(|edit| edit.text.as_str())
            .collect::<Vec<_>>(),
        ["tools.sub.optics", "aux.sub.optics"]
    );
    apply_plan(&plan);
    std::fs::rename(&old, &new).unwrap();
    let again =
        Project::new(&root, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
    assert!(!again.has_errors(), "{:?}", again.diagnostics);
}

#[test]
fn relocation_rejects_a_destination_outside_the_imports_selected_root() {
    let (scratch, root, frontend) = aliased_project(
        "file-ops-selected-alias-root",
        "import tools.sub.camera.Camera as Wide;\n\
         import narrow.camera.Camera as Narrow;\n\
         function main(): void { let a = Wide(1); let b = Narrow(2); }\n",
    );
    let old = scratch.path().join("lib/sub/camera.tn");
    let plan = frontend.module_move_plan(&old, &scratch.path().join("lib/optics.tn"));
    assert_eq!(plan.files.len(), 1, "{plan:?}");
    assert_eq!(plan.files[0].path, analysis::normalize_path(&root));
    assert_eq!(plan.files[0].edits.len(), 1, "{plan:?}");
    assert_eq!(plan.files[0].edits[0].text, "tools.optics");
    let text = &frontend
        .sources
        .file(frontend.source_id(&root).unwrap())
        .text();
    let edit = &plan.files[0].edits[0];
    assert_eq!(
        &text[edit.span.lo.to_usize()..edit.span.hi.to_usize()],
        "tools.sub.camera"
    );
    assert!(frontend
        .module_move_plan(&old, &scratch.path().join("outside.tn"))
        .files
        .is_empty());
    assert!(frontend
        .module_move_plan(&old, &scratch.path().join("lib/sub/optics.txt"))
        .files
        .is_empty());
}

#[test]
fn a_batch_uses_the_most_specific_move_without_changing_import_aliases() {
    let (scratch, root, frontend) = aliased_project(
        "file-ops-alias-nested-batch",
        "import tools.sub.camera.Camera as First;\n\
         import aux.sub.camera.Camera as Second;\n\
         function main(): void { let a = First(1); let b = Second(2); }\n",
    );
    let plan = frontend.module_moves_plan(&[
        (
            scratch.path().join("lib/sub"),
            scratch.path().join("lib/new"),
        ),
        (
            scratch.path().join("lib/sub/camera.tn"),
            scratch.path().join("lib/override/optics.tn"),
        ),
    ]);
    assert_eq!(plan.files.len(), 1, "{plan:?}");
    assert_eq!(plan.files[0].path, analysis::normalize_path(&root));
    assert_eq!(
        plan.files[0]
            .edits
            .iter()
            .map(|edit| edit.text.as_str())
            .collect::<Vec<_>>(),
        ["tools.override.optics", "aux.override.optics"]
    );
}

#[test]
fn a_plain_named_product_source_cannot_receive_module_move_edits() {
    use resolve::loader::{FsModuleLoader, SourceOwner};
    let (scratch, root, mut frontend) = analyze(
        "file-ops-product-importer",
        &[
            (
                "main.tn",
                "import products.caller;\nfunction main(): void { caller.run(); }\n",
            ),
            (
                "products/caller.tn",
                "import local.camera.Camera;\nexport function run(): void { let c = Camera(1); }\n",
            ),
            ("local/camera.tn", "export struct Camera { value: i32 }\n"),
        ],
    );
    let old = scratch.path().join("local/camera.tn");
    let new = scratch.path().join("local/optics.tn");
    assert_eq!(frontend.module_move_plan(&old, &new).files.len(), 1);
    let mut loader = FsModuleLoader::new(analysis::normalize_path(scratch.path()))
        .with_source_owner(SourceOwner::Package(pkg::graph::PackageInstanceId(0)))
        .with_root(
            "products",
            analysis::normalize_path(&scratch.path().join("products")),
        )
        .with_root_owner(
            "products",
            SourceOwner::Product {
                package: pkg::graph::PackageInstanceId(0),
                product: 0,
            },
        );
    let src = frontend.source_id(&root).unwrap();
    let discovered = resolve::loader::discover(&mut loader, &mut frontend.sources, src);
    assert!(
        discovered.diagnostics.is_empty(),
        "{:?}",
        discovered.diagnostics
    );
    let graph = discovered.graph;
    let product = graph
        .modules
        .iter()
        .find(|module| module.path.to_string() == "products.caller")
        .unwrap()
        .source;
    assert!(!frontend
        .sources
        .file(product)
        .name()
        .contains(".tn-generated"));
    let imports = graph
        .modules
        .iter()
        .flat_map(|module| module.imports.iter().cloned())
        .collect();
    let data = frontend.data.as_mut().unwrap();
    data.resolution.imports = imports;
    data.module_graph = Some(graph);
    assert!(frontend.source_is_read_only(product));
    assert!(
        frontend.module_move_plan(&old, &new).files.is_empty(),
        "a product importer must not be edited"
    );
    assert!(
        frontend
            .module_move_plan(
                &scratch.path().join("products/caller.tn"),
                &scratch.path().join("products/other.tn")
            )
            .files
            .is_empty(),
        "a product source must not be relocated"
    );
}

#[test]
fn a_generated_path_cannot_be_a_module_move_target_even_with_a_local_provider() {
    let (scratch, _, frontend) = analyze(
        "file-ops-generated-target",
        &[
            ("package.tn.json", r#"{"name":"app","version":"0.1.0"}"#),
            (
                "main.tn",
                "import cache.camera.Camera;\nfunction main(): void { let c = Camera(1); }\n",
            ),
            (
                ".tn-generated/camera.tn",
                "export struct Camera { value: i32 }\n",
            ),
            (
                "build.tn",
                "import std.build;\n\
                export function build(write b: build.Context) {\n\
                    let app = b.executable(\"app\", b.source(\"main.tn\"));\n\
                    app.namespace_path(\"cache\", \".tn-generated\");\n\
                }\n",
            ),
        ],
    );
    let old = scratch.path().join(".tn-generated/camera.tn");
    let src = frontend.source_id(&old).unwrap();
    assert!(frontend.source_is_read_only(src));
    let plan = frontend.module_move_plan(&old, &scratch.path().join(".tn-generated/optics.tn"));
    assert!(plan.files.is_empty(), "read-only target: {plan:?}");
}

#[test]
fn same_filename_products_do_not_hide_any_editable_package_identity() {
    use resolve::loader::{FsModuleLoader, SourceOwner};
    use resolve::modules::ModulePath;

    let (scratch, root, mut frontend) = analyze(
        "file-ops-shared-provider-path",
        &[
            ("main.tn", "function main(): void {}\n"),
            ("shared/camera.tn", "export struct Camera { value: i32 }\n"),
        ],
    );
    let old = scratch.path().join("shared/camera.tn");
    let new = scratch.path().join("shared/optics.tn");
    for caller in [
        "import product.camera as generated; import first.camera as one; import second.camera as two;\n",
        "import second.camera as two; import first.camera as one; import product.camera as generated;\n",
    ] {
        let src = frontend.sources.add(root.to_string_lossy().into_owned(), caller);
        let mut loader = FsModuleLoader::new(scratch.path())
            .with_source_owner(SourceOwner::Package(pkg::graph::PackageInstanceId(0)))
            .with_root("product", scratch.path().join("shared"))
            .with_root_owner(
                "product",
                SourceOwner::Product {
                    package: pkg::graph::PackageInstanceId(0),
                    product: 0,
                },
            )
            .with_root("first", scratch.path().join("shared"))
            .with_root_owner("first", SourceOwner::Package(pkg::graph::PackageInstanceId(1)))
            .with_root("second", scratch.path().join("shared"))
            .with_root_owner("second", SourceOwner::Package(pkg::graph::PackageInstanceId(2)));
        let discovered = resolve::loader::discover(&mut loader, &mut frontend.sources, src);
        assert!(discovered.diagnostics.is_empty(), "{:?}", discovered.diagnostics);
        let graph = discovered.graph;
        let sources: Vec<_> = ["product", "first", "second"]
            .iter()
            .map(|name| {
                let path = ModulePath::new([symbol::sym(name), symbol::sym("camera")]);
                graph.get(graph.module_for(&path).unwrap()).source
            })
            .collect();
        assert_ne!(sources[0], sources[1]);
        assert_ne!(sources[1], sources[2]);
        let data = frontend.data.as_mut().unwrap();
        data.reachable_sources = graph.modules.iter().map(|module| module.source).collect();
        data.resolution.imports = graph.modules.iter().flat_map(|module| module.imports.iter().cloned()).collect();
        data.module_graph = Some(graph);
        assert!(frontend.source_is_read_only(sources[0]));
        assert!(!frontend.source_is_read_only(sources[1]));
        assert!(!frontend.source_is_read_only(sources[2]));
        assert!(sources[1..].contains(&frontend.source_id(&old).unwrap()));

        let plan = frontend.module_move_plan(&old, &new);
        assert_eq!(plan.files.len(), 1, "{caller}\n{plan:?}");
        assert_eq!(plan.files[0].path, analysis::normalize_path(&root));
        let mut edits: Vec<_> = plan.files[0].edits.iter().map(|edit| {
            (&caller[edit.span.lo.to_usize()..edit.span.hi.to_usize()], edit.text.as_str())
        }).collect();
        edits.sort();
        assert_eq!(edits, [("first.camera", "first.optics"), ("second.camera", "second.optics")]);
        assert!(frontend.module_move_plan(&old, &scratch.path().join("outside.tn")).files.is_empty());
    }
}
