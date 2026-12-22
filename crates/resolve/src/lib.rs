//! Name resolution for TypedNative.
//!
//! Binds every identifier occurrence to a stable [`DefId`]. After this phase no
//! later phase reasons about names directly.
//!
//! Follows `docs/plans/phase-02-name-resolution.md`:
//! - items are hoisted (order-independent);
//! - value namespace vs type namespace;
//! - generic parameters scoped to their item;
//! - locals receive `DefId`s (`DefKind::Local`/`Param`);
//! - `Ok`/`Err` and prelude names are unshadowable.

pub mod dump;
pub mod layers;
pub mod loader;
pub mod lower;
pub mod modules;
pub mod prelude;
pub mod scope;
pub mod stdlib;
pub mod table;

pub use lower::{
    item_node_id, resolve, resolve_configured, resolve_modules, resolve_modules_in,
    resolve_modules_in_configured,
};
pub use table::{
    predicate_property_known, Def, DefId, DefKind, DefTable, ImportBinding, ModulePackages,
    Resolution, ResolveResult, UseKind, UseSite, PRELUDE_BUILTIN_VALUES, PRELUDE_TYPES,
};

/// Phase 48 I4 (Â§5.12): the required standard-library `Result.map_error` generic
/// extension. There is no stdlib TypedNative source module yet (Phase 50), so
/// the declaration is injected as a synthetic prelude item by the driver before
/// resolution rather than loaded from a file. It is an ordinary anonymous
/// generic extension over the builtin `Result`, and its body is ordinary
/// TypedNative lowered by the existing extension/match/`Result` machinery (no
/// backend special case).
///
/// The signature is the frozen contract
/// `map_error<U>(move self, mapper: function(move E) -> U) -> Result<T,U>`: the
/// residual is handed to the mapper, so the mapper's parameter is a `move`
/// parameter (S13, Phase 09 rev 6). The function-type surface carries the access
/// word (`function(move E) -> U`) and a closure matches it when it declares
/// `(move e) => ...`.
pub const RESULT_MAP_ERROR_EXTENSION: &str = "\
extension<T, E> Result<T, E> {\n\
    function map_error<U>(move self, mapper: function(move E) -> U): Result<T, U> {\n\
        let v = try self else (let e) {\n\
            return Err(mapper(e));\n\
        };\n\
        return Ok(v);\n\
    }\n\
}\n";

/// Prepends the synthetic prelude extension declaration(s) to `krate`, assigning
/// node ids from `start`, and returns the next free node id. The synthetic
/// source is registered in `sm` so its spans render.
pub fn inject_prelude_extension(
    krate: &mut ast::Crate,
    sm: &mut span::SourceMap,
    start: u32,
) -> u32 {
    let src = sm
        .intern(
            "<prelude>".to_string(),
            RESULT_MAP_ERROR_EXTENSION.to_string(),
        )
        .0;
    let parsed = parser::parse_at(sm, src, start);
    // The prelude source is a compile-time constant, so a parse failure is a
    // compiler bug. It must never splice a partial AST: fail loudly rather than
    // silently dropping the standard-library extension.
    assert!(
        parsed.errors.is_empty(),
        "internal error: the synthetic prelude extension failed to parse: {:?}",
        parsed.errors
    );
    krate.items.splice(0..0, parsed.ast.items);
    parsed.next_node
}

/// Phase 40 trusted tooling: deny / budget diagnostics (**E4013**/**E4014**).
/// The `--trusted-report` listing stays in the driver: it writes to stdout and
/// is not a diagnostic.
pub fn check_trusted(
    deny_trusted: bool,
    trusted_budget: Option<u32>,
    defs: &DefTable,
    trusted: &[DefId],
    handler: &diag::Handler,
) {
    if deny_trusted {
        if let Some(def) = trusted.first() {
            let d = defs.get(*def);
            handler.emit(
                diag::Diagnostic::error("E4013", "`trusted` declarations are denied")
                    .with_primary(d.span, format!("`{}` is `trusted`", d.name.as_ref())),
            );
        }
    }
    if let Some(budget) = trusted_budget {
        if trusted.len() as u32 > budget {
            let d = defs.get(trusted[budget as usize]);
            handler.emit(
                diag::Diagnostic::error("E4014", format!("`trusted` budget of {budget} exceeded"))
                    .with_primary(d.span, format!("`{}` exceeds the budget", d.name.as_ref())),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::modules::{ExportMap, ModuleGraph, ModulePath};
    use super::*;
    use ast::Crate;
    use parser::parse;
    use span::Span;
    use span::{BytePos, SourceId, SourceMap};
    use symbol::sym;

    fn resolve_text(text: &str) -> (ResolveResult, SourceMap, SourceId) {
        let mut sm = SourceMap::new();
        let src = sm.add("t.tn", text);
        let parsed = parse(&sm, src);
        assert!(
            parsed.errors.is_empty(),
            "parse errors: {:?}",
            parsed.errors
        );
        let result = resolve(&parsed.ast, src);
        (result, sm, src)
    }

    /// CR-resolve-03: the E4204 cycle chain must not depend on the HashMap's
    /// per-process seed; a stable start order always reports the same chain.
    #[test]
    fn predicate_cycle_chain_is_deterministic() {
        let text = "type predicate A<T> = B<T>;\n\
                    type predicate B<T> = C<T>;\n\
                    type predicate C<T> = A<T>;\n\
                    function main(): void {}\n";
        let messages: Vec<String> = (0..16)
            .map(|_| {
                let (result, _, _) = resolve_text(text);
                result
                    .errors
                    .iter()
                    .filter(|error| error.code == "E4204")
                    .map(|error| error.message.clone())
                    .collect::<Vec<_>>()
                    .join("|")
            })
            .collect();
        assert!(!messages[0].is_empty(), "{messages:?}");
        assert!(
            messages.iter().all(|message| message == &messages[0]),
            "{messages:?}"
        );
        assert!(messages[0].contains("A -> B -> C -> A"), "{}", messages[0]);
    }

    #[test]
    fn resolves_struct_fields_and_function() {
        let (result, _, _) = resolve_text(
            "struct User { name: string, age: i32 }\n\
             function greet(read user: User): string { return `Hi ${user.name}`; }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn forward_reference_works() {
        let (result, _, _) = resolve_text("function a(): void { b(); }\nfunction b(): void { }");
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn undefined_value_reports_e0201() {
        let (result, _, _) = resolve_text("function f(): void { g(); }");
        assert!(result.errors.iter().any(|e| e.code == "E0201"));
    }

    #[test]
    fn undefined_type_reports_e0202() {
        let (result, _, _) = resolve_text("function f(x: Nope): void { }");
        assert!(result.errors.iter().any(|e| e.code == "E0202"));
    }

    #[test]
    fn duplicate_item_reports_e0203() {
        let (result, _, _) = resolve_text("struct A { }\nstruct A { }");
        assert!(result.errors.iter().any(|e| e.code == "E0203"));
    }

    #[test]
    fn duplicate_field_reports_e0204() {
        let (result, _, _) = resolve_text("struct A { x: i32, x: i32 }");
        assert!(result.errors.iter().any(|e| e.code == "E0204"));
        // One defect, one diagnostic: a field never enters the value namespace,
        // so the duplicate is only E0204 (A02-06's enum sibling).
        assert!(
            !result.errors.iter().any(|e| e.code == "E0203"),
            "{:?}",
            result.errors
        );
    }

    /// A02-06: a variant name repeated inside one enum is E0204 only. The
    /// variant also enters the value namespace, so the second insert used to
    /// report E0203 for the same declaration.
    #[test]
    fn duplicate_variant_reports_only_e0204() {
        let (result, _, _) = resolve_text("enum Color {\n    Red,\n    Red,\n}\n");
        let codes: Vec<&str> = result.errors.iter().map(|e| e.code.as_str()).collect();
        assert_eq!(codes, vec!["E0204"], "{:?}", result.errors);
        // Two enums sharing a variant name are still not a diagnostic
        // (phase-02 rev 6).
        let (shared, _, _) = resolve_text("enum A { X }\nenum B { X }\n");
        assert!(
            !shared
                .errors
                .iter()
                .any(|e| e.code == "E0203" || e.code == "E0204"),
            "{:?}",
            shared.errors
        );
    }

    #[test]
    fn contract_subject_must_be_program_storage() {
        // A parameter resolves in the signature's scope but is not program
        // storage (Phase 45, E4511).
        let (result, _, _) = resolve_text("function f(x: i32): void requires x is live { }");
        assert!(result.errors.iter().any(|e| e.code == "E4511"));
    }

    #[test]
    fn unknown_contract_subject_reports_e0201() {
        let (result, _, _) = resolve_text("function f(): void requires ghost is live { }");
        assert!(result.errors.iter().any(|e| e.code == "E0201"));
    }

    #[test]
    fn contract_subject_binds_global_and_local_static() {
        let (result, _, _) = resolve_text(
            "let db: i32 = undefined;\n\
             function f(): void requires db is live { }\n\
             function g(): void requires cached is uninitialized {\n\
                 static let cached: i32 = undefined;\n\
             }\n\
             function main(): void { }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn shadowing_is_allowed() {
        let (result, _, _) = resolve_text("function f(x: i32): void { let x = 1; let y = x; }");
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn let_binding_does_not_see_itself() {
        // `let x = x;` must resolve to the outer parameter, not the new local.
        let (result, _, _) = resolve_text("function f(x: i32): void { let x = x; }");
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn loop_and_conditional_bindings_are_scoped() {
        let (result, _, _) = resolve_text(
            "function f(xs: [i32], opt: i32?): void { \
                for v of xs { let y = v; } \
                if (let found = opt) { let z = found; } \
             }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn prelude_ok_err_resolve() {
        let (result, _, _) = resolve_text("function f(x: i32): Result<i32, i32> { return Ok(x); }");
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn prelude_result_map_error_injection_parses_and_resolves() {
        // Phase 48 I4: the synthetic prelude extension must parse, allocate
        // fresh node ids, and resolve as an extension method on the builtin
        // `Result`.
        let mut sm = SourceMap::new();
        let src = sm.add("t.tn", "function main(): void { }");
        let parsed = parse(&sm, src);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let mut krate = parsed.ast;
        let next = inject_prelude_extension(&mut krate, &mut sm, parsed.next_node);
        assert!(next > parsed.next_node);
        let result = resolve(&krate, src);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        assert!(
            result
                .res
                .extension_methods
                .iter()
                .any(|d| result.defs.get(*d).name.as_ref() == "map_error"),
            "map_error extension should be registered"
        );
    }

    #[test]
    fn records_imports_and_exports() {
        let (result, _, _) = resolve_text(
            "import a.b.c;\nimport a.b.c as x;\n\
             export struct S { }\nexport function f(): void { }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        assert_eq!(result.res.imports.len(), 2);
        assert_eq!(result.res.imports[0].local_name.as_ref(), "c");
        assert_eq!(result.res.imports[1].local_name.as_ref(), "x");
        assert_eq!(result.res.exported.len(), 2);
    }

    #[test]
    fn def_name_spans_and_import_spans_are_exact() {
        let text = "import a.b.c as x;\n\
                    import m.n;\n\
                    struct Point { value: i32 }\n\
                    function f(read p: Point): i32 {\n\
                        let total = p.value;\n\
                        let (first, second) = (total, 1);\n\
                        return first;\n\
                    }\n";
        let (result, sm, src) = resolve_text(text);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        let text_of =
            |span: span::Span| &sm.file(src).text()[span.lo.to_usize()..span.hi.to_usize()];

        let by_name = |name: &str| {
            result
                .defs
                .iter()
                .find(|def| def.name.as_ref() == name)
                .unwrap_or_else(|| panic!("definition `{name}`"))
        };
        assert_eq!(text_of(by_name("Point").name_span), "Point");
        assert_eq!(text_of(by_name("value").name_span), "value");
        assert_eq!(text_of(by_name("f").name_span), "f");
        assert_eq!(text_of(by_name("p").name_span), "p");
        assert_eq!(text_of(by_name("total").name_span), "total");
        assert_eq!(text_of(by_name("first").name_span), "first");
        assert_eq!(text_of(by_name("second").name_span), "second");
        // The whole-definition span remains distinct from the name span.
        assert_ne!(by_name("Point").span, by_name("Point").name_span);

        assert_eq!(result.res.imports.len(), 2);
        let aliased = &result.res.imports[0];
        assert_eq!(aliased.local_name.as_ref(), "x");
        assert_eq!(text_of(aliased.local_name_span), "x");
        assert_eq!(aliased.path_spans.len(), 3);
        assert_eq!(text_of(aliased.path_spans[0]), "a");
        assert_eq!(text_of(aliased.path_spans[1]), "b");
        assert_eq!(text_of(aliased.path_spans[2]), "c");
        assert_eq!(text_of(aliased.alias_span.expect("alias span")), "x");
        let plain = &result.res.imports[1];
        assert_eq!(plain.local_name.as_ref(), "n");
        assert_eq!(text_of(plain.local_name_span), "n");
        assert_eq!(text_of(plain.path_spans[1]), "n");
        assert!(plain.alias_span.is_none());
    }

    #[test]
    fn determinism_across_runs() {
        let text = "struct A { x: i32 }\nfunction f(a: A): i32 { let b = a.x; return b; }";
        let (r1, _, _) = resolve_text(text);
        let (r2, _, _) = resolve_text(text);
        assert_eq!(r1.defs.len(), r2.defs.len());
        let names1: Vec<_> = r1.defs.iter().map(|d| d.name.to_string()).collect();
        let names2: Vec<_> = r2.defs.iter().map(|d| d.name.to_string()).collect();
        assert_eq!(names1, names2);
    }

    /// Parses one file of a multi-module test, threading node ids so they stay
    /// globally unique across files (as the driver does with `parse_at`).
    fn parse_file(
        sm: &mut SourceMap,
        start: &mut u32,
        name: &str,
        text: &str,
    ) -> (SourceId, Crate) {
        let src = sm.add(name, text);
        let parsed = parser::parse_at(sm, src, *start);
        *start = parsed.next_node;
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        (src, parsed.ast)
    }

    fn binding(src: SourceId, local: &str, path: &[&str]) -> ImportBinding {
        ImportBinding {
            local_name: sym(local),
            local_name_span: Span::new(src, BytePos(0), BytePos(0)),
            path: path.iter().map(|segment| sym(segment)).collect(),
            path_spans: path
                .iter()
                .map(|_| Span::new(src, BytePos(0), BytePos(0)))
                .collect(),
            alias: None,
            alias_span: None,
            span: Span::new(src, BytePos(0), BytePos(0)),
            exported: false,
        }
    }

    #[test]
    fn resolves_imported_items_and_qualified_types() {
        let mut sm = SourceMap::new();
        let mut next = 0;
        let (main_src, main_ast) = parse_file(
            &mut sm,
            &mut next,
            "main.tn",
            "import geometry.point;\n\
             import geometry.point.Point;\n\
             function main(): void { let a: point.Point = Point(1, 2); print(a.x); }\n",
        );
        let (point_src, point_ast) = parse_file(
            &mut sm,
            &mut next,
            "geometry/point.tn",
            "export struct Point { x: i32, y: i32 }\n",
        );
        let mut graph = ModuleGraph::new();
        let main = graph.alloc_module(ModulePath::new(vec![sym("main")]), main_src);
        let point = graph.alloc_module(
            ModulePath::new(vec![sym("geometry"), sym("point")]),
            point_src,
        );
        graph.get_mut(main).imports = vec![
            binding(main_src, "point", &["geometry", "point"]),
            binding(main_src, "Point", &["geometry", "point", "Point"]),
        ];
        assert_eq!(graph.main(), main);
        assert_eq!(
            graph.module_for(&ModulePath::new(vec![sym("geometry"), sym("point")])),
            Some(point)
        );

        let mut asts = vec![main_ast, point_ast];
        let result = resolve_modules(&graph, &mut asts);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        // The imported declaration is owned by `geometry.point`.
        let exports = ExportMap::from_exported(&result.defs, &result.res, point_src);
        assert!(exports.contains(&sym("Point")));
        assert_eq!(exports.len(), 1);
    }

    #[test]
    fn import_rejects_non_exported_item() {
        let mut sm = SourceMap::new();
        let mut next = 0;
        let (main_src, main_ast) = parse_file(
            &mut sm,
            &mut next,
            "main.tn",
            "import geometry.point.hidden;\n\
             function main(): void { print(hidden()); }\n",
        );
        let (point_src, point_ast) = parse_file(
            &mut sm,
            &mut next,
            "geometry/point.tn",
            "function hidden(): i32 { return 9; }\n",
        );
        let mut graph = ModuleGraph::new();
        let main = graph.alloc_module(ModulePath::new(vec![sym("main")]), main_src);
        let point = graph.alloc_module(
            ModulePath::new(vec![sym("geometry"), sym("point")]),
            point_src,
        );
        graph.get_mut(main).imports = vec![binding(
            main_src,
            "hidden",
            &["geometry", "point", "hidden"],
        )];
        assert_eq!(graph.main(), main);
        let _ = point;

        let mut asts = vec![main_ast, point_ast];
        let result = resolve_modules(&graph, &mut asts);
        assert!(
            result.errors.iter().any(|e| e.code == "E4305"),
            "{:?}",
            result.errors
        );
    }

    #[test]
    fn import_visibility_is_non_transitive() {
        let mut sm = SourceMap::new();
        let mut next = 0;
        let (a_src, a_ast) = parse_file(
            &mut sm,
            &mut next,
            "a.tn",
            "import b;\nfunction main(): void { work(); }\n",
        );
        let (b_src, b_ast) = parse_file(
            &mut sm,
            &mut next,
            "b.tn",
            "import c;\nexport function call(): i32 { return c.work(); }\n",
        );
        let (c_src, c_ast) = parse_file(
            &mut sm,
            &mut next,
            "c.tn",
            "export function work(): i32 { return 1; }\n",
        );
        let mut graph = ModuleGraph::new();
        let a = graph.alloc_module(ModulePath::new(vec![sym("a")]), a_src);
        let b = graph.alloc_module(ModulePath::new(vec![sym("b")]), b_src);
        let c = graph.alloc_module(ModulePath::new(vec![sym("c")]), c_src);
        graph.get_mut(a).imports = vec![binding(a_src, "b", &["b"])];
        graph.get_mut(b).imports = vec![binding(b_src, "c", &["c"])];
        assert_eq!(graph.main(), a);
        let _ = c;

        let mut asts = vec![a_ast, b_ast, c_ast];
        let result = resolve_modules(&graph, &mut asts);
        // `b` may use `c`; `a` may not use `work` bare (it must import it
        // itself). A fully-qualified `c.work()` names the module directly and
        // is covered by `fully_qualified_paths_bypass_imports`.
        assert!(
            result.errors.iter().any(|e| e.code == "E0201"),
            "{:?}",
            result.errors
        );
    }

    #[test]
    fn fully_qualified_paths_bypass_imports() {
        let mut sm = SourceMap::new();
        let mut next = 0;
        let (main_src, main_ast) = parse_file(
            &mut sm,
            &mut next,
            "main.tn",
            "function main(): void {\n\
                 let w: engine.world.World = engine.world.spawn(7);\n\
                 print(engine.world.id_of(w));\n\
              }\n",
        );
        let (world_src, world_ast) = parse_file(
            &mut sm,
            &mut next,
            "engine/world.tn",
            "export struct World { id: i32 }\n\
             export function spawn(id: i32): World { return World(id); }\n\
             export function id_of(read w: World): i32 { return w.id; }\n",
        );
        let mut graph = ModuleGraph::new();
        let main = graph.alloc_module(ModulePath::new(vec![sym("main")]), main_src);
        let _world = graph.alloc_module(
            ModulePath::new(vec![sym("engine"), sym("world")]),
            world_src,
        );
        assert_eq!(graph.main(), main);

        let mut asts = vec![main_ast, world_ast];
        let result = resolve_modules(&graph, &mut asts);
        // No `import` is needed: `engine.world` names the module directly.
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        let exports = ExportMap::from_exported(&result.defs, &result.res, world_src);
        assert!(exports.contains(&sym("World")));
        assert!(exports.contains(&sym("spawn")));
    }

    #[test]
    fn fully_qualified_path_uses_longest_module_prefix() {
        let mut sm = SourceMap::new();
        let mut next = 0;
        let (main_src, main_ast) = parse_file(
            &mut sm,
            &mut next,
            "main.tn",
            "function main(): void {\n\
                 let a = engine.tag();\n\
                 let w: engine.world.World = engine.world.spawn(1);\n\
                 print(a + engine.world.id_of(w));\n\
             }\n",
        );
        let (engine_src, engine_ast) = parse_file(
            &mut sm,
            &mut next,
            "engine.tn",
            "export function tag(): i32 { return 2; }\n",
        );
        let (world_src, world_ast) = parse_file(
            &mut sm,
            &mut next,
            "engine/world.tn",
            "export struct World { id: i32 }\n\
             export function spawn(id: i32): World { return World(id); }\n\
             export function id_of(read w: World): i32 { return w.id; }\n",
        );
        let mut graph = ModuleGraph::new();
        let main = graph.alloc_module(ModulePath::new(vec![sym("main")]), main_src);
        let _engine = graph.alloc_module(ModulePath::new(vec![sym("engine")]), engine_src);
        let _world = graph.alloc_module(
            ModulePath::new(vec![sym("engine"), sym("world")]),
            world_src,
        );
        assert_eq!(graph.main(), main);

        let mut asts = vec![main_ast, engine_ast, world_ast];
        let result = resolve_modules(&graph, &mut asts);
        // `engine.tag` uses the single-segment prefix; `engine.world.World`
        // uses the longest known prefix (`engine.world`, not `engine`).
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn fully_qualified_path_respects_exports() {
        let mut sm = SourceMap::new();
        let mut next = 0;
        let (main_src, main_ast) = parse_file(
            &mut sm,
            &mut next,
            "main.tn",
            "function main(): void { let v = engine.world.hidden(); }\n",
        );
        let (world_src, world_ast) = parse_file(
            &mut sm,
            &mut next,
            "engine/world.tn",
            "function hidden(): i32 { return 1; }\n",
        );
        let mut graph = ModuleGraph::new();
        let main = graph.alloc_module(ModulePath::new(vec![sym("main")]), main_src);
        let _world = graph.alloc_module(
            ModulePath::new(vec![sym("engine"), sym("world")]),
            world_src,
        );
        assert_eq!(graph.main(), main);

        let mut asts = vec![main_ast, world_ast];
        let result = resolve_modules(&graph, &mut asts);
        assert!(
            result.errors.iter().any(|e| e.code == "E4305"),
            "{:?}",
            result.errors
        );
    }

    #[test]
    fn exported_api_leak_reports_e4307() {
        let mut sm = SourceMap::new();
        let mut next = 0;
        let (main_src, main_ast) = parse_file(
            &mut sm,
            &mut next,
            "main.tn",
            "import helper;\n\
             struct Hidden { v: i32 }\n\
             export function make(): Hidden { return Hidden(1); }\n\
             export struct Exposed { h: Hidden }\n",
        );
        let (helper_src, helper_ast) = parse_file(
            &mut sm,
            &mut next,
            "helper.tn",
            "export function ok(): i32 { return 1; }\n",
        );
        let mut graph = ModuleGraph::new();
        let main = graph.alloc_module(ModulePath::new(vec![sym("main")]), main_src);
        let _helper = graph.alloc_module(ModulePath::new(vec![sym("helper")]), helper_src);
        assert_eq!(graph.main(), main);

        let mut asts = vec![main_ast, helper_ast];
        let result = resolve_modules(&graph, &mut asts);
        let leaks = result.errors.iter().filter(|e| e.code == "E4307").count();
        assert_eq!(leaks, 2, "{:?}", result.errors);
    }

    #[test]
    fn exported_api_leaks_private_predicate_in_where_clause() {
        let (result, _, _) = resolve_text(
            "type predicate Internal<T> = T.Copyable;\n\
             export function store<T>(value: T) where Internal<T> { let keep = value; }\n",
        );
        let leaks = result.errors.iter().filter(|e| e.code == "E4307").count();
        assert_eq!(leaks, 1, "{:?}", result.errors);
    }

    #[test]
    fn exported_predicate_leaks_private_predicate_in_body() {
        let (result, _, _) = resolve_text(
            "type predicate Internal<T> = T.Copyable;\n\
             export type predicate Public<T> = Internal<T>;\n",
        );
        let leaks = result.errors.iter().filter(|e| e.code == "E4307").count();
        assert_eq!(leaks, 1, "{:?}", result.errors);
    }

    #[test]
    fn exported_predicate_reference_is_not_a_leak() {
        let (result, _, _) = resolve_text(
            "export type predicate Public<T> = T.Copyable;\n\
             export function store<T>(value: T) where Public<T> { let keep = value; }\n",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn exported_api_leak_checks_predicates_across_modules() {
        let mut sm = SourceMap::new();
        let mut next = 0;
        let (main_src, main_ast) = parse_file(
            &mut sm,
            &mut next,
            "main.tn",
            "import helper;\n\
             type predicate Internal<T> = T.Copyable;\n\
             export function store<T>(value: T) where Internal<T> { let keep = value; }\n",
        );
        let (helper_src, helper_ast) = parse_file(
            &mut sm,
            &mut next,
            "helper.tn",
            "export function ok(): i32 { return 1; }\n",
        );
        let mut graph = ModuleGraph::new();
        let main = graph.alloc_module(ModulePath::new(vec![sym("main")]), main_src);
        let _helper = graph.alloc_module(ModulePath::new(vec![sym("helper")]), helper_src);
        assert_eq!(graph.main(), main);

        let mut asts = vec![main_ast, helper_ast];
        let result = resolve_modules(&graph, &mut asts);
        let leaks = result.errors.iter().filter(|e| e.code == "E4307").count();
        assert_eq!(leaks, 1, "{:?}", result.errors);
    }

    #[test]
    fn exported_overload_group_leaks_private_members() {
        let (result, _, _) = resolve_text(
            "function choose_i32(value: i32): i32 { return value; }\n\
             export function choose = overload { choose_i32 };\n",
        );
        let leaks = result.errors.iter().filter(|e| e.code == "E4307").count();
        assert_eq!(leaks, 1, "{:?}", result.errors);
    }

    #[test]
    fn exported_overload_group_with_exported_members_is_not_a_leak() {
        let (result, _, _) = resolve_text(
            "export function choose_i32(value: i32): i32 { return value; }\n\
             export function choose = overload { choose_i32 };\n",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    fn resolve_modules_with(
        graph: &ModuleGraph,
        asts: &mut [Crate],
        package_of: Vec<u32>,
        names: &[&str],
    ) -> ResolveResult {
        let names = names.iter().map(|name| name.to_string()).collect();
        resolve_modules_in(
            graph,
            asts,
            &ModulePackages::new(package_of, names, Vec::new()),
        )
    }

    /// A48-09 (phase-48 Â§5.12): the multi-module path â€” the only one that runs
    /// `finalize_extensions` â€” puts exactly one pack in `global_extensions`, the
    /// anonymous prelude `Result.map_error` that E5004 exempts. The set is
    /// general by construction, so a real compilation is what proves the
    /// "single exemption" invariant.
    #[test]
    fn the_multi_module_path_has_exactly_the_map_error_exemption() {
        let mut sm = SourceMap::new();
        let mut next = 0;
        let (main_src, mut main_ast) = parse_file(
            &mut sm,
            &mut next,
            "main.tn",
            "import util.value;\n\
             function main(): void {\n\
                 let r: Result<i32, i32> = value();\n\
                 let m = r.map_error((e) => { return e + 1; });\n\
                 print(0);\n\
             }\n",
        );
        // The driver prepends the synthetic prelude pack (pipeline.rs); without
        // it no pack is globally active at all.
        let _ = inject_prelude_extension(&mut main_ast, &mut sm, next);
        let (util_src, util_ast) = parse_file(
            &mut sm,
            &mut next,
            "util.tn",
            "export function value(): Result<i32, i32> { return Err(1); }\n",
        );
        let mut graph = ModuleGraph::new();
        let main = graph.alloc_module(ModulePath::new(vec![sym("main")]), main_src);
        let _util = graph.alloc_module(ModulePath::new(vec![sym("util")]), util_src);
        graph.get_mut(main).imports = vec![binding(main_src, "value", &["util", "value"])];
        assert_eq!(graph.main(), main);

        let mut asts = vec![main_ast, util_ast];
        let result = resolve_modules_with(&graph, &mut asts, vec![0, 0], &["app"]);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        assert_eq!(
            result.res.global_extensions.len(),
            1,
            "exactly one globally active pack: {:?}",
            result.res.global_extensions
        );
        let pack = *result
            .res
            .global_extensions
            .iter()
            .next()
            .expect("one pack");
        assert_eq!(result.defs.get(pack).name.as_ref(), "extension");
        // E5004 accepts it: the single exempt pack is not rejected.
        let handler = diag::Handler::new();
        crate::prelude::check_prelude_extensions(&result.defs, &result.res, &handler);
        assert_eq!(handler.error_count(), 0, "{:?}", handler.diagnostics());
    }

    #[test]
    fn internal_item_is_visible_within_one_package() {
        let mut sm = SourceMap::new();
        let mut next = 0;
        let (main_src, main_ast) = parse_file(
            &mut sm,
            &mut next,
            "main.tn",
            "import util.helper;\nfunction main(): void { print(helper()); }\n",
        );
        let (util_src, util_ast) = parse_file(
            &mut sm,
            &mut next,
            "util.tn",
            "internal function helper(): i32 { return 1; }\n",
        );
        let mut graph = ModuleGraph::new();
        let main = graph.alloc_module(ModulePath::new(vec![sym("main")]), main_src);
        let _util = graph.alloc_module(ModulePath::new(vec![sym("util")]), util_src);
        graph.get_mut(main).imports = vec![binding(main_src, "helper", &["util", "helper"])];
        assert_eq!(graph.main(), main);

        let mut asts = vec![main_ast, util_ast];
        let result = resolve_modules_with(&graph, &mut asts, vec![0, 0], &["app"]);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn internal_item_is_rejected_across_packages_e4416() {
        let mut sm = SourceMap::new();
        let mut next = 0;
        let (main_src, main_ast) = parse_file(
            &mut sm,
            &mut next,
            "main.tn",
            "import util.helper;\nfunction main(): void { print(helper()); }\n",
        );
        let (util_src, util_ast) = parse_file(
            &mut sm,
            &mut next,
            "util.tn",
            "internal function helper(): i32 { return 1; }\n",
        );
        let mut graph = ModuleGraph::new();
        let main = graph.alloc_module(ModulePath::new(vec![sym("main")]), main_src);
        let _util = graph.alloc_module(ModulePath::new(vec![sym("util")]), util_src);
        graph.get_mut(main).imports = vec![binding(main_src, "helper", &["util", "helper"])];
        assert_eq!(graph.main(), main);

        let mut asts = vec![main_ast, util_ast];
        let result = resolve_modules_with(&graph, &mut asts, vec![0, 1], &["app", "lib"]);
        let e4416 = result
            .errors
            .iter()
            .find(|e| e.code == "E4416")
            .expect("E4416");
        assert!(e4416.message.contains("`lib`"), "{}", e4416.message);
    }

    #[test]
    fn exported_api_leaks_internal_e4417() {
        let (result, _, _) = resolve_text(
            "internal struct Hidden { v: i32 }\n\
             export function make(): Hidden { return Hidden(1); }\n",
        );
        let leaks = result.errors.iter().filter(|e| e.code == "E4417").count();
        assert_eq!(leaks, 1, "{:?}", result.errors);
        assert!(
            !result.errors.iter().any(|e| e.code == "E4307"),
            "{:?}",
            result.errors
        );
    }

    #[test]
    fn exported_api_leaks_imported_internal_e4417() {
        let mut sm = SourceMap::new();
        let mut next = 0;
        let (main_src, main_ast) = parse_file(
            &mut sm,
            &mut next,
            "main.tn",
            "import util.Hidden;\n\
             export function make(): Hidden { return Hidden(1); }\n",
        );
        let (util_src, util_ast) = parse_file(
            &mut sm,
            &mut next,
            "util.tn",
            "internal struct Hidden { v: i32 }\n",
        );
        let mut graph = ModuleGraph::new();
        let main = graph.alloc_module(ModulePath::new(vec![sym("main")]), main_src);
        let _util = graph.alloc_module(ModulePath::new(vec![sym("util")]), util_src);
        graph.get_mut(main).imports = vec![binding(main_src, "Hidden", &["util", "Hidden"])];
        assert_eq!(graph.main(), main);

        let mut asts = vec![main_ast, util_ast];
        let result = resolve_modules_with(&graph, &mut asts, vec![0, 0], &["app"]);
        let leaks = result.errors.iter().filter(|e| e.code == "E4417").count();
        assert_eq!(leaks, 1, "{:?}", result.errors);
    }

    #[test]
    fn internal_api_may_expose_module_private_declaration() {
        let (result, _, _) = resolve_text(
            "struct Hidden { v: i32 }\n\
             internal function make(): Hidden { return Hidden(1); }\n",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn library_prelude_members_are_seeded_from_their_modules() {
        // Phase 50 I2 Â§2.5: `Ordering` and `Iterator` are library declarations
        // in `core.cmp`/`core.iter`; resolving the graph seeds them as prelude
        // names, so a module can name them with no `import`.
        let mut sm = SourceMap::new();
        let mut next = 0;
        let (main_src, main_ast) = parse_file(
            &mut sm,
            &mut next,
            "main.tn",
            "function peek(read o: Ordering): void { }\nfunction main(): void { }\n",
        );
        let cmp_text =
            crate::stdlib::source(&ModulePath::new(vec![sym("core"), sym("cmp")])).unwrap();
        let (cmp_src, cmp_ast) = parse_file(&mut sm, &mut next, "core/cmp.tn", cmp_text);
        let iter_text =
            crate::stdlib::source(&ModulePath::new(vec![sym("core"), sym("iter")])).unwrap();
        let (iter_src, iter_ast) = parse_file(&mut sm, &mut next, "core/iter.tn", iter_text);
        let mut graph = ModuleGraph::new();
        let main = graph.alloc_module(ModulePath::new(vec![sym("main")]), main_src);
        let _cmp = graph.alloc_module(ModulePath::new(vec![sym("core"), sym("cmp")]), cmp_src);
        let _iter = graph.alloc_module(ModulePath::new(vec![sym("core"), sym("iter")]), iter_src);
        assert_eq!(graph.main(), main);
        let mut asts = vec![main_ast, cmp_ast, iter_ast];
        let result = resolve_modules(&graph, &mut asts);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        let seeded: Vec<String> = result
            .res
            .library_prelude
            .iter()
            .map(|def| result.defs.get(*def).name.to_string())
            .collect();
        assert!(seeded.contains(&"Ordering".to_string()), "{seeded:?}");
        assert!(seeded.contains(&"Iterator".to_string()), "{seeded:?}");
    }

    /// CR-resolve-12: `--deny-trusted` (E4013) and `--trusted-budget` (E4014).
    #[test]
    fn trusted_deny_and_budget_report_the_declaration() {
        let text = "trusted function a(): void {}
                    trusted function b(): void {}
                    function main(): void {}
";
        let (result, _, _) = resolve_text(text);
        assert_eq!(result.res.trusted.len(), 2, "{:?}", result.res.trusted);
        let codes = |deny: bool, budget: Option<u32>| -> Vec<String> {
            let handler = diag::Handler::new();
            check_trusted(deny, budget, &result.defs, &result.res.trusted, &handler);
            handler.diagnostics().into_iter().map(|d| d.code).collect()
        };
        assert!(codes(false, None).is_empty());
        assert_eq!(codes(true, None), vec!["E4013".to_string()]);
        assert!(codes(false, Some(2)).is_empty());
        assert_eq!(codes(false, Some(1)), vec!["E4014".to_string()]);
        assert_eq!(
            codes(true, Some(0)),
            vec!["E4013".to_string(), "E4014".to_string()]
        );
    }
}
