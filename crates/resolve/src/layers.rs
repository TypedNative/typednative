//! Phase 50 I1 (50-R1): the `core`/`alloc`/`std` layer graph and its
//! forbidden-dependency check **E5001**.
//!
//! Design §2 fixes three layers with a strictly downward dependency order:
//!
//! ```text
//! compiler primitives
//!         ↓
//!       core
//!         ↓
//!       alloc
//!         ↓
//!       std
//! ```
//!
//! so `core → alloc`, `core → std`, and `alloc → std` are forbidden **direct
//! or transitive** edges (Phase 50 §2.2, §2.7). A dependency is judged by the
//! module graph, never by a symbol spelling; a module that reaches a forbidden
//! layer through an unlabelled intermediary (a "packaging trick") is still a
//! violation, which the reachability scan below enforces.
//!
//! ## Layer mechanism (recorded choice)
//!
//! The layer assignment is normative; exact packaging is implementation-defined
//! (Phase 50 §2.1). This implementation derives a module's layer from the
//! **first segment of its logical module path**, reserving the root namespaces
//! `core`, `alloc`, and `std`. Modules with any other root are *unlabelled*
//! user/compiler-primitive code and may depend on any layer; they are only
//! constrained when a lower layer reaches through them (transitivity).
//!
//! The assignment is **package-aware**: a package named `core`/`alloc`/`std`
//! assigns that layer to every module it contains, independently of the module
//! root (`module_layers`, Phase 50 §2.1). This enforces the normative layer of
//! every declaration in a packaged library, not only the reserved module roots.
//! The two further Phase 50 capability conditions live in `stdlib`:
//! **E5002** (a `core`/`alloc` module requiring a libc/OS facility;
//! `check_capability_closure`) and **E5005** (a requested `std` facility
//! unavailable on the selected target; `check_target_availability`).
//!
//! The forbidden-edge check runs over the frozen [`ModuleGraph`] after Phase 43
//! discovery and before name resolution/codegen, so a violation is rejected
//! before any backend work.

use std::collections::{HashSet, VecDeque};

use diag::Diagnostic;
use span::Span;

use crate::modules::{ModuleGraph, ModuleId, ModulePath};

/// The Phase 50 forbidden standard-library layer dependency.
pub const FORBIDDEN_LAYER_DEPENDENCY: &str = "E5001";

/// One of the three standard-library layers (Phase 50 §2.1).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Layer {
    /// Allocation-free foundations.
    Core,
    /// Abstractions requiring allocation; depends on `core` only.
    Alloc,
    /// Hosted/platform facilities; may depend on `core` and `alloc`.
    Std,
}

impl Layer {
    /// Every layer, in build order (`core` ← `alloc` ← `std`).
    pub const ALL: [Layer; 3] = [Layer::Core, Layer::Alloc, Layer::Std];

    /// The layer's source spelling, as used in diagnostics.
    pub fn name(self) -> &'static str {
        match self {
            Layer::Core => "core",
            Layer::Alloc => "alloc",
            Layer::Std => "std",
        }
    }

    /// The layer named by a reserved root namespace, if any (Phase 50 §2.1:
    /// exact packaging is implementation-defined; this implementation reserves
    /// `core`/`alloc`/`std` as logical roots).
    pub fn of_root(root: &str) -> Option<Layer> {
        match root {
            "core" => Some(Layer::Core),
            "alloc" => Some(Layer::Alloc),
            "std" => Some(Layer::Std),
            _ => None,
        }
    }

    /// The layer named by a reserved name (Phase 50 §2.1): a package named
    /// `core`/`alloc`/`std` assigns that layer to **every** declaration it
    /// contains, independently of the module root (package-level assignment).
    /// A manifest's declared `layer` value (Phase 44 rev 12) is parsed
    /// through the same vocabulary and takes precedence over the name.
    pub fn of_package(name: &str) -> Option<Layer> {
        Layer::of_root(name)
    }

    /// The layer of a module, derived from its first path segment. `None` means
    /// unlabelled code (user modules and compiler primitives).
    pub fn of_path(path: &ModulePath) -> Option<Layer> {
        path.segments()
            .first()
            .and_then(|segment| Layer::of_root(segment.as_ref()))
    }

    /// Whether a dependency on `target` is forbidden for this layer
    /// (Phase 50 §2.2). Equal layers and downward edges are allowed.
    pub fn forbids(self, target: Layer) -> bool {
        matches!(
            (self, target),
            (Layer::Core, Layer::Alloc) | (Layer::Core, Layer::Std) | (Layer::Alloc, Layer::Std)
        )
    }
}

/// The direct dependency edges of a module graph, resolved to target module
/// ids. An edge is a declared `import` binding or a fully-qualified module
/// reference (which loads a module without an `import` declaration); both are
/// module-graph dependencies for 50-R1.
struct Edge {
    to: ModuleId,
    span: Span,
    /// True when the edge came from a fully-qualified path reference rather
    /// than an `import` declaration.
    qualified: bool,
}

/// Resolves a (possibly declaration-suffixed) path to a known module by
/// longest known prefix: `engine.world.World` → `engine.world`, `a.b` → `a.b`,
/// `a` → `a`. `None` when no prefix names a discovered module.
fn resolve_module(graph: &ModuleGraph, path: &ModulePath) -> Option<ModuleId> {
    let segments = path.segments();
    for end in (1..=segments.len()).rev() {
        let candidate = ModulePath::new(segments[..end].iter().cloned());
        if let Some(id) = graph.module_for(&candidate) {
            return Some(id);
        }
    }
    None
}

fn direct_edges(graph: &ModuleGraph) -> Vec<Vec<Edge>> {
    let mut edges: Vec<Vec<Edge>> = (0..graph.len()).map(|_| Vec::new()).collect();
    for module in &graph.modules {
        let from = module.id.0 as usize;
        for binding in &module.imports {
            let full = ModulePath::new(binding.path.iter().cloned());
            if let Some(to) = resolve_module(graph, &full) {
                edges[from].push(Edge {
                    to,
                    span: binding.span,
                    qualified: false,
                });
            }
        }
        for (path, span) in &module.qualified_refs {
            if let Some(to) = resolve_module(graph, path) {
                edges[from].push(Edge {
                    to,
                    span: *span,
                    qualified: true,
                });
            }
        }
        // Deduplicate parallel edges (module import + declaration import, or a
        // repeated qualified reference), keeping the first recorded edge so the
        // blamed span is deterministic (source order).
        let mut seen: HashSet<u32> = HashSet::new();
        edges[from].retain(|edge| seen.insert(edge.to.0));
    }
    edges
}

/// Merges an explicit per-module package assignment (`package_layer`, indexed by
/// [`ModuleId`](crate::modules::ModuleId)) with the reserved-root derivation: a
/// package-level layer wins, otherwise the module's reserved root decides
/// (Phase 50 §2.1: the layer assignment of every declaration is normative).
pub fn module_layers(graph: &ModuleGraph, package_layer: &[Option<Layer>]) -> Vec<Option<Layer>> {
    graph
        .modules
        .iter()
        .map(|module| {
            package_layer
                .get(module.id.0 as usize)
                .copied()
                .flatten()
                .or_else(|| Layer::of_path(&module.path))
        })
        .collect()
}

/// The set of modules reachable from any module assigned `layer`, including the
/// layer's own modules (multi-source BFS over the direct edges).
fn reachable_from_layer(
    graph: &ModuleGraph,
    edges: &[Vec<Edge>],
    layers: &[Option<Layer>],
    layer: Layer,
) -> Vec<bool> {
    let mut seen = vec![false; graph.len()];
    let mut queue: VecDeque<usize> = VecDeque::new();
    for module in &graph.modules {
        if layers[module.id.0 as usize] == Some(layer) {
            seen[module.id.0 as usize] = true;
            queue.push_back(module.id.0 as usize);
        }
    }
    while let Some(from) = queue.pop_front() {
        for edge in &edges[from] {
            let to = edge.to.0 as usize;
            if !seen[to] {
                seen[to] = true;
                queue.push_back(to);
            }
        }
    }
    seen
}

/// Reports **E5001** for every forbidden `core`/`alloc`/`std` dependency edge
/// over the reserved-root layer derivation (Phase 50 §2.2, §7). See
/// [`check_layer_edges_assigned`] for the package-aware form.
pub fn check_layer_edges(graph: &ModuleGraph, handler: &diag::Handler) {
    let layers: Vec<Option<Layer>> = graph
        .modules
        .iter()
        .map(|module| Layer::of_path(&module.path))
        .collect();
    check_layer_edges_assigned(graph, &layers, handler);
}

/// Reports **E5001** for every forbidden `core`/`alloc`/`std` dependency edge in
/// `graph` using an explicit per-module layer assignment (package-level
/// assignment plus reserved roots; see [`module_layers`]). Direct and transitive
/// violations are caught: an edge into a forbidden layer is reported when its
/// importer is reachable from a layer that forbids the target, so hiding the
/// edge behind an unlabelled intermediary does not legalize it.
///
/// The importer of a reported edge is either at the forbidding layer or an
/// unlabelled intermediary, so an edge *within* a forbidden layer (for example
/// `alloc → alloc`) is never mis-reported once the boundary has been crossed.
pub fn check_layer_edges_assigned(
    graph: &ModuleGraph,
    layers: &[Option<Layer>],
    handler: &diag::Handler,
) {
    if graph.is_empty() {
        return;
    }
    let edges = direct_edges(graph);
    let reachable: Vec<(Layer, Vec<bool>)> = Layer::ALL
        .iter()
        .map(|layer| (*layer, reachable_from_layer(graph, &edges, layers, *layer)))
        .collect();

    let mut reported: HashSet<(u32, u32)> = HashSet::new();
    for module in &graph.modules {
        let from = module.id.0 as usize;
        let from_layer = layers.get(from).copied().flatten();
        for edge in &edges[from] {
            let to_layer = layers.get(edge.to.0 as usize).copied().flatten();
            let Some(to_layer) = to_layer else { continue };
            // Only a module at a forbidding layer, or an unlabelled module it
            // reaches, can introduce the boundary crossing.
            for (layer, reach) in &reachable {
                if !layer.forbids(to_layer) {
                    continue;
                }
                if from_layer.is_some_and(|current| current != *layer) {
                    continue;
                }
                if !reach[from] {
                    continue;
                }
                if !reported.insert((module.id.0, edge.to.0)) {
                    continue;
                }
                emit_forbidden(graph, module, from_layer, *layer, edge, to_layer, handler);
                break;
            }
        }
    }
}

fn emit_forbidden(
    graph: &ModuleGraph,
    importer: &crate::modules::ModuleData,
    from_layer: Option<Layer>,
    source: Layer,
    edge: &Edge,
    to_layer: Layer,
    handler: &diag::Handler,
) {
    let imported = graph.get(edge.to);
    let from_desc = match from_layer {
        Some(layer) => format!("`{}` ({})", importer.path, layer.name()),
        None => format!("`{}` (reachable from `{}`)", importer.path, source.name()),
    };
    let edge_kind = if edge.qualified {
        "fully-qualified reference"
    } else {
        "import"
    };
    handler.emit(
        Diagnostic::error(
            FORBIDDEN_LAYER_DEPENDENCY,
            format!(
                "forbidden standard-library layer dependency: {from_desc} depends on \
                 `{}` ({})",
                imported.path,
                to_layer.name()
            ),
        )
        .with_primary(
            edge.span,
            format!("this {edge_kind} crosses a prohibited layer edge"),
        )
        .with_note(Diagnostic::note(
            "a library layer may depend only on layers below it: `alloc` may depend on \
             `core`, and `std` may depend on `alloc`/`core`; `core` may depend on neither \
             (Phase 50 §2.2)",
        ))
        .with_note(Diagnostic::note(format!(
            "`{}` belongs to the `{}` library layer",
            imported.path,
            to_layer.name()
        ))),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use diag::Handler;
    use span::{BytePos, SourceId, Span};
    use symbol::sym;

    use crate::ImportBinding;

    fn span() -> Span {
        Span::new(SourceId(0), BytePos(0), BytePos(0))
    }

    fn binding(path: &[&str]) -> ImportBinding {
        ImportBinding {
            local_name: sym(path.last().copied().unwrap_or("_")),
            local_name_span: span(),
            path: path.iter().map(|s| sym(s)).collect(),
            path_spans: path.iter().map(|_| span()).collect(),
            alias: None,
            alias_span: None,
            span: span(),
            exported: false,
        }
    }

    /// Builds a graph from `(module path, imported module paths)` pairs.
    fn graph(modules: &[(&str, &[&str])]) -> ModuleGraph {
        let mut graph = ModuleGraph::new();
        let mut ids = Vec::new();
        for (path, _) in modules {
            let segments: Vec<_> = path.split('.').map(sym).collect();
            let id = graph.alloc_module(ModulePath::new(segments), SourceId(0));
            ids.push(id);
        }
        for (index, (_, imports)) in modules.iter().enumerate() {
            let bindings: Vec<ImportBinding> = imports
                .iter()
                .map(|path| binding(&path.split('.').collect::<Vec<_>>()))
                .collect();
            graph.get_mut(ids[index]).imports = bindings;
        }
        graph.freeze();
        graph
    }

    fn e5001_count(handler: &Handler) -> usize {
        handler
            .diagnostics()
            .iter()
            .filter(|d| d.code == FORBIDDEN_LAYER_DEPENDENCY)
            .count()
    }

    #[test]
    fn layer_of_root_and_path() {
        assert_eq!(Layer::of_root("core"), Some(Layer::Core));
        assert_eq!(Layer::of_root("alloc"), Some(Layer::Alloc));
        assert_eq!(Layer::of_root("std"), Some(Layer::Std));
        assert_eq!(Layer::of_root("render"), None);
        assert_eq!(
            Layer::of_path(&ModulePath::new(vec![sym("core"), sym("mem")])),
            Some(Layer::Core)
        );
        assert_eq!(Layer::of_path(&ModulePath::new(vec![sym("main")])), None);
    }

    #[test]
    fn forbidden_matrix() {
        assert!(Layer::Core.forbids(Layer::Alloc));
        assert!(Layer::Core.forbids(Layer::Std));
        assert!(Layer::Alloc.forbids(Layer::Std));
        assert!(!Layer::Core.forbids(Layer::Core));
        assert!(!Layer::Alloc.forbids(Layer::Core));
        assert!(!Layer::Std.forbids(Layer::Core));
        assert!(!Layer::Std.forbids(Layer::Alloc));
        assert!(!Layer::Std.forbids(Layer::Std));
    }

    #[test]
    fn layer_of_package_matches_reserved_names() {
        assert_eq!(Layer::of_package("core"), Some(Layer::Core));
        assert_eq!(Layer::of_package("alloc"), Some(Layer::Alloc));
        assert_eq!(Layer::of_package("std"), Some(Layer::Std));
        assert_eq!(Layer::of_package("app"), None);
    }

    #[test]
    fn package_layer_overrides_module_root() {
        // Neither module path is under a reserved root, but package-level
        // assignment makes one package `core` and the other `std`, so the
        // `core -> std` edge is forbidden (Phase 50 §2.1).
        let graph = graph(&[("mylib.a", &["vendor.b"]), ("vendor.b", &[])]);
        let package_layer = vec![Some(Layer::Core), Some(Layer::Std)];
        let layers = module_layers(&graph, &package_layer);
        assert_eq!(layers, vec![Some(Layer::Core), Some(Layer::Std)]);
        let handler = Handler::new();
        check_layer_edges_assigned(&graph, &layers, &handler);
        assert_eq!(e5001_count(&handler), 1, "{:?}", handler.diagnostics());
    }

    #[test]
    fn package_layer_falls_back_to_reserved_root() {
        // No package-level layer: the reserved module roots still decide.
        let graph = graph(&[("alloc.a", &["core.b"]), ("core.b", &[])]);
        let package_layer = vec![None, None];
        let layers = module_layers(&graph, &package_layer);
        assert_eq!(layers, vec![Some(Layer::Alloc), Some(Layer::Core)]);
        let handler = Handler::new();
        check_layer_edges_assigned(&graph, &layers, &handler);
        assert_eq!(e5001_count(&handler), 0, "{:?}", handler.diagnostics());
    }

    #[test]
    fn package_std_may_depend_on_package_alloc_and_core() {
        let graph = graph(&[
            ("mylib.a", &["vendor.b", "vendor.c"]),
            ("vendor.b", &[]),
            ("vendor.c", &[]),
        ]);
        let package_layer = vec![Some(Layer::Std), Some(Layer::Alloc), Some(Layer::Core)];
        let layers = module_layers(&graph, &package_layer);
        let handler = Handler::new();
        check_layer_edges_assigned(&graph, &layers, &handler);
        assert_eq!(e5001_count(&handler), 0, "{:?}", handler.diagnostics());
    }

    #[test]
    fn core_to_alloc_is_rejected() {
        let handler = Handler::new();
        check_layer_edges(
            &graph(&[("core.a", &["alloc.b"]), ("alloc.b", &[])]),
            &handler,
        );
        assert_eq!(e5001_count(&handler), 1, "{:?}", handler.diagnostics());
    }

    #[test]
    fn core_to_std_is_rejected() {
        let handler = Handler::new();
        check_layer_edges(
            &graph(&[("core.a", &["std.io"]), ("std.io", &[])]),
            &handler,
        );
        assert_eq!(e5001_count(&handler), 1);
    }

    #[test]
    fn alloc_to_std_is_rejected() {
        let handler = Handler::new();
        check_layer_edges(
            &graph(&[("alloc.a", &["std.io"]), ("std.io", &[])]),
            &handler,
        );
        assert_eq!(e5001_count(&handler), 1);
    }

    #[test]
    fn hidden_transitive_edge_is_not_legalized() {
        // `core.a` reaches `alloc.b` only through the unlabelled `helper`: a
        // packaging trick must not hide the reverse edge (Phase 50 §2.2).
        let handler = Handler::new();
        check_layer_edges(
            &graph(&[
                ("core.a", &["helper"]),
                ("helper", &["alloc.b"]),
                ("alloc.b", &[]),
            ]),
            &handler,
        );
        assert_eq!(e5001_count(&handler), 1, "{:?}", handler.diagnostics());
    }

    #[test]
    fn deep_transitive_chain_is_reported_once() {
        let handler = Handler::new();
        check_layer_edges(
            &graph(&[
                ("core.a", &["core.b"]),
                ("core.b", &["alloc.c"]),
                ("alloc.c", &["alloc.d"]),
                ("alloc.d", &[]),
            ]),
            &handler,
        );
        // Only the `core.b -> alloc.c` boundary crossing is reported; the
        // within-`alloc` edge is not.
        assert_eq!(e5001_count(&handler), 1, "{:?}", handler.diagnostics());
    }

    #[test]
    fn alloc_reaching_std_through_helper_is_reported() {
        let handler = Handler::new();
        check_layer_edges(
            &graph(&[
                ("alloc.a", &["helper"]),
                ("helper", &["std.io"]),
                ("std.io", &[]),
            ]),
            &handler,
        );
        assert_eq!(e5001_count(&handler), 1, "{:?}", handler.diagnostics());
    }

    #[test]
    fn allowed_edges_are_accepted() {
        let handler = Handler::new();
        check_layer_edges(
            &graph(&[
                ("alloc.arc", &["core.atomic"]),
                ("core.atomic", &[]),
                ("std.io", &["core.result", "alloc.string"]),
                ("alloc.string", &["core.result"]),
                ("core.result", &[]),
                ("main", &["core.result", "alloc.string", "std.io"]),
            ]),
            &handler,
        );
        assert_eq!(e5001_count(&handler), 0, "{:?}", handler.diagnostics());
    }

    #[test]
    fn unlabelled_user_module_may_import_any_layer() {
        let handler = Handler::new();
        check_layer_edges(
            &graph(&[
                ("main", &["alloc.string", "std.io"]),
                ("alloc.string", &[]),
                ("std.io", &[]),
            ]),
            &handler,
        );
        assert_eq!(e5001_count(&handler), 0, "{:?}", handler.diagnostics());
    }

    #[test]
    fn qualified_reference_is_an_edge() {
        // A fully-qualified module reference loads a module without an
        // `import`; it is still a dependency.
        let mut graph = graph(&[("core.a", &[]), ("alloc.b", &[])]);
        let main = graph.main();
        graph.get_mut(main).qualified_refs =
            vec![(ModulePath::new(vec![sym("alloc"), sym("b")]), span())];
        let handler = Handler::new();
        check_layer_edges(&graph, &handler);
        assert_eq!(e5001_count(&handler), 1, "{:?}", handler.diagnostics());
    }

    #[test]
    fn missing_target_is_ignored() {
        let handler = Handler::new();
        check_layer_edges(&graph(&[("core.a", &["alloc.missing"])]), &handler);
        assert_eq!(e5001_count(&handler), 0);
    }

    #[test]
    fn determinism_across_runs() {
        let build = || {
            let handler = Handler::new();
            check_layer_edges(
                &graph(&[
                    ("core.a", &["helper1", "alloc.b"]),
                    ("helper1", &["std.io"]),
                    ("alloc.b", &[]),
                    ("std.io", &[]),
                ]),
                &handler,
            );
            handler
                .diagnostics()
                .iter()
                .map(|d| (d.code.clone(), d.message.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(build(), build());
    }

    #[test]
    fn empty_graph_is_a_noop() {
        let handler = Handler::new();
        check_layer_edges(&ModuleGraph::new(), &handler);
        assert_eq!(e5001_count(&handler), 0);
    }
}
