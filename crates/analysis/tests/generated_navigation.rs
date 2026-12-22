//! Read-only navigation uses the actual checked generated/embedded text.
use analysis::{AnalysisOptions, Frontend, LinkTarget, Overlay, Project};
use test_support::scratch::Scratch;

fn generated(tag: &str) -> (Scratch, Frontend) {
    let scratch = Scratch::new(tag);
    std::fs::create_dir_all(scratch.path().join("src")).unwrap();
    std::fs::write(
        scratch.path().join("package.tn.json"),
        "{\"name\":\"app\",\"version\":\"0.1.0\"}",
    )
    .unwrap();
    std::fs::write(
        scratch.path().join("mathx.h"),
        "typedef struct Point { int x; int y; } Point;\nint add(int a, int b);\n",
    )
    .unwrap();
    let path = scratch.path().join("src/main.tn");
    std::fs::write(&path,
        "import c \"mathx.h\" as mathx;\nimport mathx as mx;\nfunction main(): void { let x = mx.add(1, 2); }\n").unwrap();
    let frontend =
        Project::new(path, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    (scratch, frontend)
}

#[test]
fn a_generated_module_link_is_read_only() {
    let (_scratch, frontend) = generated("generated-link");
    let root = frontend
        .sources
        .files()
        .find(|file| file.name().ends_with("main.tn"))
        .unwrap();
    let links = frontend.document_links(root.id());
    assert!(
        links.iter().any(|link| matches!(&link.target,
        Some(LinkTarget::Virtual(uri)) if uri.starts_with("typednative-generated:/"))),
        "{links:?}"
    );
}

fn virtual_uri(frontend: &Frontend, src: analysis::SourceId) -> String {
    match frontend
        .navigation_source(src)
        .expect("readable navigation source")
    {
        LinkTarget::Virtual(uri) => uri,
        target => panic!("expected read-only document, got {target:?}"),
    }
}

#[test]
fn generated_declarations_references_and_calls_use_the_readable_snapshot() {
    let (_scratch, mut frontend) = generated("generated-snapshot");
    let root = frontend
        .sources
        .files()
        .find(|file| file.name().ends_with("main.tn"))
        .unwrap();
    let src = root.id();
    let byte = root.text().find("add(1").unwrap() as u32;
    let def = frontend
        .def_at(src, byte)
        .expect("generated add definition");
    let declaration = frontend
        .declaration_span(def)
        .expect("real declaration span");
    let uri = virtual_uri(&frontend, declaration.src);
    let content = frontend
        .virtual_source(&uri)
        .expect("generated source text");
    assert_eq!(
        &content[declaration.lo.to_usize()..declaration.hi.to_usize()],
        "add"
    );
    assert_eq!(frontend.navigation_source_id(&uri), Some(declaration.src));
    assert_eq!(frontend.navigation_span(declaration), Some(declaration));
    assert!(frontend
        .references(def)
        .iter()
        .any(|site| site.span.src == src && site.span.lo.0 == byte));
    let calls = frontend.prepare_call_hierarchy(declaration.src, declaration.lo.0);
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_eq!(calls[0].name, "add");
    assert_eq!(
        frontend.navigation_span(calls[0].range),
        Some(calls[0].range)
    );
    let incoming = frontend.incoming_calls(&calls[0].data);
    assert!(incoming.iter().any(|call| call.entry.name == "main"));
    let main = frontend.prepare_call_hierarchy(
        src,
        frontend.sources.file(src).text().find("main()").unwrap() as u32,
    );
    assert!(frontend
        .outgoing_calls(&main[0].data)
        .iter()
        .any(|call| call.entry.name == "add"));
    let point = frontend
        .data
        .as_ref()
        .unwrap()
        .defs
        .iter()
        .find(|def| def.name.as_ref() == "Point" && def.kind == analysis::DefKind::Struct)
        .expect("generated Point type");
    let point = frontend
        .prepare_type_hierarchy(point.name_span.src, point.name_span.lo.0)
        .expect("generated type hierarchy");
    assert_eq!(point.name, "Point");
    assert!(frontend
        .virtual_source(&virtual_uri(&frontend, point.name_span.src))
        .unwrap()
        .contains("struct Point"));
    frontend.options.rename_outside_root_package = true;
    assert!(frontend
        .rename_plan(declaration.src, declaration.lo.0, "sum")
        .is_err());
    // Content is served from the checked SourceMap, even after the cache file changes.
    let generated_path = frontend.sources.file(declaration.src).name().to_string();
    std::fs::write(generated_path, "stale disk contents").unwrap();
    assert_eq!(
        frontend.virtual_source(&uri).as_deref(),
        Some(content.as_str())
    );
}

#[test]
fn embedded_type_hierarchy_and_references_round_trip_to_exact_source_positions() {
    let scratch = Scratch::new("stdlib-generated-navigation");
    let root = scratch.path().join("main.tn");
    std::fs::write(&root, "import core.cmp.Equatable;\ninterface Local extends Equatable {}\nfunction main(): void {}\n").unwrap();
    let mut frontend =
        Project::new(&root, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
    assert!(
        frontend.diagnostics.is_empty(),
        "{:?}",
        frontend.diagnostics
    );
    let src = frontend.source_id(&root).unwrap();
    let byte = frontend
        .sources
        .file(src)
        .text()
        .rfind("Equatable")
        .unwrap() as u32;
    let def = frontend.def_at(src, byte).expect("Equatable definition");
    let declaration = frontend.declaration_span(def).unwrap();
    let uri = virtual_uri(&frontend, declaration.src);
    assert_eq!(uri, "typednative-stdlib:/core.cmp");
    let content = frontend.virtual_source(&uri).unwrap();
    assert_eq!(
        &content[declaration.lo.to_usize()..declaration.hi.to_usize()],
        "Equatable"
    );
    assert_eq!(frontend.navigation_source_id(&uri), Some(declaration.src));
    let entry = frontend
        .prepare_type_hierarchy(declaration.src, declaration.lo.0)
        .unwrap();
    assert_eq!(entry.name, "Equatable");
    assert_eq!(frontend.navigation_span(entry.name_span), Some(declaration));
    for child in frontend.type_hierarchy_subtypes(entry.definition) {
        assert!(frontend.navigation_span(child.name_span).is_some());
    }
    assert!(frontend
        .references(def)
        .iter()
        .any(|site| site.span.src == src));
    frontend.options.rename_outside_root_package = true;
    assert!(frontend
        .rename_plan(declaration.src, declaration.lo.0, "Comparable")
        .is_err());
    assert!(frontend
        .virtual_source("typednative-stdlib:/alloc.array")
        .unwrap()
        .contains("struct Array"));
}

#[test]
fn navigation_rejects_unloaded_sources_and_invalid_ranges() {
    let (_scratch, mut frontend) = generated("generated-invalid");
    let unknown = frontend
        .sources
        .add("<unused>", "unreachable text".to_string());
    assert!(frontend.navigation_source(unknown).is_none());
    assert!(frontend
        .navigation_source_id("typednative-generated:/deadbeef")
        .is_none());
    assert!(frontend
        .virtual_source("typednative-generated:/../../package.tn.json")
        .is_none());
    assert!(frontend.virtual_source("file:///package.tn.json").is_none());
    let src = frontend
        .sources
        .files()
        .find(|file| file.name().ends_with("main.tn"))
        .unwrap()
        .id();
    for (lo, hi) in [(0, 0), (3, 1), (0, u32::MAX)] {
        assert!(frontend
            .navigation_span(analysis::Span {
                src,
                lo: analysis::BytePos(lo),
                hi: analysis::BytePos(hi)
            })
            .is_none());
    }
    let builtin = frontend
        .data
        .as_ref()
        .unwrap()
        .defs
        .iter()
        .find(|def| def.kind == analysis::DefKind::BuiltinFn)
        .unwrap();
    assert!(frontend.declaration_span(builtin.id).is_none());
}

#[test]
fn the_injected_prelude_is_a_readable_synthetic_document() {
    let (_scratch, frontend) = generated("generated-prelude");
    let file = frontend
        .sources
        .files()
        .find(|file| file.name() == "<prelude>")
        .expect("actual injected source");
    let uri = virtual_uri(&frontend, file.id());
    assert_eq!(frontend.virtual_source(&uri).as_deref(), Some(file.text()));
    assert_eq!(frontend.navigation_source_id(&uri), Some(file.id()));
    let method = frontend
        .data
        .as_ref()
        .unwrap()
        .defs
        .iter()
        .find(|def| def.name_span.src == file.id() && def.kind == analysis::DefKind::Method)
        .expect("injected method declaration");
    let declaration = frontend.declaration_span(method.id).unwrap();
    assert_eq!(
        &file.text()[declaration.lo.to_usize()..declaration.hi.to_usize()],
        method.name.as_ref()
    );
    let item = frontend.prepare_call_hierarchy(file.id(), declaration.lo.0);
    assert!(!item.is_empty());
}

#[test]
fn distinct_product_sources_at_one_filename_keep_exact_navigation_identity() {
    use resolve::loader::{FsModuleLoader, SourceOwner};
    use resolve::modules::ModulePath;
    let (scratch, mut frontend) = generated("generated-distinct-products");
    let shared = scratch.path().join("product-output/shared");
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::write(shared.join("value.tn"), "export struct Value {}\n").unwrap();
    let root = frontend.sources.add(
        scratch
            .path()
            .join("owners.tn")
            .to_string_lossy()
            .into_owned(),
        "import a.value as left; import b.value as right; import c.value as ordinary;\n",
    );
    let mut loader = FsModuleLoader::new(scratch.path())
        .with_root("a", &shared)
        .with_root_owner(
            "a",
            SourceOwner::Product {
                package: pkg::graph::PackageInstanceId(0),
                product: 0,
            },
        )
        .with_root("b", &shared)
        .with_root_owner(
            "b",
            SourceOwner::Product {
                package: pkg::graph::PackageInstanceId(0),
                product: 1,
            },
        )
        .with_root("c", &shared)
        .with_root_owner("c", SourceOwner::Package(pkg::graph::PackageInstanceId(1)));
    let discovered = resolve::loader::discover(&mut loader, &mut frontend.sources, root);
    assert!(
        discovered.diagnostics.is_empty(),
        "{:?}",
        discovered.diagnostics
    );
    let source = |name: &str| {
        let path = ModulePath::new([symbol::sym(name), symbol::sym("value")]);
        discovered
            .graph
            .get(discovered.graph.module_for(&path).unwrap())
            .source
    };
    let (a, b, ordinary) = (source("a"), source("b"), source("c"));
    assert_ne!(a, b, "the real loader preserves distinct product owners");
    assert_eq!(
        frontend.sources.file(a).name(),
        frontend.sources.file(b).name()
    );
    frontend
        .data
        .as_mut()
        .unwrap()
        .reachable_sources
        .extend([a, b, ordinary]);
    frontend.data.as_mut().unwrap().module_graph = Some(discovered.graph.clone());
    assert!(!frontend.source_is_read_only(ordinary));
    assert!(matches!(
        frontend.navigation_source(ordinary),
        Some(LinkTarget::File(_))
    ));
    assert_eq!(
        frontend.source_id(std::path::Path::new(frontend.sources.file(ordinary).name())),
        Some(ordinary),
        "canonical file document chooses its ordinary Package identity"
    );
    let (left, right) = (virtual_uri(&frontend, a), virtual_uri(&frontend, b));
    assert_ne!(
        left, right,
        "navigation must not collapse provider-owned sources by filename"
    );
    for (uri, src) in [(&left, a), (&right, b)] {
        assert_eq!(frontend.navigation_source_id(uri), Some(src));
        assert_eq!(
            frontend.virtual_source(uri).as_deref(),
            Some(frontend.sources.file(src).text())
        );
        let span = discovered
            .asts
            .iter()
            .flat_map(|ast| &ast.items)
            .find_map(|item| match item.unexport() {
                ast::Item::Struct(decl) if decl.name_span.src == src => Some(decl.name_span),
                _ => None,
            })
            .unwrap();
        assert_eq!(frontend.navigation_span(span), Some(span));
        assert_eq!(
            &frontend.virtual_source(uri).unwrap()[span.lo.to_usize()..span.hi.to_usize()],
            "Value"
        );
    }
}

fn compiler_product_fixture(
    tag: &str,
    action_only: bool,
) -> (Scratch, std::path::PathBuf, Frontend) {
    let scratch = Scratch::new(tag);
    let path = scratch.path().join("main.tn");
    let text = if action_only {
        std::fs::write(
            scratch.path().join("lib.tn"),
            "export struct Thing {}\nexport function widget(): i32 { return 1; }\n",
        )
        .unwrap();
        "import lib.Thing;\nfunction main(): void { let x = widget(); }\n"
    } else {
        "@repp(C)\nstruct Pair { x: i32 }\nfunction main(): void { let value: i32 = 1; print(value); }\n"
    };
    std::fs::write(&path, text).unwrap();
    let mut frontend =
        Project::new(&path, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
    frontend.options.rename_outside_root_package = true;
    (scratch, path, frontend)
}

fn rediscover_as_product(frontend: &mut Frontend, path: &std::path::Path) -> analysis::SourceId {
    let src = frontend.source_id(path).unwrap();
    let mut loader = resolve::loader::FsModuleLoader::new(path.parent().unwrap())
        .with_source_owner(resolve::loader::SourceOwner::Product {
            package: pkg::graph::PackageInstanceId(0),
            product: 0,
        });
    let mut discovered = resolve::loader::discover(&mut loader, &mut frontend.sources, src);
    assert!(
        discovered.diagnostics.is_empty(),
        "{:?}",
        discovered.diagnostics
    );
    let old = frontend
        .data
        .as_ref()
        .and_then(|data| data.module_graph.as_ref())
        .or_else(|| {
            frontend
                .actions
                .as_ref()
                .and_then(|actions| actions.module_graph.as_ref())
        });
    // Preserve checked export records while exercising actual provider provenance.
    if let Some(old) = old {
        for module in &mut discovered.graph.modules {
            if let Some(id) = old.module_for(&module.path) {
                module.exports = old.get(id).exports.clone();
            }
        }
    }
    if let Some(data) = frontend.data.as_mut() {
        data.module_graph = Some(discovered.graph);
    } else {
        frontend.actions.as_mut().unwrap().module_graph = Some(discovered.graph);
    }
    src
}

fn diagnostic_actions(frontend: &Frontend, code: &str) -> Vec<analysis::CodeActionCandidate> {
    let diagnostic = frontend
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == code)
        .unwrap();
    let span = diagnostic
        .labels
        .iter()
        .find(|label| label.primary)
        .unwrap()
        .span;
    frontend.code_actions(span.src, span.lo.0, diagnostic, span)
}

#[test]
fn compiler_rename_and_prepare_refuse_plain_named_products_with_outside_root_opt_in() {
    let (_scratch, path, mut frontend) =
        compiler_product_fixture("generated-compiler-rename", false);
    let src = frontend.source_id(&path).unwrap();
    let byte = frontend.sources.file(src).text().rfind("value").unwrap() as u32;
    assert!(
        frontend.rename_plan(src, byte, "renamed").is_ok(),
        "ordinary Package control remains editable"
    );
    assert!(frontend.prepare_rename(src, byte).is_ok());
    let product = rediscover_as_product(&mut frontend, &path);
    assert!(frontend.source_is_read_only(product));
    assert!(
        matches!(
            frontend.navigation_source(product),
            Some(LinkTarget::Virtual(_))
        ),
        "plain-named Product input is still a virtual navigation target"
    );
    assert!(matches!(
        frontend.rename_plan(product, byte, "renamed"),
        Err(analysis::RenameRefusal::NoSource)
    ));
    assert!(matches!(
        frontend.prepare_rename(product, byte),
        Err(analysis::RenameRefusal::NoSource)
    ));
}

#[test]
fn compiler_quickfix_refuses_plain_named_product_edits() {
    let (_scratch, path, mut frontend) =
        compiler_product_fixture("generated-compiler-actions", false);
    assert!(
        !diagnostic_actions(&frontend, "W3201").is_empty(),
        "ordinary Package control has a real attribute fix"
    );
    rediscover_as_product(&mut frontend, &path);
    assert!(diagnostic_actions(&frontend, "W3201").is_empty());
}

#[test]
fn compiler_action_only_frontend_keeps_product_provenance_after_resolve_error() {
    let (_scratch, path, mut frontend) =
        compiler_product_fixture("generated-compiler-action-only", true);
    assert!(frontend.data.is_none());
    assert!(frontend.actions.is_some());
    assert!(
        !diagnostic_actions(&frontend, "E0201").is_empty(),
        "ordinary unresolved-name control has a real import fix"
    );
    let product = rediscover_as_product(&mut frontend, &path);
    assert!(
        frontend.source_is_read_only(product),
        "action-only module graph retains the provider"
    );
    assert!(diagnostic_actions(&frontend, "E0201").is_empty());
}

#[test]
fn generated_root_proof_is_readonly_without_a_product_owner_or_filename_marker() {
    let scratch = Scratch::new("generated-provider-proof");
    std::fs::create_dir_all(scratch.path().join("shared")).unwrap();
    std::fs::write(
        scratch.path().join("shared/value.tn"),
        "export struct Value {}\n",
    )
    .unwrap();
    let path = scratch.path().join("main.tn");
    std::fs::write(&path, "import shared.value;\nfunction main(): void {}\n").unwrap();
    let mut frontend =
        Project::new(&path, AnalysisOptions::default()).analyze_frontend(&Overlay::default());
    let root = frontend.source_id(&path).unwrap();
    let mut loader = resolve::loader::FsModuleLoader::new(scratch.path())
        .with_generated_root("shared", scratch.path().join("shared"));
    let discovered = resolve::loader::discover(&mut loader, &mut frontend.sources, root);
    assert!(discovered.diagnostics.is_empty());
    let module = resolve::modules::ModulePath::new([symbol::sym("shared"), symbol::sym("value")]);
    let src = discovered
        .graph
        .get(discovered.graph.module_for(&module).unwrap())
        .source;
    assert!(discovered.graph.is_generated_source(src));
    assert!(discovered.graph.source_owner(src).is_none());
    frontend.data.as_mut().unwrap().reachable_sources.push(src);
    frontend.data.as_mut().unwrap().module_graph = Some(discovered.graph);
    assert!(frontend.source_is_read_only(src));
    assert!(frontend
        .virtual_source(&virtual_uri(&frontend, src))
        .unwrap()
        .contains("struct Value"));
}

#[test]
fn workspace_symbols_exclude_plain_named_product_sources() {
    let (_scratch, path, mut frontend) =
        compiler_product_fixture("generated-workspace-symbol-provenance", false);
    let src = frontend.source_id(&path).unwrap();
    assert!(!path
        .components()
        .any(|part| part.as_os_str() == ".tn-generated"));
    assert!(
        frontend
            .workspace_symbols("Pair")
            .iter()
            .any(|symbol| symbol.name == "Pair" && symbol.span.src == src),
        "ordinary Package declarations remain workspace symbols"
    );
    assert_eq!(rediscover_as_product(&mut frontend, &path), src);
    assert!(frontend.source_is_read_only(src));
    assert!(
        frontend.workspace_symbols("").iter().all(|symbol| symbol.span.src != src),
        "a Product source must not leak file-backed workspace symbols through its ordinary filename"
    );
}
