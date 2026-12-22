//! Resolution passes: hoisting, body resolution, dag checks (pure move from `lib.rs`).

use std::collections::{HashMap, HashSet};

use ast::*;
use diag::Diagnostic;
use span::{SourceId, Span};
use symbol::{sym, Symbol};

use super::modules::{ExportMap, ImportTarget, ModuleGraph, ModuleId, ModulePath};
use super::scope::{ModuleScope, Resolver};
use super::table::{
    predicate_property_known, DefId, DefKind, ImportBinding, ModulePackages, ResolveResult,
};
use crate::layers::Layer;
use crate::UseKind;

/// Resolves a parsed crate.
pub fn resolve(krate: &Crate, src: SourceId) -> ResolveResult {
    resolve_configured(krate, src, None)
}

/// Like [`resolve`], but with the selected `--target-triple` (Phase 49 §3.8).
/// It selects the width of the target-dependent `c_*` C integer aliases; `None`
/// means the host profile.
pub fn resolve_configured(
    krate: &Crate,
    src: SourceId,
    target_triple: Option<&str>,
) -> ResolveResult {
    let mut krate = krate.clone();
    let mut resolver = Resolver::new(src);
    resolver.target_triple = target_triple.map(str::to_string);
    resolver.module_sources = vec![src];
    resolver.seed_prelude();
    resolver.collect_items(&krate.items);
    resolver.resolve_items(&mut krate.items);
    resolver.check_predicate_dag(&krate.items);
    resolver.check_export_leaks(&krate, src);
    resolver.finalize_extensions();
    ResolveResult {
        defs: resolver.defs,
        res: resolver.res,
        errors: resolver.errors,
        // One namespace, so the single-file path keeps no per-module table; the
        // driver reads `ExportMap::from_resolution` here (S22).
        module_exports: Vec::new(),
    }
}

/// Resolves a whole module graph (Phase 43 increment 3). `asts` is indexed by
/// `ModuleId` and shares one global [`DefTable`]. Each module is resolved in its
/// own lexical scope: its own declarations plus its **direct** imports only, so
/// visibility is non-transitive. Aliases resolve to the same target as the
/// original name and never allocate a new definition.
///
/// The `asts` are taken mutably because module-qualified access (`m.Item`) is
/// normalized in place to the plain path the rest of the pipeline understands.
pub fn resolve_modules(graph: &ModuleGraph, asts: &mut [Crate]) -> ResolveResult {
    resolve_modules_in(graph, asts, &ModulePackages::single())
}

/// Like [`resolve_modules`], but with package identity for `internal`
/// visibility enforcement (Phase 44 increment 7).
pub fn resolve_modules_in(
    graph: &ModuleGraph,
    asts: &mut [Crate],
    packages: &ModulePackages,
) -> ResolveResult {
    resolve_modules_in_configured(graph, asts, packages, None)
}

/// Like [`resolve_modules_in`], but with the selected `--target-triple`
/// (Phase 49 §3.8). It selects the width of the target-dependent `c_*` C
/// integer aliases; `None` means the host profile.
pub fn resolve_modules_in_configured(
    graph: &ModuleGraph,
    asts: &mut [Crate],
    packages: &ModulePackages,
    target_triple: Option<&str>,
) -> ResolveResult {
    // CR-resolve-10: the whole function pairs each graph module with the crate at
    // the same index. A shorter `asts` used to leave the missing modules' scopes
    // empty (their declarations vanished) and a longer one panicked at the first
    // `graph.modules[id]`; both are caller bugs, so state the precondition once.
    assert_eq!(
        asts.len(),
        graph.len(),
        "`resolve_modules` requires exactly one crate per graph module"
    );
    let count = graph.len();
    let root = graph.get(graph.main()).source;
    let mut resolver = Resolver::new(root);
    resolver.target_triple = target_triple.map(str::to_string);
    resolver.packages = packages.clone();
    resolver.module_scopes = (0..count).map(|_| ModuleScope::default()).collect();
    resolver.module_lookup = graph.by_path.clone();
    resolver.module_paths = graph
        .modules
        .iter()
        .map(|module| module.path.clone())
        .collect();
    resolver.module_sources = graph.modules.iter().map(|module| module.source).collect();
    for module in &graph.modules {
        resolver.source_module.insert(module.source, module.id);
    }
    resolver.seed_prelude();
    resolver.seed_modules(graph, asts);
    resolver.finalize_extensions();
    resolver.finalize_library_extensions();
    resolver.res.task_def = resolver.library_member(crate::prelude::PreludeMember {
        module: "core.task",
        name: "Task",
    });
    for module in &graph.modules {
        let package = resolver.packages.of(module.id.0 as usize);
        let mut path = resolver.packages.qualified(package);
        for segment in module.path.segments() {
            path.push_str("::");
            path.push_str(segment.as_ref());
        }
        resolver.defs.set_module_path(module.source, path);
    }
    // A44-10/G44-10: a definition's diagnostic name includes its package,
    // module and name, distinguishing types with the same declared name.
    let mut def_qualified = HashMap::new();
    let mut def_package = HashMap::new();
    for def in resolver.defs.iter() {
        let Some(&module) = resolver.source_module.get(&def.span.src) else {
            continue;
        };
        if let Some(name) = resolver
            .packages
            .declared_name(resolver.packages.of(module.0 as usize))
        {
            def_package.insert(def.id, name.to_string());
        }
        if let Some(path) = resolver.defs.module_path(def.id) {
            def_qualified.insert(def.id, format!("{path}::{}", def.name));
        }
    }
    resolver.res.def_qualified = def_qualified;
    resolver.res.def_package = def_package;
    // S22: the published names per module (owned declarations plus re-exports),
    // so a dump or a consumer reads the same map the visibility check uses.
    let module_exports = resolver
        .module_scopes
        .iter()
        .map(|scope| scope.exports.clone())
        .collect();
    ResolveResult {
        defs: resolver.defs,
        res: resolver.res,
        errors: resolver.errors,
        module_exports,
    }
}

impl Resolver {
    /// Runs the whole-graph resolution sequence: collect all modules' items,
    /// snapshot per-module exports, bind import targets, then resolve bodies
    /// (Phase 43 §5 steps 2–4).
    pub(crate) fn seed_modules(&mut self, graph: &ModuleGraph, asts: &mut [Crate]) {
        for (id, krate) in asts.iter().enumerate() {
            self.current_module = id;
            self.collect_items(&krate.items);
        }
        // Owned, exported declarations become each module's export table, in
        // source order so a duplicate name always resolves the same way
        // (CR-resolve-06).
        let exported = ExportMap::exported_in_source_order(&self.defs, &self.res);
        for def in exported {
            let (src, name) = {
                let data = self.defs.get(def);
                (data.span.src, data.name.clone())
            };
            if let Some(&module) = self.source_module.get(&src) {
                self.module_scopes[module.0 as usize]
                    .exports
                    .insert_first(name, def);
            }
        }
        // Re-export the existing math primitives by identity. This keeps
        // the SIMD and parallel reduction rules of unqualified calls intact.
        let math = ModulePath::new([sym("std"), sym("math")]);
        if let Some(module) = self.module_lookup.get(&math) {
            let exports = &mut self.module_scopes[module.0 as usize].exports;
            for &name in crate::prelude::MATH_EXPORTS {
                let key = sym(name);
                exports.insert_first(key.clone(), self.prelude_values[&key]);
            }
        }
        // S22 (Phase 43 §5.7): `export import a.b.Name;` publishes the target
        // declaration under its own name, so a consumer imports it from this
        // module. Runs before any import target is bound, so a chain of
        // re-exports resolves in one go.
        self.seed_reexports(graph);
        // Phase 50 I2 §2.5: seed the fixed prelude members that are library
        // declarations (`Ordering`, `Iterator`) from their owning module
        // exports, so they resolve in every module without an `import`.
        self.seed_library_prelude();
        self.seed_destructor_protocol();
        self.seed_comparison_protocols();
        self.seed_atomic_types();
        self.seed_cancellation_check();
        self.seed_sync_types();
        self.seed_context_type();
        self.seed_fixed_array_alias();
        self.seed_string_conversion();
        for (id, module) in graph.modules.iter().enumerate() {
            self.current_module = id;
            self.resolve_imports(graph, module.id);
        }
        // Keep injected prelude declarations first. Allocate entry-module
        // body locals last so they cannot renumber dependency methods.
        let main = graph.main().0 as usize;
        self.current_module = main;
        let injected = asts[main]
            .items
            .iter()
            .take_while(|item| item.span().src != graph.get(graph.main()).source)
            .count();
        self.resolve_items(&mut asts[main].items[..injected]);
        let first = self.errors.len();
        for (id, krate) in asts.iter_mut().enumerate() {
            if id != main {
                self.current_module = id;
                self.resolve_items(&mut krate.items);
                self.check_predicate_dag(&krate.items);
            }
        }
        let before = self.errors.len();
        self.current_module = main;
        self.resolve_items(&mut asts[main].items[injected..]);
        self.check_predicate_dag(&asts[main].items);
        // Preserve diagnostic publication order.
        self.errors[first..].rotate_left(before - first);
        // Phase 43 §5.6 (**E4304**): a module declaration may not share a name
        // with an `import` binding. The module scope is consulted before
        // `imports`, so a local declaration used to silence the import silently.
        // Runs after `resolve_items`, when both sides are known.
        for id in 0..asts.len() {
            let mut collisions: Vec<(Symbol, DefId)> = Vec::new();
            {
                let scope = &self.module_scopes[id];
                for name in scope.imports.keys() {
                    if let Some(def) = scope
                        .types
                        .get(name)
                        .or_else(|| scope.values.get(name))
                        .copied()
                    {
                        collisions.push((name.clone(), def));
                    }
                }
            }
            for (name, def) in collisions {
                let span = self.defs.get(def).span;
                self.errors.push(
                    Diagnostic::error(
                        "E4304",
                        format!("the declaration `{name}` conflicts with an import binding"),
                    )
                    .with_primary(span, "conflicting binding")
                    .with_note(Diagnostic::note(
                        "a declaration and an import may not share a name; rename one, or import \
                         the declaration under an alias",
                    )),
                );
            }
        }
        for (id, krate) in asts.iter().enumerate() {
            self.check_export_leaks(krate, graph.modules[id].source);
        }
    }

    /// Phase 50 I2 §2.5: make the fixed prelude members that are **library
    /// declarations** visible in every module without an `import`, exactly as
    /// the compiler `Result` builtin is. Only the modules named by
    /// [`PRELUDE_MEMBERS`](crate::prelude::PRELUDE_MEMBERS) are consulted and
    /// only their named export is seeded, so no declaration beyond the fixed set
    /// can join the prelude implicitly (that would be **E5004**, §2.5).
    pub(crate) fn seed_library_prelude(&mut self) {
        for member in crate::prelude::PRELUDE_MEMBERS {
            let segments: Vec<Symbol> = member.module.split('.').map(sym).collect();
            let path = ModulePath::new(segments);
            let Some(module) = self.module_lookup.get(&path).copied() else {
                continue;
            };
            let name = sym(member.name);
            if let Some(def) = self.module_scopes[module.0 as usize].exports.get(&name) {
                self.prelude_types.insert(name, def);
                self.res.library_prelude.push(def);
            }
        }
    }

    /// Phase 50 I4 (**P50-07-R4**): records the compiler-known destructor
    /// protocol (`core.ops.Drop`) by owning module path, so the property
    /// derivation can recognize conformance without consulting names. A
    /// single-file resolution has no library modules, so the protocol is simply
    /// absent there.
    pub(crate) fn seed_destructor_protocol(&mut self) {
        let member = crate::prelude::DESTRUCTOR_PROTOCOL;
        let segments: Vec<Symbol> = member.module.split('.').map(sym).collect();
        let path = ModulePath::new(segments);
        let Some(module) = self.module_lookup.get(&path).copied() else {
            return;
        };
        if let Some(def) = self.module_scopes[module.0 as usize]
            .exports
            .get(&sym(member.name))
        {
            self.res.destructor_iface = Some(def);
        }
    }

    /// S18 (phase 50 §3.2): records the compiler-known equality and ordering
    /// protocols (`core.cmp.Equatable` / `core.cmp.Comparable`) by owning module
    /// path, so the operator resolution recognizes conformance without
    /// consulting names. A single-file resolution has no library modules, so the
    /// protocols are simply absent there and `==`/`<` keep their built-in
    /// meaning (a user type stays **E0301**).
    pub(crate) fn seed_comparison_protocols(&mut self) {
        self.res.equatable_iface = self.library_member(crate::prelude::EQUATABLE_PROTOCOL);
        let hash_member = |name| {
            self.library_member(crate::prelude::PreludeMember {
                module: "core.hash",
                name,
            })
        };
        self.res.map_hasher = hash_member("Hasher").zip(hash_member("DefaultHasher"));
        self.res.comparable_iface = self.library_member(crate::prelude::COMPARABLE_PROTOCOL);
    }

    /// The definition of a library module's named export, when that module is
    /// loaded (`None` in a single-file compilation).
    fn library_member(&self, member: crate::prelude::PreludeMember) -> Option<DefId> {
        let segments: Vec<Symbol> = member.module.split('.').map(sym).collect();
        let path = ModulePath::new(segments);
        let module = self.module_lookup.get(&path).copied()?;
        self.module_scopes[module.0 as usize]
            .exports
            .get(&sym(member.name))
    }

    /// Phase 47 increment F: records the compiler-recognized atomic types of
    /// `core.atomic` (`Atomic<T>` and `AtomicOrdering`) by owning module path, so
    /// the atomic primitives recognize the receiver and its ordering argument
    /// without consulting names. A single-file resolution has no library modules,
    /// so both are simply absent there.
    /// Phase 47 §35.2: records the compiler-recognized cancellation checkpoint of
    /// `core.cancellation` by owning module path, as the atomic and sync surfaces are.
    pub(crate) fn seed_cancellation_check(&mut self) {
        let member = crate::prelude::CANCELLATION_CHECK;
        let segments: Vec<Symbol> = member.module.split('.').map(sym).collect();
        let path = ModulePath::new(segments);
        let Some(module) = self.module_lookup.get(&path).copied() else {
            return;
        };
        let exports = &self.module_scopes[module.0 as usize].exports;
        self.res.cancellation_check = exports.get(&sym(member.name));
    }

    pub(crate) fn seed_atomic_types(&mut self) {
        let member = crate::prelude::ATOMIC_TYPE;
        let segments: Vec<Symbol> = member.module.split('.').map(sym).collect();
        let path = ModulePath::new(segments);
        let Some(module) = self.module_lookup.get(&path).copied() else {
            return;
        };
        let exports = &self.module_scopes[module.0 as usize].exports;
        self.res.atomic_type = exports.get(&sym(member.name));
        self.res.atomic_ordering = exports.get(&sym(crate::prelude::ATOMIC_ORDERING.name));
    }

    /// Phase 47 increment F.2: records the compiler-recognized protected value of
    /// `std.sync` (`Shared<T, Policy>`) by owning module path. Its `read`/`write`
    /// operations are compiler-owned, so the type is recognized the same way the
    /// destructor protocol and the atomic types are.
    pub(crate) fn seed_sync_types(&mut self) {
        let member = crate::prelude::SYNC_SHARED;
        let segments: Vec<Symbol> = member.module.split('.').map(sym).collect();
        let path = ModulePath::new(segments);
        let Some(module) = self.module_lookup.get(&path).copied() else {
            return;
        };
        let exports = &self.module_scopes[module.0 as usize].exports;
        self.res.shared_type = exports.get(&sym(member.name));
        // The same module owns the `RwLock` policy marker, so it is read from the
        // same export scope.
        self.res.rwlock_policy = exports.get(&sym(crate::prelude::SYNC_RWLOCK.name));
        self.res.mutex_policy = exports.get(&sym(crate::prelude::SYNC_MUTEX.name));
    }

    /// Phase 51 51A (Design §3.1): records the bootstrap context of `std.context`
    /// by owning module path, the way the destructor protocol and the atomic/sync
    /// types are recorded. The entry rule recognizes a `main` parameter by this
    /// declaration, so a user type named `ProcessContext` is inert.
    pub(crate) fn seed_context_type(&mut self) {
        let member = crate::prelude::STD_CONTEXT;
        let segments: Vec<Symbol> = member.module.split('.').map(sym).collect();
        let path = ModulePath::new(segments);
        let Some(module) = self.module_lookup.get(&path).copied() else {
            return;
        };
        let exports = &self.module_scopes[module.0 as usize].exports;
        self.res.process_context = exports.get(&sym(member.name));
    }

    /// Phase 54 rev 14 (A54-02): records the library `alloc.array.Array` by owning module
    /// path, like [`Self::seed_context_type`], so the checker can tell it from a user type of
    /// the same name when it meets the two-argument spelling `Array<T, N>`.
    pub(crate) fn seed_fixed_array_alias(&mut self) {
        let member = crate::prelude::ALLOC_ARRAY_TYPE;
        let segments: Vec<Symbol> = member.module.split('.').map(sym).collect();
        let path = ModulePath::new(segments);
        let Some(module) = self.module_lookup.get(&path).copied() else {
            return;
        };
        let exports = &self.module_scopes[module.0 as usize].exports;
        self.res.fixed_array_alias = exports.get(&sym(member.name));
    }

    /// Phase 03 section 5.11 item 6: records the owning `alloc.string.String` and its conversion
    /// function by owning module path.
    pub(crate) fn seed_string_conversion(&mut self) {
        self.res.owned_string_type = self.library_member(crate::prelude::ALLOC_STRING_TYPE);
        self.res.string_conversion = self.library_member(crate::prelude::STRING_CONVERSION);
        self.res.parallel_record = self.library_member(crate::prelude::PARALLEL_RECORD);
        self.res.parallel_record_node = self.library_member(crate::prelude::PARALLEL_RECORD_NODE);
        self.res.parallel_step = self.library_member(crate::prelude::PARALLEL_STEP);
        self.defs.concurrent_map_type = self.library_member(crate::prelude::PreludeMember {
            module: "std.sync",
            name: "ConcurrentMap",
        });
        self.defs.log_queue_type = self.library_member(crate::prelude::PreludeMember {
            module: "std.log",
            name: "Queue",
        });
        self.defs.cancel_token_type = self.library_member(crate::prelude::PreludeMember {
            module: "core.cancellation",
            name: "CancelToken",
        });
    }

    /// Validates exported API visibility (Phase 43 §33, **E4307**): an exported
    /// declaration may not name a declaration owned by the same module that is
    /// not itself exported. Imported declarations are exported by construction,
    /// so only same-module references are checked.
    pub(crate) fn check_export_leaks(&mut self, krate: &Crate, module_source: SourceId) {
        let local_predicates: HashMap<Symbol, DefId> = krate
            .items
            .iter()
            .filter_map(|item| match item.unexport() {
                Item::TypePredicate(decl) => {
                    self.res.def_of(decl.id).map(|def| (decl.name.clone(), def))
                }
                _ => None,
            })
            .collect();
        for item in &krate.items {
            if diag::cancel::is_cancelled() {
                break;
            }
            let Item::Export(decl) = item else {
                continue;
            };
            let mut types = Vec::new();
            let mut consts = Vec::new();
            let mut predicates = Vec::new();
            collect_surface_types(&decl.item, &mut types, &mut consts, &mut predicates);
            for (id, span) in types {
                if let Some(def) = self.res.def_of(id) {
                    self.report_export_leak(def, span, module_source);
                }
            }
            for (id, span) in consts {
                if let Some(def) = self.res.def_of(id) {
                    if self.defs.get(def).kind == DefKind::Const {
                        self.report_export_leak(def, span, module_source);
                    }
                }
            }
            for (name, span) in predicates {
                if let Some(&def) = local_predicates.get(&name) {
                    self.report_export_leak(def, span, module_source);
                }
            }
            if let Item::Overload(overload) = decl.item.unexport() {
                if let Some(group) = self.res.def_of(overload.id) {
                    let members = self
                        .res
                        .overload_groups
                        .get(&group)
                        .cloned()
                        .unwrap_or_default();
                    for member in members {
                        let span = self.defs.get(member).span;
                        self.report_export_leak(member, span, module_source);
                    }
                }
            }
        }
    }

    pub(crate) fn report_export_leak(&mut self, def: DefId, span: Span, module_source: SourceId) {
        let (name, definition, kind) = {
            let data = self.defs.get(def);
            (data.name.clone(), data.span, data.kind)
        };
        if !matches!(
            kind,
            DefKind::Struct
                | DefKind::Enum
                | DefKind::Class
                | DefKind::Distinct
                | DefKind::Interface
                | DefKind::Fn
                | DefKind::Predicate
                | DefKind::Const
        ) || self.res.exported.contains(&def)
        {
            return;
        }
        if self.res.internal.contains(&def) {
            self.errors.push(
                Diagnostic::error(
                    "E4417",
                    format!("exported API leaks package-internal declaration `{name}`"),
                )
                .with_primary(
                    span,
                    "exposes a declaration visible only within its package",
                )
                .with_note(
                    Diagnostic::note("declared here")
                        .with_primary(definition, "`internal` declaration"),
                ),
            );
            return;
        }
        if definition.src != module_source {
            return;
        }
        self.errors.push(
            Diagnostic::error(
                "E4307",
                format!("exported API leaks private declaration `{name}`"),
            )
            .with_primary(span, "references a declaration that is not exported")
            .with_note(
                Diagnostic::note("declared here")
                    .with_primary(definition, "not exported from this module"),
            ),
        );
    }

    /// Resolves one module's `import` declarations to targets, reporting
    /// **E4305** when a declaration import names a non-exported declaration.
    /// Phase 48 I2: an explicit import whose target is a named exported
    /// extension binds its lexical name (or alias) and activates the
    /// extension; importing a containing module does not.
    /// S22 (Phase 43 §5.7): the re-exports of every module, to a fixpoint.
    ///
    /// The target is looked up in the **parent** module's export map, which is
    /// why this runs before `resolve_imports`: a module may re-export a name it
    /// itself imported from another re-exporter (`a` -> `b` -> `c`), and the
    /// fixpoint settles the chain without a second resolution. An owned
    /// declaration of the same name wins (`insert_first`; the collision is
    /// already **E4304** at the binding), and an item set is skipped - it is not
    /// importable at all (**E5509**).
    fn seed_reexports(&mut self, graph: &ModuleGraph) {
        // A re-export publishes a declaration **outside** its module, so only an
        // `export`ed one qualifies. An `internal` declaration is package-visible
        // (`E4416`) and the export map is consulted before the package check, so
        // publishing it would hand it to another package: one diagnostic, once
        // per binding (the fixpoint below must not repeat it).
        for (id, module) in graph.modules.iter().enumerate() {
            let _ = id;
            for binding in &module.imports {
                if !binding.exported || binding.path.len() < 2 {
                    continue;
                }
                let full = ModulePath::new(binding.path.iter().cloned());
                let (Some(parent), Some(name)) = (full.parent(), binding.path.last().cloned())
                else {
                    continue;
                };
                let Some(parent_id) = graph.module_for(&parent) else {
                    continue;
                };
                let scope = &self.module_scopes[parent_id.0 as usize];
                if scope.exports.contains(&name) {
                    continue;
                }
                let owned = scope
                    .types
                    .get(&name)
                    .or_else(|| scope.values.get(&name))
                    .copied();
                if let Some(def) = owned {
                    if self.res.internal.contains(&def) {
                        self.errors.push(
                            Diagnostic::error(
                                "E4416",
                                format!("`{name}` is `internal` and cannot be re-exported"),
                            )
                            .with_primary(binding.span, "a re-export publishes outside the package")
                            .with_note(
                                Diagnostic::note("declared here").with_primary(
                                    self.defs.get(def).span,
                                    "`internal` declaration",
                                ),
                            ),
                        );
                    }
                }
            }
        }
        let mut changed = true;
        while changed {
            changed = false;
            for (id, module) in graph.modules.iter().enumerate() {
                for binding in &module.imports {
                    if !binding.exported || binding.path.len() < 2 {
                        continue;
                    }
                    let full = ModulePath::new(binding.path.iter().cloned());
                    let Some(parent) = full.parent() else {
                        continue;
                    };
                    let Some(name) = binding.path.last().cloned() else {
                        continue;
                    };
                    let Some(parent_id) = graph.module_for(&parent) else {
                        continue;
                    };
                    let Some(def) = self.module_scopes[parent_id.0 as usize].exports.get(&name)
                    else {
                        continue;
                    };
                    if self.defs.get(def).kind == DefKind::BuildInput {
                        continue;
                    }
                    if self.module_scopes[id].exports.insert_first(name, def) {
                        changed = true;
                    }
                }
            }
        }
    }

    pub(crate) fn resolve_imports(&mut self, graph: &ModuleGraph, id: ModuleId) {
        let caller_src = self
            .module_sources
            .get(id.0 as usize)
            .copied()
            .unwrap_or(self.src);
        let imports = graph.get(id).imports.clone();
        for binding in imports {
            let full = ModulePath::new(binding.path.iter().cloned());
            if let Some(module) = graph.module_for(&full) {
                // S22 (§5.7): a re-export publishes a declaration; a module
                // binding stays local to the module that imported it.
                if binding.exported {
                    self.errors.push(
                        Diagnostic::error("E4306", "a module cannot be re-exported")
                            .with_primary(binding.span, "this path names a module")
                            .with_note(Diagnostic::note(
                                "re-export one declaration (`export import a.b.Name;`); \
                                 a module binding is private to the importing module",
                            )),
                    );
                }
                self.module_scopes[id.0 as usize]
                    .imports
                    .insert(binding.local_name.clone(), ImportTarget::Module(module));
                continue;
            }
            let Some(parent) = full.parent() else {
                continue;
            };
            let Some(module) = graph.module_for(&parent) else {
                continue;
            };
            let Some(name) = binding.path.last().cloned() else {
                continue;
            };
            if let Some(def) = self.module_item(module, &name, binding.span, false) {
                // Phase 55 §2.3 item 8 (P55-04): an import whose target is an item
                // set is **E5509**. The binding is kept so the use resolves and the
                // import is the only diagnostic (the declaration site reports the
                // other half when the set was published at all).
                if self.defs.get(def).kind == DefKind::BuildInput {
                    self.errors.push(item_set_locality(
                        binding.span,
                        &format!("`{name}` is an item set and cannot be imported"),
                        "the set is local to its declaring module",
                    ));
                }
                self.module_scopes[id.0 as usize]
                    .imports
                    .insert(binding.local_name.clone(), ImportTarget::Def(def));
                self.res
                    .import_targets
                    .insert((caller_src, binding.local_name.clone()), def);
                if binding.alias.is_some() {
                    self.res
                        .explicit_aliases
                        .insert((caller_src, binding.local_name.clone()), def);
                }
                if self.defs.get(def).kind == DefKind::Extension {
                    self.res
                        .imported_extensions
                        .entry(caller_src)
                        .or_default()
                        .insert(def);
                }
            }
        }
    }

    // -- pass A: hoisting --------------------------------------------------

    /// Phase 48 I2: computes the per-module active extension set (§5.6):
    /// locally declared extensions ∪ explicitly imported named exported
    /// extensions ∪ (rev 15) packs declared by a type's own module, for every
    /// module that reaches that module through an import. Extensions whose
    /// declaring source is not a known module are the synthetic prelude
    /// exemption (active in every module, §5.12).
    pub(crate) fn finalize_extensions(&mut self) {
        let known: HashSet<SourceId> = self.module_sources.iter().copied().collect();
        let mut active: HashMap<SourceId, HashSet<DefId>> = HashMap::new();
        let mut global: HashSet<DefId> = HashSet::new();
        let mut index = 0u32;
        let len = self.defs.len() as u32;
        while index < len {
            let def = DefId(index);
            let (kind, src) = {
                let data = self.defs.get(def);
                (data.kind, data.span.src)
            };
            if kind == DefKind::Extension {
                active.entry(src).or_default().insert(def);
                if !known.contains(&src) {
                    global.insert(def);
                }
            }
            index += 1;
        }
        for (src, set) in &self.res.imported_extensions {
            active.entry(*src).or_default().extend(set.iter().copied());
        }

        // Phase 48 rev 15 (S20), §5.6 P48.5.6.e: a pack declared by its receiver
        // type's own module is active in every module that reaches that module
        // through an import. Measured: a builtin receiver (`extension Zero for
        // i32`) shares the calling file's dummy span, so the builtin kind is
        // excluded explicitly, not by comparing sources.
        let implicit = self.implicit_packs();
        if !implicit.is_empty() {
            for (module, caller, reached) in self.reached_sources() {
                for &(pack, package) in &implicit {
                    if let Some(required) = package {
                        if self.packages.of(module) != required {
                            continue;
                        }
                    }
                    if reached.contains(&self.defs.get(pack).span.src) {
                        active.entry(caller).or_default().insert(pack);
                    }
                }
            }
        }

        self.res.active_extensions = active;
        self.res.global_extensions = global;
    }

    /// Phase 48 rev 15 (S20): the module sources each module reaches through its
    /// **own** imports — the target module of a module import, and the defining
    /// source of an imported declaration. Fully-qualified paths and transitive
    /// imports contribute nothing (§5.6 P48.5.6.e condition 2).
    fn reached_sources(&self) -> Vec<(usize, SourceId, HashSet<SourceId>)> {
        let mut reached = Vec::new();
        for (module, &source) in self.module_sources.iter().enumerate() {
            let Some(scope) = self.module_scopes.get(module) else {
                continue;
            };
            let mut sources = HashSet::new();
            for target in scope.imports.values() {
                match target {
                    ImportTarget::Module(target) => {
                        if let Some(&src) = self.module_sources.get(target.0 as usize) {
                            sources.insert(src);
                        }
                    }
                    ImportTarget::Def(def) => {
                        sources.insert(self.defs.get(*def).span.src);
                    }
                }
            }
            reached.push((module, source, sources));
        }
        reached
    }

    /// Phase 48 rev 15 (S20): every pack that may activate implicitly — declared
    /// by the module that declares its receiver type, with a receiver that is a
    /// module declaration. The second element is the package the pack is limited
    /// to when it is `internal` (package-visible) rather than `export`ed; a
    /// non-exported pack never leaves its module and is not listed.
    fn implicit_packs(&self) -> Vec<(DefId, Option<u32>)> {
        let mut packs = Vec::new();
        for def in self.defs.iter() {
            if def.kind != DefKind::Extension {
                continue;
            }
            let Some(Some(receiver)) = self.res.extension_receiver.get(&def.id) else {
                continue;
            };
            let receiver = self.defs.get(*receiver);
            if receiver.kind == DefKind::BuiltinType || receiver.span.src != def.span.src {
                continue;
            }
            let package = if self.res.exported.contains(&def.id) {
                None
            } else if self.res.internal.contains(&def.id) {
                self.source_module
                    .get(&def.span.src)
                    .map(|module| self.packages.of(module.0 as usize))
            } else {
                continue;
            };
            packs.push((def.id, package));
        }
        packs
    }

    /// Phase 50 I1 §2.5: marks every extension declared by a standard-library
    /// layer module so the type checker can report an implicit activation by a
    /// library import as **E5004** instead of the generic Phase 48 **E4806**.
    /// The layer is package-aware (a package named `core`/`alloc`/`std` labels
    /// all its modules) and otherwise falls back to the reserved module root.
    pub(crate) fn finalize_library_extensions(&mut self) {
        let mut library = HashSet::new();
        for &extension in self.res.extension_block_of_method.values() {
            let source = self.defs.get(extension).span.src;
            let Some(&module) = self.source_module.get(&source) else {
                continue;
            };
            let index = module.0 as usize;
            let package_layer = Layer::of_package(&self.packages.name(self.packages.of(index)));
            let path_layer = self.module_paths.get(index).and_then(Layer::of_path);
            if package_layer.or(path_layer).is_some() {
                library.insert(extension);
            }
        }
        self.res.library_extensions = library;
    }

    pub(crate) fn collect_items(&mut self, items: &[Item]) {
        for item in items {
            self.define_item(item);
        }
    }

    pub(crate) fn define_item(&mut self, item: &Item) {
        match item {
            // Phase 55 §2.2: the item-level expansion runs before resolution, so
            // a block never reaches this pass.
            Item::ItemWhen(_) => {}
            Item::ForType(_) => {}
            // `export <decl>` is transparent: define the inner declaration and
            // record it as exported (Phase 43).
            Item::Export(decl) => {
                // Phase 55 §2.3 item 8 (P55-04): an item set is used in the module
                // that declares it, so publishing one is **E5509**.
                if let Item::BuildInput(set) = decl.item.as_ref() {
                    self.errors.push(item_set_locality(
                        set.span,
                        "an item set cannot be exported",
                        "used only in its declaring module",
                    ));
                }
                // Phase 48 I2: an exported extension must be named (§5.7 /
                // §12 item 5). `export extension Receiver { ... }` is **E4807**.
                if let Item::Extend(ext) = decl.item.unexport() {
                    if ext.name.is_none() {
                        self.errors.push(
                            Diagnostic::error("E4807", "an exported extension must be named")
                                .with_primary(
                                    ext.name_span,
                                    "add `export extension Name for Receiver`",
                                )
                                .with_note(Diagnostic::note(
                                    "an anonymous extension is active only in its declaring \
                                 module and cannot be exported",
                                )),
                        );
                    }
                }
                self.define_item(&decl.item);
                if let Some(def) = self.res.def_of(item_node_id(&decl.item)) {
                    self.res.exported.insert(def);
                }
            }
            // `internal <decl>` is transparent: define the inner declaration and
            // record it as package-visible (Phase 44).
            Item::Internal(decl) => {
                // Phase 55 §2.3 item 8 (P55-04): package visibility is still
                // visibility, so `internal build input` is **E5509** too.
                if let Item::BuildInput(set) = decl.item.as_ref() {
                    self.errors.push(item_set_locality(
                        set.span,
                        "an item set cannot be made package-visible",
                        "used only in its declaring module",
                    ));
                }
                self.define_item(&decl.item);
                if let Some(def) = self.res.def_of(item_node_id(&decl.item)) {
                    self.res.internal.insert(def);
                }
            }
            Item::Import(decl) => self.record_import(decl),
            // Phase 49 §7.1: an integrated C import binds its generated
            // namespace name as a module import (`import name;`), so qualified
            // `name.member` access resolves through the generated module.
            Item::CImport(decl) => self.record_c_import(decl),
            Item::Struct(decl) => self.define_struct(decl),
            Item::Enum(decl) => self.define_enum(decl),
            Item::Fn(decl) => self.define_fn(decl),
            Item::Interface(decl) => self.define_interface(decl),
            Item::Overload(decl) => self.define_overload(decl),
            // Classes/extensions are collected in later increments.
            Item::Class(decl) => self.define_class(decl),
            Item::Distinct(decl) => {
                if !self.defined_items.insert(decl.id) {
                    return;
                }
                let def = self.defs.alloc(
                    DefKind::Distinct,
                    decl.name.clone(),
                    decl.span,
                    decl.name_span,
                    None,
                    None,
                );
                self.res.node_def.insert(decl.id, def);
                self.insert_type(decl.name.clone(), def, decl.span);
            }
            Item::Extend(decl) => self.define_extension(decl),
            Item::Implements(_) => {}
            Item::TypePredicate(decl) => self.define_predicate(decl),
            Item::TypeAlias(decl) => {
                if !self.defined_items.insert(decl.id) {
                    return;
                }
                let key = (self.current_module, decl.name.clone());
                if self.type_aliases.contains_key(&key) || self.lookup_type(&decl.name).is_some() {
                    self.errors.push(
                        Diagnostic::error(
                            "E0203",
                            format!("the name `{}` is defined more than once", decl.name),
                        )
                        .with_primary(decl.span, "duplicate type name"),
                    );
                    return;
                }
                self.type_aliases.insert(key, decl.ty.clone());
            }
            // `build generator` is rejected at parsing (phase 55 §2.4 item 1,
            // E5508), so it defines no name and contributes no declaration.
            Item::BuildGenerator(_) => {}
            Item::BuildInput(decl) => {
                if !self.defined_items.insert(decl.id) {
                    return;
                }
                let def = self.defs.alloc(
                    DefKind::BuildInput,
                    decl.name.clone(),
                    decl.span,
                    decl.name_span,
                    None,
                    None,
                );
                self.res.node_def.insert(decl.id, def);
                // Through `insert_value` (like every other value definition) so a
                // duplicate `let`/`const`/`build input` is E0203, instead of
                // silently overwriting the first.
                self.insert_value(decl.name.clone(), def, decl.span);
            }
            Item::Const(decl) => {
                if !self.defined_items.insert(decl.id) {
                    return;
                }
                let def = self.defs.alloc(
                    DefKind::Const,
                    decl.name.clone(),
                    decl.span,
                    decl.name_span,
                    None,
                    None,
                );
                self.res.node_def.insert(decl.id, def);
                // Through `insert_value` (like every other value definition) so a
                // duplicate `let`/`const`/`build input` is E0203, instead of
                // silently overwriting the first.
                self.insert_value(decl.name.clone(), def, decl.span);
            }
            Item::Global(decl) => {
                if !self.defined_items.insert(decl.id) {
                    return;
                }
                let def = self.defs.alloc(
                    DefKind::Global,
                    decl.name.clone(),
                    decl.span,
                    decl.name_span,
                    None,
                    None,
                );
                self.res.node_def.insert(decl.id, def);
                // Through `insert_value` (like every other value definition) so a
                // duplicate `let`/`const`/`build input` is E0203, instead of
                // silently overwriting the first.
                self.insert_value(decl.name.clone(), def, decl.span);
            }
        }
    }

    /// Records an `import` without creating a definition or resolving a target
    /// (Phase 43 increment 1).
    pub(crate) fn record_import(&mut self, decl: &ImportDecl) {
        let local_name = decl
            .alias
            .clone()
            .or_else(|| decl.path.last().cloned())
            .unwrap_or_else(|| sym("<error>"));
        let local_name_span = decl
            .alias_span
            .or_else(|| decl.segment_spans.last().copied())
            .unwrap_or(decl.span);
        self.res.imports.push(ImportBinding {
            local_name,
            local_name_span,
            path: decl.path.clone(),
            path_spans: decl.segment_spans.clone(),
            alias: decl.alias.clone(),
            alias_span: decl.alias_span,
            span: decl.span,
            exported: decl.exported,
        });
    }

    /// Records an integrated C import (Phase 49 §7.1) as a module import of the
    /// generated namespace name: `import c "h" as name` behaves like
    /// `import name`, binding `name` to the generated module.
    pub(crate) fn record_c_import(&mut self, decl: &CImportDecl) {
        self.res.imports.push(ImportBinding {
            local_name: decl.alias.clone(),
            local_name_span: decl.alias_span,
            path: vec![decl.alias.clone()],
            path_spans: vec![decl.alias_span],
            alias: None,
            alias_span: Some(decl.alias_span),
            span: decl.span,
            exported: false,
        });
    }

    pub(crate) fn define_predicate(&mut self, decl: &TypePredicateDecl) {
        if !self.defined_items.insert(decl.id) {
            return;
        }
        // CR-resolve-11: two predicates with one name in a module used to
        // overwrite each other in `predicate_defs` silently, so a `where P<T>`
        // bound bound to the second while `Apply` reported against the same map.
        // The module-local declaration set makes the duplicate E0203, like every
        // other top-level name.
        if let Some(prev) = self.scope().predicates.get(&decl.name).copied() {
            self.errors.push(
                Diagnostic::error(
                    "E0203",
                    format!(
                        "the type predicate name `{}` is defined multiple times",
                        decl.name
                    ),
                )
                .with_primary(decl.span, "redefined here")
                .with_note(
                    Diagnostic::note("previous definition")
                        .with_primary(self.defs.get(prev).span, "first defined here"),
                ),
            );
            return;
        }
        let def = self.defs.alloc(
            DefKind::Predicate,
            decl.name.clone(),
            decl.span,
            decl.name_span,
            None,
            None,
        );
        self.res.node_def.insert(decl.id, def);
        self.res.predicate_defs.insert(decl.name.clone(), def);
        self.scope_mut().predicates.insert(decl.name.clone(), def);
    }

    pub(crate) fn define_overload(&mut self, decl: &OverloadDecl) {
        if !self.defined_items.insert(decl.id) {
            return;
        }
        let def = self.defs.alloc(
            DefKind::OverloadGroup,
            decl.name.clone(),
            decl.span,
            decl.name_span,
            None,
            None,
        );
        self.res.node_def.insert(decl.id, def);
        self.insert_value(decl.name.clone(), def, decl.span);
    }

    /// Phase 48 I2: defines an `extension` block's declaration identity. A named
    /// extension gets a symbol in the module's extension namespace (identity),
    /// which does not enter the value or type namespace; an anonymous extension
    /// gets the placeholder name `extension` and is never addressable by name.
    pub(crate) fn define_extension(&mut self, decl: &ExtendBlock) {
        if !self.defined_items.insert(decl.id) {
            return;
        }
        let name = decl.name.clone().unwrap_or_else(|| sym("extension"));
        let def = self.defs.alloc(
            DefKind::Extension,
            name,
            decl.span,
            decl.name_span,
            None,
            None,
        );
        self.res.node_def.insert(decl.id, def);
        if let Some(ext_name) = &decl.name {
            let previous = self.scope().extensions.get(ext_name).copied();
            if let Some(prev) = previous {
                self.errors.push(
                    Diagnostic::error(
                        "E0203",
                        format!("the extension name `{ext_name}` is defined multiple times"),
                    )
                    .with_primary(decl.name_span, "redefined here")
                    .with_note(
                        Diagnostic::note("previous definition")
                            .with_primary(self.defs.get(prev).span, "first defined here"),
                    ),
                );
                return;
            }
            self.scope_mut().extensions.insert(ext_name.clone(), def);
        }
    }

    pub(crate) fn define_interface(&mut self, decl: &InterfaceDecl) {
        if !self.defined_items.insert(decl.id) {
            return;
        }
        let def = self.defs.alloc(
            DefKind::Interface,
            decl.name.clone(),
            decl.span,
            decl.name_span,
            None,
            None,
        );
        self.res.node_def.insert(decl.id, def);
        self.insert_type(decl.name.clone(), def, decl.span);
    }

    pub(crate) fn define_struct(&mut self, decl: &StructDecl) {
        if !self.defined_items.insert(decl.id) {
            return;
        }
        let def = self.defs.alloc(
            DefKind::Struct,
            decl.name.clone(),
            decl.span,
            decl.name_span,
            None,
            None,
        );
        self.res.node_def.insert(decl.id, def);
        self.insert_type(decl.name.clone(), def, decl.span);
        // Structs are value constructors: `User(...)`.
        self.insert_value(decl.name.clone(), def, decl.span);
        let params = self.define_generics(&decl.generics);
        self.res.decl_generics.insert(def, params);

        let mut seen: HashMap<Symbol, Span> = HashMap::new();
        for (index, field) in decl.fields.iter().enumerate() {
            let fdef = self.defs.alloc(
                DefKind::Field,
                field.name.clone(),
                field.span,
                field.name_span,
                Some(def),
                Some(index as u32),
            );
            self.res.node_def.insert(field.id, fdef);
            if let Some(prev) = seen.insert(field.name.clone(), field.span) {
                self.errors.push(
                    Diagnostic::error(
                        "E0204",
                        format!("the field `{}` is defined multiple times", field.name),
                    )
                    .with_primary(field.span, "redefined here")
                    .with_note(
                        Diagnostic::note("previous field").with_primary(prev, "first defined here"),
                    ),
                );
            }
        }
    }

    pub(crate) fn define_class(&mut self, decl: &ClassDecl) {
        if !self.defined_items.insert(decl.id) {
            return;
        }
        let def = self.defs.alloc(
            DefKind::Class,
            decl.name.clone(),
            decl.span,
            decl.name_span,
            None,
            None,
        );
        self.res.node_def.insert(decl.id, def);
        self.insert_type(decl.name.clone(), def, decl.span);
        // Classes are constructors: `User(...)`.
        self.insert_value(decl.name.clone(), def, decl.span);
        let params = self.define_generics(&decl.generics);
        self.res.decl_generics.insert(def, params);

        let mut seen: HashMap<Symbol, Span> = HashMap::new();
        let mut index = 0u32;
        for member in &decl.members {
            if let ClassMember::Field(field) = member {
                let fdef = self.defs.alloc(
                    DefKind::Field,
                    field.name.clone(),
                    field.span,
                    field.name_span,
                    Some(def),
                    Some(index),
                );
                index += 1;
                self.res.node_def.insert(field.id, fdef);
                if let Some(prev) = seen.insert(field.name.clone(), field.span) {
                    self.errors.push(
                        Diagnostic::error(
                            "E0204",
                            format!("the field `{}` is defined multiple times", field.name),
                        )
                        .with_primary(field.span, "redefined here")
                        .with_note(
                            Diagnostic::note("previous field")
                                .with_primary(prev, "first defined here"),
                        ),
                    );
                }
            }
        }
    }

    pub(crate) fn define_enum(&mut self, decl: &EnumDecl) {
        if !self.defined_items.insert(decl.id) {
            return;
        }
        let def = self.defs.alloc(
            DefKind::Enum,
            decl.name.clone(),
            decl.span,
            decl.name_span,
            None,
            None,
        );
        self.res.node_def.insert(decl.id, def);
        self.insert_type(decl.name.clone(), def, decl.span);
        let params = self.define_generics(&decl.generics);
        self.res.decl_generics.insert(def, params);

        let mut seen: HashMap<Symbol, Span> = HashMap::new();
        for (index, variant) in decl.variants.iter().enumerate() {
            let vdef = self.defs.alloc(
                DefKind::Variant,
                variant.name.clone(),
                variant.span,
                variant.name_span,
                Some(def),
                Some(index as u32),
            );
            self.res.node_def.insert(variant.id, vdef);
            // A variant is a value constructor, so it enters the module value
            // namespace (bare `Ok(Empty)`). Two enums in one module may share a
            // variant name (phase-02 rev 6: the first binding stands), and a
            // name repeated **inside one enum** is reported as E0204 below — so
            // an existing *variant* binding is never inserted again, and the
            // duplicate never also reports E0203 for the same declaration
            // (A02-06: one defect, one diagnostic). A name held by a non-variant
            // (a function, a `let`, a struct constructor) still collides with
            // E0203 through `insert_value`.
            let shadowed = self
                .scope()
                .values
                .get(&variant.name)
                .is_some_and(|prev| self.defs.get(*prev).kind == DefKind::Variant);
            if !shadowed {
                self.insert_value(variant.name.clone(), vdef, variant.span);
            }
            if let Some(prev) = seen.insert(variant.name.clone(), variant.span) {
                self.errors.push(
                    Diagnostic::error(
                        "E0204",
                        format!("the variant `{}` is defined multiple times", variant.name),
                    )
                    .with_primary(variant.span, "redefined here")
                    .with_note(
                        Diagnostic::note("previous variant")
                            .with_primary(prev, "first defined here"),
                    ),
                );
            }
        }
    }

    pub(crate) fn define_fn(&mut self, decl: &FnDecl) {
        if !self.defined_items.insert(decl.id) {
            return;
        }
        let def = self.defs.alloc(
            DefKind::Fn,
            decl.name.clone(),
            decl.span,
            decl.name_span,
            None,
            None,
        );
        self.res.node_def.insert(decl.id, def);
        if decl.is_trusted {
            self.res.trusted.push(def);
        }
        self.insert_value(decl.name.clone(), def, decl.span);
    }

    // -- pass B: bodies ----------------------------------------------------

    pub(crate) fn resolve_items(&mut self, items: &mut [Item]) {
        for item in items {
            if diag::cancel::is_cancelled() {
                break;
            }
            self.resolve_item(item);
        }
    }

    pub(crate) fn resolve_item(&mut self, item: &mut Item) {
        match item {
            // Phase 55 §2.2: the items are expanded before this pass. The
            // predicates are resolved, because selecting the arm needs their type
            // operands; the arm bodies stay unresolved until they are selected.
            Item::ItemWhen(decl) => {
                for (predicate, _, _) in &mut decl.arms {
                    self.resolve_predicate(predicate);
                }
            }
            // Phase 55 §2.2: expanded before resolution; the domain types are
            // resolved by the resolution that sees the copies.
            // The loop's *domain* is resolved here: an item-level `for type`
            // over a type-derived domain is expanded after this resolution, and
            // the expansion needs the checked type (Phase 55 L9). The body is
            // resolved after expansion, one copy at a time.
            Item::ForType(decl) => {
                for ty in &mut decl.types {
                    self.resolve_type(ty);
                }
            }
            Item::Export(decl) => self.resolve_item(&mut decl.item),
            Item::Internal(decl) => self.resolve_item(&mut decl.item),
            Item::Import(_) => {}
            Item::CImport(_) => {}
            Item::Struct(decl) => {
                self.type_scopes.push(HashMap::new());
                self.bind_generics(&mut decl.generics);
                for field in &mut decl.fields {
                    self.resolve_type(&mut field.ty);
                }
                // S21: a struct's own methods resolve like an anonymous
                // extension of the type (`Self` is the struct).
                let struct_def = self.res.def_of(decl.id);
                for method in &mut decl.methods {
                    self.resolve_method(struct_def, method);
                }
                self.type_scopes.pop();
            }
            Item::Enum(decl) => {
                self.type_scopes.push(HashMap::new());
                self.bind_generics(&mut decl.generics);
                for variant in &mut decl.variants {
                    for ty in &mut variant.payload {
                        self.resolve_type(ty);
                    }
                }
                self.type_scopes.pop();
            }
            Item::Fn(decl) => self.resolve_fn(decl),
            Item::Distinct(decl) => self.resolve_type(&mut decl.base),
            // Bodies and `Self` for methods are resolved in a later increment;
            // here we only resolve the declaration-level type references.
            Item::Class(decl) => {
                self.type_scopes.push(HashMap::new());
                self.bind_generics(&mut decl.generics);
                let class_def = self.res.def_of(decl.id);
                if let Some(base) = &mut decl.base {
                    self.resolve_type(base);
                }
                for iface in &mut decl.interfaces {
                    self.resolve_type(iface);
                }
                for member in &mut decl.members {
                    match member {
                        ClassMember::Field(field) => self.resolve_type(&mut field.ty),
                        ClassMember::Method(method) => {
                            self.resolve_method(class_def, method);
                        }
                    }
                }
                self.type_scopes.pop();
            }
            Item::Interface(decl) => {
                self.type_scopes.push(HashMap::new());
                self.bind_generics(&mut decl.generics);
                let iface_def = self.res.def_of(decl.id);
                for sup in &mut decl.supers {
                    self.resolve_type(sup);
                }
                for method in &mut decl.methods {
                    if method.body.is_some() {
                        // Default methods are generic over `Self` so they can be
                        // monomorphized for each implementer.
                        self.resolve_default_method(iface_def, method);
                    } else {
                        self.resolve_method(iface_def, method);
                    }
                }
                self.type_scopes.pop();
            }
            Item::Extend(decl) => {
                // Phase 48: the extension block is a declaration identity
                // (allocated by `define_extension` during hoisting), and its
                // block generics scope over the receiver pattern and every
                // method. Named/exported extensions are addressed by
                // `define_extension`'s name; activation is I2.
                if self.res.def_of(decl.id).is_none() {
                    return;
                }
                let ext_def = self.res.def_of(decl.id).unwrap();
                self.type_scopes.push(HashMap::new());
                self.bind_generics(&mut decl.generics);
                self.resolve_type(&mut decl.target);
                if let Some(clause) = &mut decl.where_clause {
                    self.resolve_predicate(clause);
                }
                self.check_extension_generics_inferable(&decl.generics, &decl.target);
                let target_def = self.res.def_of(decl.target.id);
                // Phase 48 rev 15 (S20): the same-module activation rule keys on
                // the receiver type's *defining* declaration, so record it here,
                // where the target has just been resolved.
                self.res.extension_receiver.insert(ext_def, target_def);
                for method in &mut decl.methods {
                    self.resolve_method(target_def, method);
                    self.mark_extension_method(method);
                    if let Some(mdef) = self.res.def_of(method.id) {
                        self.res.extension_block_of_method.insert(mdef, ext_def);
                    }
                }
                self.type_scopes.pop();
            }
            Item::Implements(decl) => {
                // Phase 50 I4: `Type<T> implements I<T>` — the receiver's
                // declared generic parameters are the block's parameters
                // (Phase 22 declaration-site model), so its method signatures
                // and bodies see the same `Param` identities as the
                // declaration and `self` has the declaration's parameterized
                // type. Bound before the target is resolved so the target's
                // argument names resolve to those parameters.
                self.rewrite_qualified_type(&mut decl.ty);
                self.type_scopes.push(HashMap::new());
                if let TypeRefKind::Path { segments } = &decl.ty.kind {
                    if let Some(head) = segments.first() {
                        if let Some(def) = self.lookup_type(&head.name) {
                            if let Some(params) = self.res.decl_generics.get(&def).cloned() {
                                for pdef in params {
                                    let name = self.defs.get(pdef).name.clone();
                                    self.type_scopes.last_mut().unwrap().insert(name, pdef);
                                }
                            }
                        }
                    }
                }
                self.resolve_type(&mut decl.ty);
                let self_def = self.res.def_of(decl.ty.id);
                for iface in &mut decl.interfaces {
                    self.resolve_type(iface);
                }
                for method in &mut decl.methods {
                    self.resolve_method(self_def, method);
                    self.mark_extension_method(method);
                }
                self.type_scopes.pop();
            }
            Item::Overload(decl) => {
                let Some(group) = self.res.def_of(decl.id) else {
                    return;
                };
                let mut members = Vec::new();
                for (name, span) in &decl.members {
                    match self.lookup_value(name) {
                        Some(def) if self.defs.get(def).kind == DefKind::Fn => {
                            members.push(def);
                        }
                        Some(_) => {
                            self.errors.push(
                                Diagnostic::error(
                                    "E2703",
                                    format!(
                                        "`{name}` is not a function and cannot be an overload member"
                                    ),
                                )
                                .with_primary(*span, "not a function"),
                            );
                        }
                        None => {
                            self.errors.push(
                                Diagnostic::error(
                                    "E0201",
                                    format!("cannot find function `{name}`"),
                                )
                                .with_primary(*span, "not found in this scope"),
                            );
                        }
                    }
                }
                self.res.overload_groups.insert(group, members);
            }
            Item::TypeAlias(_) => {}
            Item::TypePredicate(decl) => {
                self.type_scopes.push(HashMap::new());
                self.bind_generics(&mut decl.generics);
                self.resolve_predicate(&mut decl.formula);
                self.type_scopes.pop();
            }
            Item::Const(decl) => {
                if let Some(ty) = &mut decl.ty {
                    self.resolve_type(ty);
                }
                if let Some(init) = &mut decl.init {
                    self.resolve_expr(init);
                }
            }
            Item::Global(decl) => {
                if let Some(ty) = &mut decl.ty {
                    self.resolve_type(ty);
                }
                if let Some(init) = &mut decl.init {
                    self.resolve_expr(init);
                }
            }
            // The grammar shape of a retired `build generator` resolves to
            // nothing (E5508 is reported at parsing).
            Item::BuildGenerator(_) => {}
            Item::BuildInput(decl) => {
                // Validate the declared capability (design §31–§34).
                match &decl.capability {
                    BuildCapability::ItemsWithAttribute { .. } => {}
                    BuildCapability::File { span, .. } => {
                        self.errors.push(
                            Diagnostic::error(
                                "E4209",
                                "the `file(…)` capability is not available in v1",
                            )
                            .with_primary(*span, "capability unavailable"),
                        );
                    }
                    BuildCapability::Other { name, span } => {
                        let text = name.to_string();
                        let is_network = matches!(
                            text.as_str(),
                            "download" | "http" | "https" | "fetch" | "network" | "socket"
                        );
                        let (code, message) = if is_network {
                            (
                                "E4212",
                                "network capabilities are unavailable in v1".to_string(),
                            )
                        } else {
                            ("E4209", format!("undeclared build capability `{text}`"))
                        };
                        self.errors.push(
                            Diagnostic::error(code, message).with_primary(*span, "capability"),
                        );
                    }
                }
            }
        }
    }

    /// Resolves a `const`-position expression: a literal is inert, a name must
    /// refer to a declared `const` (Phase 42 staging).
    pub(crate) fn resolve_const_expr(&mut self, c: &mut ConstExpr) {
        // Phase 54 §2.3 item 1: resolve a `Type.Size` / `Type.Align` operand.
        if let Some((ty, prop)) = &mut c.meta {
            // Phase 55 §2.3 item 3: `items.count` - the operand is an item-set
            // *value* (a `build input` name), not a type.
            if prop.as_ref() == "count" {
                if let TypeRefKind::Path { segments } = &ty.kind {
                    if let Some(segment) = segments.last() {
                        match self.lookup_value(&segment.name) {
                            Some(def) if self.defs.get(def).kind == DefKind::BuildInput => {
                                self.res.node_def.insert(ty.id, def);
                            }
                            _ => self.errors.push(
                                Diagnostic::error(
                                    "E4214",
                                    format!("`{}` is not an item set", segment.name),
                                )
                                .with_primary(ty.span, "not an item set"),
                            ),
                        }
                    }
                }
                return;
            }
            self.resolve_type(ty);
            return;
        }
        let Some(name) = c.name.clone() else {
            return;
        };
        // `native` is a target-resolved vector width (Phase 34), not a `const`.
        if name.as_ref() == "native" {
            return;
        }
        // Phase 54 symbolic-const layer 2: a const *parameter* is a legal
        // constant. It is bound in the type scope (like a type parameter), so it
        // is consulted before the value namespace.
        if let Some(def) = self.lookup_type(&name) {
            if self.res.const_params.contains(&def) {
                self.res.node_def.insert(c.id, def);
                return;
            }
        }
        match self.lookup_value(&name) {
            Some(def) if self.defs.get(def).kind == DefKind::Const => {
                self.res.node_def.insert(c.id, def);
            }
            Some(_) => {
                self.errors.push(
                    Diagnostic::error(
                        "E4214",
                        format!("`{name}` is not a `const` and cannot be used as a length"),
                    )
                    .with_primary(c.span, "not a constant"),
                );
            }
            None => {
                self.errors.push(
                    Diagnostic::error("E4214", format!("cannot find constant `{name}`"))
                        .with_primary(c.span, "not found in this scope"),
                );
            }
        }
    }

    pub(crate) fn resolve_predicate(&mut self, expr: &mut PredicateExpr) {
        match expr {
            PredicateExpr::Property { ty, name, span } => {
                // Phase 55 §2.3 item 6: `when (c.IsFunction)` / `when (c.IsType)`
                // over a `for item` handle. The operand is the handle, which is not
                // a type, so it is not resolved as one; the predicate is decided
                // per member instead. Any other member name is E5504.
                let handle = match &ty.kind {
                    TypeRefKind::Path { segments }
                        if segments.len() == 1 && segments[0].args.is_empty() =>
                    {
                        self.lookup_value(&segments[0].name)
                            .filter(|def| self.res.item_handles.contains(def))
                    }
                    _ => None,
                };
                if let Some(handle) = handle {
                    if !matches!(name.as_ref(), "IsFunction" | "IsType") {
                        self.errors.push(
                            Diagnostic::error(
                                "E5504",
                                format!(
                                    "`{name}` is not a member of an item handle; a predicate \
                                     reads `IsFunction` or `IsType`"
                                ),
                            )
                            .with_primary(*span, "unknown item-handle member"),
                        );
                    }
                    self.res.item_property_refs.insert(ty.id, handle);
                    return;
                }
                self.resolve_type(ty);
                if !predicate_property_known(name.as_ref()) {
                    self.errors.push(
                        Diagnostic::error(
                            "E4203",
                            format!("`{}` is not a compiler-known structural property", name),
                        )
                        .with_primary(*span, "not a structural property"),
                    );
                }
            }
            PredicateExpr::Literal { .. } => {}
            PredicateExpr::Not(inner, _) | PredicateExpr::Paren(inner, _) => {
                self.resolve_predicate(inner)
            }
            PredicateExpr::And(a, b, _) | PredicateExpr::Or(a, b, _) => {
                self.resolve_predicate(a);
                self.resolve_predicate(b);
            }
            PredicateExpr::Compare { ty, prop, span, .. } => {
                self.resolve_type(ty);
                if !predicate_property_known(prop.as_ref()) {
                    self.errors.push(
                        Diagnostic::error(
                            "E4203",
                            format!("`{prop}` is not a compiler-known structural value"),
                        )
                        .with_primary(*span, "not a structural value"),
                    );
                }
            }
            PredicateExpr::Satisfies { ty, iface, span } => {
                self.resolve_type(ty);
                self.resolve_type(iface);
                let ok = self
                    .res
                    .def_of(iface.id)
                    .map(|def| self.defs.get(def).kind == DefKind::Interface)
                    .unwrap_or(false);
                if !ok {
                    self.errors.push(
                        Diagnostic::error("E4203", "`T.Implements(I)` requires an interface `I`")
                            .with_primary(*span, "not an interface"),
                    );
                }
            }
            // Phase 54 §2.4: a const comparison — each operand is a const name (a
            // const parameter or a `const` declaration, resolved in the type
            // scope) or an integer literal.
            PredicateExpr::ConstCompare { left, right, .. } => {
                self.resolve_predicate_operand(left);
                self.resolve_predicate_operand(right);
            }
            // Phase 42 §14: a target fact names no declaration.
            PredicateExpr::Target { .. } => {}
            PredicateExpr::Apply { name, args, span } => {
                for arg in args {
                    self.resolve_type(arg);
                }
                if !self.res.predicate_defs.contains_key(name) {
                    self.errors.push(
                        Diagnostic::error("E4203", format!("cannot find type predicate `{name}`"))
                            .with_primary(*span, "not a declared type predicate"),
                    );
                }
            }
        }
    }

    /// Validates that type-predicate references form a DAG (Phase 42, **E4204**).
    pub(crate) fn check_predicate_dag(&mut self, items: &[Item]) {
        let mut formulas: HashMap<DefId, &PredicateExpr> = HashMap::new();
        let mut spans: HashMap<DefId, Span> = HashMap::new();
        for item in items {
            if let Item::TypePredicate(decl) = item.unexport() {
                if let Some(def) = self.res.def_of(decl.id) {
                    formulas.insert(def, &decl.formula);
                    spans.insert(def, decl.span);
                }
            }
        }
        let refs = |expr: &PredicateExpr| -> Vec<Symbol> {
            let mut out = Vec::new();
            let mut stack = vec![expr];
            while let Some(e) = stack.pop() {
                match e {
                    PredicateExpr::Apply { name, .. } => out.push(name.clone()),
                    PredicateExpr::Not(inner, _) | PredicateExpr::Paren(inner, _) => {
                        stack.push(inner)
                    }
                    PredicateExpr::And(a, b, _) | PredicateExpr::Or(a, b, _) => {
                        stack.push(a);
                        stack.push(b);
                    }
                    _ => {}
                }
            }
            out
        };
        let mut visiting: Vec<DefId> = Vec::new();
        let mut done: HashSet<DefId> = HashSet::new();
        // A stable start order keeps the reported cycle chain and the diagnostic
        // order independent of the HashMap's random seed (CR-resolve-03).
        let mut defs: Vec<DefId> = formulas.keys().copied().collect();
        defs.sort_by_key(|def| def.0);
        for def in defs {
            if done.contains(&def) {
                continue;
            }
            self.predicate_dag_visit(def, &formulas, &refs, &mut visiting, &mut done, &spans);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn predicate_dag_visit(
        &mut self,
        def: DefId,
        formulas: &HashMap<DefId, &PredicateExpr>,
        refs: &dyn Fn(&PredicateExpr) -> Vec<Symbol>,
        visiting: &mut Vec<DefId>,
        done: &mut HashSet<DefId>,
        spans: &HashMap<DefId, Span>,
    ) {
        if done.contains(&def) {
            return;
        }
        if let Some(pos) = visiting.iter().position(|d| *d == def) {
            let chain: Vec<String> = visiting[pos..]
                .iter()
                .chain(std::iter::once(&def))
                .map(|d| self.defs.get(*d).name.to_string())
                .collect();
            let span = spans
                .get(&def)
                .copied()
                .unwrap_or_else(|| self.dummy_span());
            self.errors.push(
                Diagnostic::error(
                    "E4204",
                    format!("type predicate dependency cycle: {}", chain.join(" -> ")),
                )
                .with_primary(span, "cycle detected here"),
            );
            done.insert(def);
            return;
        }
        visiting.push(def);
        if let Some(formula) = formulas.get(&def) {
            for name in refs(formula) {
                if let Some(next) = self.res.predicate_defs.get(&name).copied() {
                    self.predicate_dag_visit(next, formulas, refs, visiting, done, spans);
                }
            }
        }
        visiting.pop();
        done.insert(def);
    }

    pub(crate) fn resolve_fn(&mut self, decl: &mut FnDecl) {
        self.value_scopes.push(HashMap::new());
        self.type_scopes.push(HashMap::new());

        if decl.is_meta {
            if let Some(def) = self.res.def_of(decl.id) {
                self.res.meta_fns.insert(def);
            }
        }

        let _ = self.bind_generics(&mut decl.generics);

        let mut param_seen: HashMap<Symbol, Span> = HashMap::new();
        for param in &mut decl.params {
            self.resolve_type(&mut param.ty);
            let def = self.bind_param(&mut param_seen, &param.name, param.span, param.name_span);
            self.res.node_def.insert(param.id, def);
        }

        if let Some(ret) = &mut decl.ret {
            self.resolve_type(ret);
        }

        if let Some(clause) = &mut decl.where_clause {
            self.resolve_predicate(clause);
        }

        let saved_meta = self.current_meta_fn;
        if decl.is_meta {
            self.current_meta_fn = self.res.def_of(decl.id);
        }
        self.resolve_block(&mut decl.body);
        for clause in &decl.contract {
            self.resolve_contract_subject(clause, &decl.body);
        }
        self.current_meta_fn = saved_meta;

        self.type_scopes.pop();
        self.value_scopes.pop();
    }

    /// Binds a `requires`/`ensures` subject to program storage (Phase 45,
    /// E4507). The clause sits in the signature, so the signature's scope —
    /// parameters, then module scope — resolves first; only then is the
    /// function's own body block scanned for a `static let` of that name.
    /// An unknown subject is **E0201**; a name that resolves to something
    /// other than program storage is **E4511**.
    pub(crate) fn resolve_contract_subject(&mut self, clause: &ContractClause, body: &Block) {
        let name = &clause.pred.name;
        let span = clause.pred.name_span;
        if let Some(def) = self.lookup_value(name) {
            if self.defs.get(def).kind == DefKind::Global {
                self.res.node_def.insert(clause.pred.name_node, def);
                self.record_use(def, clause.pred.name_node, span, true, UseKind::Storage);
            } else {
                self.report_contract_not_storage(name, span);
            }
            return;
        }
        let top_let = body
            .stmts
            .iter()
            .find(|stmt| matches!(&stmt.kind, StmtKind::Let { placeholder_name: n, pat: None, .. } if n == name));
        if let Some(stmt) = top_let {
            let is_static = matches!(
                &stmt.kind,
                StmtKind::Let {
                    storage: Some(StorageIntent::Static),
                    ..
                }
            );
            if is_static {
                if let Some(def) = self.res.def_of(stmt.id) {
                    self.res.node_def.insert(clause.pred.name_node, def);
                    self.record_use(def, clause.pred.name_node, span, true, UseKind::Storage);
                    return;
                }
            }
            self.report_contract_not_storage(name, span);
            return;
        }
        self.errors.push(
            Diagnostic::error(
                "E0201",
                format!("cannot find value `{name}` in this contract"),
            )
            .with_primary(span, "unknown program storage")
            .with_note(Diagnostic::note(
                "a `requires`/`ensures` subject must name a global `let` or a \
                     `static let` of this function",
            )),
        );
    }

    pub(crate) fn report_contract_not_storage(&mut self, name: &Symbol, span: Span) {
        self.errors.push(
            Diagnostic::error("E4511", format!("`{name}` is not program storage"))
                .with_primary(span, "not program storage")
                .with_note(Diagnostic::note(
                    "a `requires`/`ensures` subject must name a global `let` or a \
                     `static let` of this function",
                )),
        );
    }

    /// Records a method declared by an `extension`/`implements` block. These are
    /// subject to direct-import visibility (Phase 43 §25), unlike methods
    /// declared inside a class or interface body.
    pub(crate) fn mark_extension_method(&mut self, method: &MethodDecl) {
        if let Some(mdef) = self.res.def_of(method.id) {
            self.res.extension_methods.insert(mdef);
        }
    }

    /// Phase 48 §5.1 rule 2 / E4801: every extension block generic parameter
    /// must be structurally inferable from the receiver pattern. A parameter
    /// that appears nowhere in `target` cannot be inferred.
    pub(crate) fn check_extension_generics_inferable(
        &mut self,
        generics: &[GenericParam],
        target: &TypeRef,
    ) {
        if generics.is_empty() {
            return;
        }
        let mut nodes: Vec<(NodeId, Span)> = Vec::new();
        let mut consts: Vec<(NodeId, Span)> = Vec::new();
        collect_type_surface(target, &mut nodes, &mut consts);
        let used: HashSet<DefId> = nodes
            .iter()
            .filter_map(|(node, _)| self.res.def_of(*node))
            .collect();
        for generic in generics {
            let Some(gdef) = self.res.def_of(generic.id) else {
                continue;
            };
            if !used.contains(&gdef) {
                self.errors.push(
                    Diagnostic::error(
                        "E4801",
                        format!(
                            "extension generic parameter `{}` is not inferable from the receiver pattern",
                            generic.name
                        ),
                    )
                    .with_primary(generic.span, "not inferable from the receiver pattern"),
                );
            }
        }
    }

    /// Resolves a method introduced by `extension` (or, later, class/interface/
    /// `implements`). `self_def` is the enclosing type; it is bound as `Self`
    /// and as the parent of the method's `DefId`.
    pub(crate) fn resolve_method(&mut self, self_def: Option<DefId>, method: &mut MethodDecl) {
        self.value_scopes.push(HashMap::new());
        self.type_scopes.push(HashMap::new());
        // Phase 50 I2: a required interface method (no body) binds `Self` to a
        // synthetic generic parameter, as an interface default method does, so
        // the contract's `Self`-typed parameters can be compared against an
        // implementer's concrete `Self` during conformance (Phase 50 §3.2).
        // Every other receiver binds `Self` to the receiver type itself.
        let self_param = self_def
            .filter(|def| self.defs.get(*def).kind == DefKind::Interface && method.body.is_none())
            .map(|def| {
                self.defs.alloc(
                    DefKind::GenericParam,
                    sym("Self"),
                    method.name_span,
                    method.name_span,
                    Some(def),
                    None,
                )
            });
        if let Some(param) = self_param {
            self.type_scopes
                .last_mut()
                .unwrap()
                .insert(sym("Self"), param);
        } else if let Some(def) = self_def {
            self.type_scopes
                .last_mut()
                .unwrap()
                .insert(sym("Self"), def);
        }
        // Phase 48 §5.1 rule 3: a method generic may not shadow an enclosing
        // block/extension generic (E4802).
        let enclosing = self.type_scopes.len().saturating_sub(1);
        for generic in &method.generics {
            if self.type_scopes[..enclosing]
                .iter()
                .any(|scope| scope.contains_key(&generic.name))
            {
                self.errors.push(
                    Diagnostic::error(
                        "E4802",
                        format!(
                            "method generic parameter `{}` shadows an enclosing generic parameter",
                            generic.name
                        ),
                    )
                    .with_primary(generic.span, "shadows an enclosing generic parameter"),
                );
            }
        }
        // Phase 48: method-level generic parameters share the method's type
        // scope, below `Self`. Block-level generics (if any) live in the
        // enclosing type scope and remain visible here.
        self.bind_generics(&mut method.generics);
        let mdef = self.defs.alloc(
            DefKind::Method,
            method.name.clone(),
            method.name_span,
            method.name_span,
            self_def,
            None,
        );
        self.res.node_def.insert(method.id, mdef);
        if let Some(param) = self_param {
            self.res.method_self.insert(mdef, param);
        }
        if method.is_trusted {
            self.res.trusted.push(mdef);
        }
        let mut param_seen: HashMap<Symbol, Span> = HashMap::new();
        for param in &mut method.params {
            self.resolve_type(&mut param.ty);
            let def = self.bind_param(&mut param_seen, &param.name, param.span, param.name_span);
            self.res.node_def.insert(param.id, def);
        }
        if let Some(ret) = &mut method.ret {
            self.resolve_type(ret);
        }
        if let Some(clause) = &mut method.where_clause {
            self.resolve_predicate(clause);
        }
        if let Some(body) = &mut method.body {
            self.resolve_block(body);
        }
        self.type_scopes.pop();
        self.value_scopes.pop();
    }

    /// Resolves an interface default method. `Self` is a synthetic generic
    /// parameter (not the interface itself) so the body can be monomorphized for
    /// each implementing type.
    pub(crate) fn resolve_default_method(
        &mut self,
        iface_def: Option<DefId>,
        method: &mut MethodDecl,
    ) {
        self.value_scopes.push(HashMap::new());
        self.type_scopes.push(HashMap::new());
        let self_param = self.defs.alloc(
            DefKind::GenericParam,
            sym("Self"),
            method.name_span,
            method.name_span,
            iface_def,
            None,
        );
        self.type_scopes
            .last_mut()
            .unwrap()
            .insert(sym("Self"), self_param);
        // Phase 48 I1-C: default methods may declare their own method generics,
        // which share the method's type scope below `Self` and must not shadow
        // an enclosing interface generic (E4802). Mirrors `resolve_method`.
        let enclosing = self.type_scopes.len().saturating_sub(1);
        for generic in &method.generics {
            if self.type_scopes[..enclosing]
                .iter()
                .any(|scope| scope.contains_key(&generic.name))
            {
                self.errors.push(
                    Diagnostic::error(
                        "E4802",
                        format!(
                            "method generic parameter `{}` shadows an enclosing generic parameter",
                            generic.name
                        ),
                    )
                    .with_primary(generic.span, "shadows an enclosing generic parameter"),
                );
            }
        }
        self.bind_generics(&mut method.generics);
        let mdef = self.defs.alloc(
            DefKind::Method,
            method.name.clone(),
            method.name_span,
            method.name_span,
            iface_def,
            None,
        );
        self.res.node_def.insert(method.id, mdef);
        self.res.method_self.insert(mdef, self_param);
        if method.is_trusted {
            self.res.trusted.push(mdef);
        }
        let mut param_seen: HashMap<Symbol, Span> = HashMap::new();
        for param in &mut method.params {
            self.resolve_type(&mut param.ty);
            let def = self.bind_param(&mut param_seen, &param.name, param.span, param.name_span);
            self.res.node_def.insert(param.id, def);
        }
        if let Some(ret) = &mut method.ret {
            self.resolve_type(ret);
        }
        // Phase 48 I1-C: resolve a default method's own `where` clause (the
        // free-function/`extension` path already did this in `resolve_method`).
        if let Some(clause) = &mut method.where_clause {
            self.resolve_predicate(clause);
        }
        if let Some(body) = &mut method.body {
            self.resolve_block(body);
        }
        self.type_scopes.pop();
        self.value_scopes.pop();
    }

    pub(crate) fn resolve_block(&mut self, block: &mut Block) {
        self.value_scopes.push(HashMap::new());
        for stmt in &mut block.stmts {
            self.resolve_stmt(stmt);
        }
        self.value_scopes.pop();
    }

    pub(crate) fn resolve_stmt(&mut self, stmt: &mut Stmt) {
        match &mut stmt.kind {
            StmtKind::Let {
                placeholder_name: name,
                name_span,
                ty,
                init,
                pat,
                storage,
                ..
            } => {
                if let Some(ty) = ty {
                    self.resolve_type(ty);
                }
                if let Some(init) = init {
                    self.resolve_expr(init);
                }
                if let Some(pat) = pat {
                    self.resolve_pattern(pat);
                } else {
                    let kind = if matches!(storage, Some(StorageIntent::Static)) {
                        DefKind::Static
                    } else {
                        DefKind::Local
                    };
                    let def = self.define_binding(name, *name_span, *name_span, kind);
                    self.res.node_def.insert(stmt.id, def);
                }
            }
            StmtKind::Expr(expr) => self.resolve_expr(expr),
            StmtKind::Item(item) => {
                if self.defined_items.insert(item_node_id(item)) {
                    self.define_item(item);
                }
                self.resolve_item(item);
            }
            StmtKind::If { cond, then, els } => {
                self.resolve_expr(cond);
                self.resolve_block(then);
                if let Some(els) = els {
                    self.resolve_stmt(els);
                }
            }
            StmtKind::IfLet {
                pat,
                scrutinee,
                then,
                els,
            } => {
                self.resolve_expr(scrutinee);
                self.value_scopes.push(HashMap::new());
                self.resolve_pattern(pat);
                self.resolve_block(then);
                self.value_scopes.pop();
                if let Some(els) = els {
                    self.resolve_stmt(els);
                }
            }
            StmtKind::Match { scrutinee, arms } => {
                self.resolve_expr(scrutinee);
                for arm in arms {
                    self.value_scopes.push(HashMap::new());
                    self.resolve_pattern(&arm.pat);
                    if let Some(guard) = &mut arm.guard {
                        self.resolve_expr(guard);
                    }
                    self.resolve_block(&mut arm.body);
                    self.value_scopes.pop();
                }
            }
            StmtKind::While { cond, body } => {
                self.resolve_expr(cond);
                self.resolve_block(body);
            }
            StmtKind::WhileLet {
                pat,
                scrutinee,
                body,
            } => {
                self.resolve_expr(scrutinee);
                self.value_scopes.push(HashMap::new());
                self.resolve_pattern(pat);
                self.resolve_block(body);
                self.value_scopes.pop();
            }
            StmtKind::Region { body } | StmtKind::Parallel { body, .. } => self.resolve_block(body),
            // Phase 47 §4: the async scope and its spawned work resolve as blocks.
            StmtKind::Concurrent { body } | StmtKind::Spawn { body } => self.resolve_block(body),
            // Phase 47 §24: the region's phase boundary names nothing to resolve.
            StmtKind::Join => {}
            StmtKind::When { arms, else_block } => {
                for (predicate, body) in arms {
                    self.resolve_predicate(predicate);
                    self.resolve_block(body);
                }
                if let Some(block) = else_block {
                    self.resolve_block(block);
                }
            }
            StmtKind::For {
                binding,
                binding_span,
                iter,
                body,
                pat,
                ..
            } => {
                self.resolve_expr(iter);
                self.value_scopes.push(HashMap::new());
                if let Some(pat) = pat {
                    self.resolve_pattern(pat);
                } else {
                    let def = self.define_local(binding, *binding_span, *binding_span, false);
                    self.res.node_def.insert(stmt.id, def);
                }
                self.resolve_block(body);
                self.value_scopes.pop();
            }
            StmtKind::ForField {
                name_id,
                binding,
                binding_span,
                of,
                body,
            } => {
                self.resolve_type(of);
                self.value_scopes.push(HashMap::new());
                let def =
                    self.define_binding(binding, *binding_span, *binding_span, DefKind::Local);
                self.res.node_def.insert(*name_id, def);
                self.res.field_handles.insert(def);
                self.resolve_block(body);
                self.value_scopes.pop();
            }
            StmtKind::ForItem {
                name_id,
                binding,
                binding_span,
                of,
                body,
            } => {
                self.resolve_expr(of);
                self.value_scopes.push(HashMap::new());
                let def =
                    self.define_binding(binding, *binding_span, *binding_span, DefKind::Local);
                self.res.node_def.insert(*name_id, def);
                self.res.item_handles.insert(def);
                self.resolve_block(body);
                self.value_scopes.pop();
            }
            StmtKind::ForType {
                name_id,
                binding,
                binding_span,
                types,
                body,
                ..
            } => {
                for ty in types {
                    self.resolve_type(ty);
                }
                self.type_scopes.push(HashMap::new());
                let def = self.defs.alloc(
                    DefKind::GenericParam,
                    binding.clone(),
                    *binding_span,
                    *binding_span,
                    None,
                    None,
                );
                self.res.node_def.insert(*name_id, def);
                self.type_scopes
                    .last_mut()
                    .unwrap()
                    .insert(binding.clone(), def);
                self.resolve_block(body);
                self.type_scopes.pop();
            }
            StmtKind::Break | StmtKind::Continue => {}
            StmtKind::Return(value) => {
                if let Some(value) = value {
                    self.resolve_expr(value);
                }
            }
        }
    }

    /// `value is Enum.Variant` (Phase 03 section 5.7, A03-20): when the target is a
    /// two-segment path whose first segment names an enum, the node is bound to
    /// that enum and the second segment is left for the checker to match against
    /// the enum's variants (a variant is not a type, so it is not looked up as
    /// one). A module-qualified type was rewritten to one segment first, so it
    /// does not reach here as two.
    fn resolve_variant_test_target(&mut self, ty: &mut TypeRef) -> bool {
        self.rewrite_qualified_type(ty);
        let TypeRefKind::Path { segments } = &mut ty.kind else {
            return false;
        };
        // `is .Variant`: resolved by the checker against the scrutinee's enum.
        if segments.len() == 1 && segments[0].name.starts_with('.') {
            return true;
        }
        // `is module.Enum.Variant`: the prefix is a module-qualified type; it is
        // rewritten to the enum's own segment, leaving `Enum.Variant`.
        if segments.len() >= 3 && !self.lexically_bound(&segments[0].name) {
            let variant = segments.last().unwrap().clone();
            let mut prefix = TypeRef {
                id: ty.id,
                span: ty.span,
                kind: TypeRefKind::Path {
                    segments: segments[..segments.len() - 1].to_vec(),
                },
            };
            self.rewrite_qualified_type(&mut prefix);
            let Some(def) = self.res.def_of(ty.id) else {
                return false;
            };
            if self.defs.get(def).kind != DefKind::Enum {
                self.res.node_def.remove(&ty.id);
                return false;
            }
            let TypeRefKind::Path {
                segments: enum_segment,
            } = prefix.kind
            else {
                return false;
            };
            let mut args = enum_segment[0].args.clone();
            for arg in &mut args {
                self.resolve_type(arg);
            }
            let mut head = enum_segment[0].clone();
            head.args = args;
            ty.kind = TypeRefKind::Path {
                segments: vec![head, variant],
            };
            return true;
        }
        if segments.len() != 2 {
            return false;
        }
        let Some(def) = self.lookup_type(&segments[0].name) else {
            return false;
        };
        if self.defs.get(def).kind != DefKind::Enum {
            return false;
        }
        self.res.node_def.insert(ty.id, def);
        self.record_use_for_name(
            def,
            ty.id,
            segments[0].span,
            true,
            UseKind::Type,
            &segments[0].name,
        );
        let mut args = std::mem::take(&mut segments[0].args);
        for arg in &mut args {
            self.resolve_type(arg);
        }
        if let TypeRefKind::Path { segments } = &mut ty.kind {
            segments[0].args = args;
        }
        true
    }

    /// A const-comparison operand. `E.index` (Phase 35 rev 12) resolves its base `E` - the
    /// loop variable - and keeps the trailing segment as written.
    fn resolve_predicate_operand(&mut self, operand: &mut TypeRef) {
        if operand.is_index_operand() {
            let mut segments = match &mut operand.kind {
                TypeRefKind::Path { segments } => std::mem::take(segments),
                _ => unreachable!("an index operand is a path"),
            };
            let last = segments.pop();
            if let TypeRefKind::Path { segments: slot } = &mut operand.kind {
                *slot = segments;
            }
            self.resolve_type(operand);
            if let (Some(last), TypeRefKind::Path { segments }) = (last, &mut operand.kind) {
                segments.push(last);
            }
        } else {
            self.resolve_type(operand);
        }
    }

    pub(crate) fn resolve_type(&mut self, ty: &mut TypeRef) {
        // Phase 03 rev 31: a module-local alias is replaced by its target (resolved in the
        // same module scope), unless a real type of that name is in scope.
        let mut expanded = None;
        if let TypeRefKind::Path { segments } = &ty.kind {
            if segments.len() == 1 && segments[0].args.is_empty() {
                let name = segments[0].name.clone();
                if let Some(target) = self.type_aliases.get(&(self.current_module, name.clone())) {
                    if self.lookup_type(&name).is_none() {
                        if self.alias_stack.contains(&name) {
                            self.errors.push(
                                Diagnostic::error(
                                    "E0202",
                                    format!(
                                        "the type alias `{name}` is defined in terms of itself"
                                    ),
                                )
                                .with_primary(ty.span, "cyclic alias"),
                            );
                            return;
                        }
                        expanded = Some((name, target.clone()));
                    }
                }
            }
        }
        if let Some((name, target)) = expanded {
            let id = ty.id;
            self.alias_stack.push(name);
            let span = ty.span;
            *ty = target;
            ty.id = id;
            ty.span = span;
            self.resolve_type(ty);
            self.alias_stack.pop();
            self.res.type_alias_uses.insert(id, ty.clone());
            return;
        }
        self.rewrite_qualified_type(ty);
        // Phase 55 §2.1 item 4 / §2.3 item 5: `f.Type` / `c.Type` is the
        // current field's / member's type, so the first segment names a handle,
        // not a type in scope.
        if let TypeRefKind::Path { segments } = &ty.kind {
            if segments.len() >= 2
                && segments[0].args.is_empty()
                && segments[1].name.as_ref() == "Type"
                && segments[1].args.is_empty()
            {
                if let Some(def) = self.lookup_value(&segments[0].name) {
                    if self.res.field_handles.contains(&def) {
                        self.res.field_type_refs.insert(ty.id, def);
                        return;
                    }
                    if self.res.item_handles.contains(&def) {
                        self.res.item_type_refs.insert(ty.id, def);
                        return;
                    }
                }
            }
        }
        let bound = self.res.def_of(ty.id);
        match &mut ty.kind {
            TypeRefKind::Path { segments } => {
                for segment in segments {
                    if bound.is_none() {
                        match self.lookup_type(&segment.name) {
                            Some(def) => {
                                self.res.node_def.insert(ty.id, def);
                                self.record_use_for_name(
                                    def,
                                    ty.id,
                                    segment.span,
                                    true,
                                    UseKind::Type,
                                    &segment.name,
                                );
                            }
                            None => {
                                self.errors.push(
                                    Diagnostic::error(
                                        "E0202",
                                        format!("cannot find type `{}`", segment.name),
                                    )
                                    .with_primary(ty.span, "not found in this scope"),
                                );
                            }
                        }
                    }
                    for (index, arg) in segment.args.iter_mut().enumerate() {
                        // Phase 54 §2.2: an argument at a const-parameter position of
                        // the target declaration is a compile-time value, not a type,
                        // so it is resolved in the value namespace (a `const` name
                        // would otherwise report E0202 as an unknown type).
                        if self.arg_is_const_position(ty.id, index) {
                            self.resolve_const_arg(arg);
                        } else {
                            self.resolve_type(arg);
                        }
                    }
                }
            }
            TypeRefKind::Tuple(elems) => {
                for elem in elems {
                    self.resolve_type(elem);
                }
            }
            TypeRefKind::Array { elem, len } => {
                self.resolve_type(elem);
                self.resolve_const_expr(len);
            }
            TypeRefKind::Slice(elem) => self.resolve_type(elem),
            TypeRefKind::Func { params, ret, .. } => {
                for param in params {
                    self.resolve_type(param);
                }
                self.resolve_type(ret);
            }
            TypeRefKind::Optional(inner) => self.resolve_type(inner),
            TypeRefKind::Const(c) => self.resolve_const_expr(c),
            TypeRefKind::Access { ty, .. } => self.resolve_type(ty),
            TypeRefKind::PackExpansion(inner) => self.resolve_type(inner),
            TypeRefKind::Error => {}
        }
    }

    /// Phase 54 §2.2: whether the argument at `index` of the generic application
    /// bound to `ty_id` is a const-parameter position.
    fn arg_is_const_position(&self, ty_id: ast::NodeId, index: usize) -> bool {
        let Some(def) = self.res.def_of(ty_id) else {
            return false;
        };
        // Phase 54 rev 14 (A54-02): the length of the alias `Array<T, N>` is a value.
        if index == 1 && Some(def) == self.res.fixed_array_alias {
            return true;
        }
        self.res
            .decl_generics
            .get(&def)
            .and_then(|generics| generics.get(index))
            .is_some_and(|param| self.res.const_params.contains(param))
    }

    /// Phase 54 §2.2/§2.3: resolve one const argument — a `const` expression or a
    /// bare `const` name — binding it in the value namespace rather than as a type.
    fn resolve_const_arg(&mut self, arg: &mut TypeRef) {
        match &mut arg.kind {
            TypeRefKind::Const(c) => self.resolve_const_expr(c),
            TypeRefKind::Path { segments } => {
                if let Some(segment) = segments.last() {
                    if let Some(def) = self.lookup_value(&segment.name) {
                        self.res.node_def.insert(arg.id, def);
                        self.record_use_for_name(
                            def,
                            arg.id,
                            segment.span,
                            true,
                            UseKind::Const,
                            &segment.name,
                        );
                    } else if let Some(def) = self.lookup_type(&segment.name) {
                        // Phase 54 symbolic-const layer 2: a const *parameter*
                        // used directly as a const argument (`Fixed<N>`).
                        if self.res.const_params.contains(&def) {
                            self.res.node_def.insert(arg.id, def);
                            self.record_use_for_name(
                                def,
                                arg.id,
                                segment.span,
                                true,
                                UseKind::Const,
                                &segment.name,
                            );
                        }
                    }
                }
            }
            _ => self.resolve_type(arg),
        }
    }

    /// Normalizes a qualified `module.Item` type into a plain `Item` path so
    /// the rest of the pipeline sees an ordinary named type (Phase 43 §13).
    /// The first segment may be a direct module import (`point.Point`) or the
    /// path may be fully qualified (`engine.world.World`, §51).
    pub(crate) fn rewrite_qualified_type(&mut self, ty: &mut TypeRef) {
        let replacement = match &ty.kind {
            TypeRefKind::Path { segments } if segments.len() >= 2 => {
                // A lexically-bound type (e.g. a generic parameter) shadows any
                // module interpretation; an owned declaration only shadows an
                // *import* binding, not a fully-qualified module path.
                if self.lexically_bound(&segments[0].name) {
                    return;
                }
                let last = segments.last().unwrap();
                let prefix = &segments[..segments.len() - 1];
                let prefix_names: Vec<Symbol> =
                    prefix.iter().map(|segment| segment.name.clone()).collect();
                let imported = if prefix.len() == 1 {
                    self.imported_module(&prefix[0].name)
                } else {
                    None
                };
                let imported = if imported.is_some() && self.owned_shadows(&prefix[0].name) {
                    None
                } else {
                    imported
                };
                if imported.is_some() {
                    let alias = prefix[0].name.clone();
                    let span = prefix[0].span;
                    let uses = self
                        .res
                        .module_alias_uses
                        .entry((span.src, alias))
                        .or_default();
                    if !uses.contains(&span) {
                        uses.push(span);
                    }
                }
                let module = imported.or_else(|| self.module_for_prefix(&prefix_names));
                module.map(|module| {
                    (
                        module,
                        last.name.clone(),
                        last.args.clone(),
                        last.span,
                        last.args_span,
                    )
                })
            }
            _ => None,
        };
        let Some((module, name, args, name_span, args_span)) = replacement else {
            return;
        };
        if let Some(def) = self.module_item(module, &name, ty.span, true) {
            self.res.node_def.insert(ty.id, def);
            ty.kind = TypeRefKind::Path {
                segments: vec![TypeSegment {
                    name,
                    args,
                    span: name_span,
                    args_span,
                }],
            };
            self.record_use(def, ty.id, name_span, true, UseKind::Type);
        }
    }

    /// Whether `base` is the bare name `target` and nothing in scope (value, type or extension)
    /// is called that: the base of a Phase 33 §13 target fact.
    fn is_unbound_target_name(&mut self, base: &Expr) -> bool {
        let ExprKind::Path(name) = &base.kind else {
            return false;
        };
        name.as_ref() == "target"
            && self.res.def_of(base.id).is_none()
            && self.lookup_value(name).is_none()
            && self.lookup_type(name).is_none()
            && self.lookup_extension(name).is_none()
    }

    pub(crate) fn resolve_expr(&mut self, expr: &mut Expr) {
        self.rewrite_qualified_expr(expr);
        let (call_id, call_span) = (expr.id, expr.span);
        let bound = self.res.def_of(expr.id);
        match &mut expr.kind {
            ExprKind::Literal(_) | ExprKind::Error => {}
            ExprKind::Path(name) => {
                if bound.is_none() {
                    match self.lookup_value(name) {
                        Some(def) => {
                            self.res.node_def.insert(expr.id, def);
                            self.record_use_for_name(
                                def,
                                expr.id,
                                expr.span,
                                true,
                                UseKind::Value,
                                name,
                            );
                        }
                        None => match self.lookup_type(name) {
                            // Type names used as constructors (`User(...)`).
                            Some(def) => {
                                self.res.node_def.insert(expr.id, def);
                                self.record_use_for_name(
                                    def,
                                    expr.id,
                                    expr.span,
                                    true,
                                    UseKind::Value,
                                    name,
                                );
                            }
                            None => match self.lookup_extension(name) {
                                // Phase 48 I2: a bare extension name is the
                                // qualifier of `Name.method(receiver, ...)`.
                                Some(def) => {
                                    self.res.node_def.insert(expr.id, def);
                                    self.record_use_for_name(
                                        def,
                                        expr.id,
                                        expr.span,
                                        true,
                                        UseKind::Value,
                                        name,
                                    );
                                }
                                None => {
                                    self.errors.push(
                                        Diagnostic::error(
                                            "E0201",
                                            format!("cannot find value `{name}` in this scope"),
                                        )
                                        .with_primary(expr.span, "not found in this scope"),
                                    );
                                }
                            },
                        },
                    }
                }
            }
            ExprKind::Binary { lhs, rhs, .. } => {
                self.resolve_expr(lhs);
                self.resolve_expr(rhs);
            }
            ExprKind::Unary { operand, .. } => self.resolve_expr(operand),
            // S16: the argument mark is a spelling, so resolution looks through it.
            ExprKind::Arg { value, .. } => self.resolve_expr(value),
            ExprKind::Call { callee, args } => {
                self.resolve_callee(callee);
                // Direct `meta function` self-recursion is a compile-time
                // dependency cycle (Phase 42, E4210).
                if let (Some(current), Some(callee_def)) =
                    (self.current_meta_fn, self.res.def_of(callee.id))
                {
                    if current == callee_def {
                        self.errors.push(
                            Diagnostic::error(
                                "E4210",
                                "compile-time dependency cycle: a `meta function` calls itself",
                            )
                            .with_primary(callee.span, "recursive meta call"),
                        );
                    }
                }
                for arg in args.iter_mut() {
                    self.resolve_expr(arg);
                }
                // Phase 24 rev 23 (A24-04, UFCS tier 3): `x.f(args)` where `f` is also a visible free
                // function. The rewrite `f(x, args)` is kept aside; the checker uses it only when no
                // method tier applies.
                if let ExprKind::Field { base, name, .. } = &callee.kind {
                    if let Some(def) = self.lookup_value(name) {
                        if matches!(self.defs.get(def).kind, DefKind::Fn) {
                            let path_id = self.res.fresh_synthetic_node();
                            self.res.node_def.insert(path_id, def);
                            let path = Expr {
                                id: path_id,
                                span: callee.span,
                                kind: ExprKind::Path(name.clone()),
                            };
                            let mut new_args = Vec::with_capacity(args.len() + 1);
                            new_args.push((**base).clone());
                            new_args.extend(args.iter().cloned());
                            self.res.ufcs_rewrites.insert(
                                call_id,
                                Expr {
                                    id: call_id,
                                    span: call_span,
                                    kind: ExprKind::Call {
                                        callee: Box::new(path),
                                        args: new_args,
                                    },
                                },
                            );
                        }
                    }
                }
            }
            ExprKind::TypeRef(ty) => {
                // `a < b, c > (d)` reads as a generic call `a<b, c>(d)` (phase 01
                // §5.4): when the receiver is not a type, point at the comparison
                // reading instead of leaving a bare "cannot find type".
                let before = self.errors.len();
                self.resolve_type(ty);
                for error in &mut self.errors[before..] {
                    if error.code == "E0202" && error.children.is_empty() {
                        error.children.push(Diagnostic::note(
                            "if this was a comparison, parenthesize it: `(a < b), c > (d)` is read as a generic call",
                        ));
                    }
                }
            }
            ExprKind::Field { base, .. } => {
                // Phase 33 §13: `target.os` and the other target facts are compiler-known values,
                // not definitions. A user binding called `target` still wins (it resolves), so
                // only an unbound `target` is left for the checker to read as a fact.
                if !self.is_unbound_target_name(base) {
                    self.resolve_expr(base);
                }
            }
            ExprKind::Index { base, index } => {
                self.resolve_expr(base);
                self.resolve_expr(index);
            }
            ExprKind::Projection { base, handle } => {
                self.resolve_expr(base);
                self.resolve_expr(handle);
                // Phase 55 §2.1 item 5: the operand names a `for field`
                // handle (E5502 otherwise).
                match self.res.def_of(handle.id) {
                    Some(def) if self.res.field_handles.contains(&def) => {}
                    _ => self.errors.push(
                        Diagnostic::error("E5502", "the operand of `.( )` is not a field handle")
                            .with_primary(handle.span, "not a `for field` handle"),
                    ),
                }
            }
            ExprKind::StructLit {
                path,
                name_span,
                fields,
            } => {
                for field in fields {
                    if let Some(value) = &mut field.value {
                        self.resolve_expr(value);
                    }
                }
                // The literal's name is a bare symbol (Phase 01's AST shape), so it is
                // resolved here and recorded under the *expression's* id — the key the
                // checker reads. `Name { field: value }` names a type, exactly as
                // `Name(value)` does; a name that is not a type is E0202.
                if bound.is_none() {
                    match self.lookup_type(path) {
                        Some(def) => {
                            self.res.node_def.insert(expr.id, def);
                            self.record_use_for_name(
                                def,
                                expr.id,
                                *name_span,
                                true,
                                UseKind::Type,
                                path,
                            );
                        }
                        None => {
                            self.errors.push(
                                Diagnostic::error(
                                    "E0202",
                                    format!("cannot find type `{path}` in this scope"),
                                )
                                .with_primary(expr.span, "not found in this scope"),
                            );
                        }
                    }
                }
            }
            // `Enum.Variant { … }`: the receiver is a type (resolved as a type
            // receiver), and each field value is an ordinary expression.
            ExprKind::VariantStructLit { base, fields, .. } => {
                self.resolve_expr(base);
                for field in fields {
                    if let Some(value) = &mut field.value {
                        self.resolve_expr(value);
                    }
                }
            }
            // A contextual enum value names no path: its variant comes from the
            // expected type during checking (Phase 51 §7.1).
            ExprKind::ContextualVariant { .. } => {}
            ExprKind::Template { parts } => {
                for part in parts {
                    if let TemplatePart::Interp(expr) = part {
                        self.resolve_expr(expr);
                    }
                }
            }
            ExprKind::Is { scrutinee, ty } => {
                self.resolve_expr(scrutinee);
                if !self.resolve_variant_test_target(ty) {
                    self.resolve_type(ty);
                }
            }
            ExprKind::TryElse { operand, residual } => {
                self.resolve_expr(operand);
                match residual {
                    ElseResidual::Return => {}
                    ElseResidual::Bind {
                        id,
                        name,
                        name_span,
                        body,
                    } => {
                        // Scope the residual binding to the handler body: push
                        // first so it does not leak into the enclosing block
                        // (mirrors `if let`/`while let`).
                        self.value_scopes.push(HashMap::new());
                        let def = self.define_local(name, body.span, *name_span, false);
                        self.res.node_def.insert(*id, def);
                        self.resolve_block(body);
                        self.value_scopes.pop();
                    }
                    ElseResidual::Fallback(expr) => self.resolve_expr(expr),
                }
            }
            ExprKind::Move(operand) => self.resolve_expr(operand),
            // Phase 47 §3: the awaited operand names its own references.
            ExprKind::Await(operand) => self.resolve_expr(operand),
            ExprKind::ParallelFor { lowered, .. } => self.resolve_expr(lowered),
            ExprKind::Closure { params, ret, body } => {
                self.value_scopes.push(HashMap::new());
                self.type_scopes.push(HashMap::new());
                let mut param_seen: HashMap<Symbol, Span> = HashMap::new();
                for param in params {
                    if !matches!(param.ty.kind, TypeRefKind::Error) {
                        self.resolve_type(&mut param.ty);
                    }
                    let def =
                        self.bind_param(&mut param_seen, &param.name, param.span, param.name_span);
                    self.res.node_def.insert(param.id, def);
                }
                if let Some(ret) = ret {
                    self.resolve_type(ret);
                }
                self.resolve_block(body);
                self.type_scopes.pop();
                self.value_scopes.pop();
            }
            ExprKind::Tuple(elems) | ExprKind::Array(elems) => {
                for elem in elems {
                    self.resolve_expr(elem);
                }
            }
            // Phase 54 §2.6 item 3: `[value; N]` resolves both operands.
            ExprKind::ArrayRepeat { value, count } => {
                self.resolve_expr(value);
                self.resolve_expr(count);
            }
            ExprKind::Block(block) => self.resolve_block(block),
            ExprKind::If { cond, then, els } => {
                self.resolve_expr(cond);
                self.resolve_block(then);
                if let Some(els) = els {
                    self.resolve_expr(els);
                }
            }
            // Phase 46 §2 (P46.2.u7): a match expression resolves like the
            // statement form — each arm is its own binding scope.
            ExprKind::Match { scrutinee, arms } => {
                self.resolve_expr(scrutinee);
                for arm in arms {
                    self.value_scopes.push(HashMap::new());
                    self.resolve_pattern(&arm.pat);
                    if let Some(guard) = &mut arm.guard {
                        self.resolve_expr(guard);
                    }
                    self.resolve_block(&mut arm.body);
                    self.value_scopes.pop();
                }
            }
            ExprKind::ResultCtor { value, is_ok } => {
                self.resolve_expr(value);
                let key = if *is_ok { "Ok" } else { "Err" };
                if let Some(&def) = self.prelude_values.get(&sym(key)) {
                    self.res.variant_def.insert(expr.id, def);
                    self.record_use(def, expr.id, expr.span, false, UseKind::Variant);
                }
            }
            ExprKind::Range { start, end, .. } => {
                if let Some(start) = start {
                    self.resolve_expr(start);
                }
                if let Some(end) = end {
                    self.resolve_expr(end);
                }
            }
            ExprKind::Assign { target, value, .. } => {
                self.resolve_expr(target);
                self.resolve_expr(value);
            }
        }
    }

    /// Resolves a call's callee, recognizing an **explicit-type-argument call**:
    ///
    /// * `f<T>(args)` / `mod.f<T>(args)` — the name denotes a *value* (a function
    ///   or builtin); the value def is recorded so the checker dispatches a call
    ///   (`size_of<i32>()`).
    /// * `Type.member<T>(args)` — the prefix denotes a *type*; the type def is
    ///   recorded so the checker dispatches a type-as-receiver member call
    ///   (`Layout.of<i32>()`).
    ///
    /// Any other callee resolves normally, so a type constructor keeps its type
    /// path (`Pair<i32, i32>(…)`).
    pub(crate) fn resolve_callee(&mut self, expr: &mut Expr) {
        let Some(def) = self.explicit_type_arg_callee(expr) else {
            return self.resolve_expr(expr);
        };
        let ExprKind::TypeRef(ty) = &mut expr.kind else {
            return self.resolve_expr(expr);
        };
        let ty_id = ty.id;
        self.res.node_def.insert(ty_id, def);
        // The receiver shape decides which identifier names the definition: a
        // value binding is the first segment (`x.member<T>()`), a function or
        // type is the segment the definition names.
        if let TypeRefKind::Path { segments } = &ty.kind {
            let (span, kind) = match self.defs.get(def).kind {
                DefKind::Local | DefKind::Param | DefKind::Static | DefKind::Global => (
                    segments
                        .first()
                        .map(|segment| segment.span)
                        .unwrap_or(ty.span),
                    UseKind::Value,
                ),
                DefKind::Fn | DefKind::BuiltinFn => (
                    segments
                        .last()
                        .map(|segment| segment.span)
                        .unwrap_or(ty.span),
                    UseKind::Value,
                ),
                _ => (
                    segments
                        .first()
                        .map(|segment| segment.span)
                        .unwrap_or(ty.span),
                    UseKind::Type,
                ),
            };
            self.record_use(def, ty_id, span, true, kind);
        }
        // Resolve the type arguments themselves; the callee name is a value (or a
        // member name), so it is never looked up in the type namespace (no E0202).
        if let TypeRefKind::Path { segments } = &mut ty.kind {
            for segment in segments.iter_mut() {
                for arg in &mut segment.args {
                    self.resolve_type(arg);
                }
            }
        }
    }

    /// The `DefId` of an explicit-type-argument call target — a value (function
    /// or builtin) or the *type* of a `Type.member<T>(…)` receiver — or `None`
    /// when the callee is not such a call (a type constructor, a plain call, or
    /// an unresolvable name).
    fn explicit_type_arg_callee(&mut self, expr: &Expr) -> Option<DefId> {
        let ExprKind::TypeRef(ty) = &expr.kind else {
            return None;
        };
        let TypeRefKind::Path { segments } = &ty.kind else {
            return None;
        };
        let last = segments.last()?;
        if last.args.is_empty() {
            return None;
        }
        let name = last.name.clone();
        if segments.len() == 1 {
            // A name that is *also* a type keeps its type interpretation (the
            // explicit-type-argument constructor form, e.g. `simd<i32, 4>(…)`,
            // `TypeSet<A, B>()`); the value form is the fallback.
            if self.lookup_type(&name).is_some() {
                return None;
            }
            let def = self.lookup_value(&name)?;
            return matches!(self.defs.get(def).kind, DefKind::Fn | DefKind::BuiltinFn)
                .then_some(def);
        }
        // `x.member<T,…>(…)`: a **value** receiver (a lexically bound binding).
        // The parser reads the callee as a type receiver because `<` after a
        // dotted path is ambiguous, so resolution records the receiver binding
        // and the checker/lowering treat the call as a method call with explicit
        // type arguments. Only a binding receiver is supported (a field path such
        // as `self.ptr.cast<u8>()` is not; see the Phase 50 P50-I3-R1 note).
        if let Some(def) = self.lookup_value(&segments[0].name) {
            if matches!(
                self.defs.get(def).kind,
                DefKind::Local | DefKind::Param | DefKind::Static | DefKind::Global
            ) {
                return Some(def);
            }
        }
        if self.lexically_bound(&segments[0].name) {
            return None;
        }
        let prefix: Vec<Symbol> = segments[..segments.len() - 1]
            .iter()
            .map(|segment| segment.name.clone())
            .collect();
        // `mod.f<T>(…)`: the prefix names a module and the last segment a value.
        let module = if prefix.len() == 1 {
            self.imported_module(&prefix[0])
        } else {
            None
        }
        .or_else(|| self.module_for_prefix(&prefix));
        if let Some(module) = module {
            if let Some(def) = self.module_item(module, &name, ty.span, false) {
                if matches!(self.defs.get(def).kind, DefKind::Fn | DefKind::BuiltinFn) {
                    return Some(def);
                }
            }
        }
        // `Type.member<T>(…)`: the prefix names a type.
        self.type_prefix_def(&prefix, ty.span)
    }

    /// The def of a path used as a *type* prefix (`Layout`,
    /// `alloc.allocator.Layout`), or `None` when the path does not name a type.
    fn type_prefix_def(&mut self, prefix: &[Symbol], span: Span) -> Option<DefId> {
        let def = if prefix.len() == 1 {
            self.lookup_type(&prefix[0])?
        } else {
            let module_prefix = &prefix[..prefix.len() - 1];
            let name = prefix.last()?;
            let module = if module_prefix.len() == 1 {
                self.imported_module(&module_prefix[0])
            } else {
                None
            }
            .or_else(|| self.module_for_prefix(module_prefix))?;
            self.module_item(module, name, span, true)?
        };
        let is_type = matches!(
            self.defs.get(def).kind,
            DefKind::Struct
                | DefKind::Enum
                | DefKind::Class
                | DefKind::Distinct
                | DefKind::Interface
                | DefKind::BuiltinType
                | DefKind::Param
        );
        is_type.then_some(def)
    }

    /// Normalizes a qualified `module.Item` expression into a plain `Item`
    /// path (Phase 43 §13). Chains may be fully qualified
    /// (`engine.world.spawn()`, §51); the target `DefId` is recorded for the
    /// original node id, which is preserved.
    pub(crate) fn rewrite_qualified_expr(&mut self, expr: &mut Expr) {
        // Flatten a field chain rooted at a path: `a.b.c` -> `[a, b, c]`.
        let mut segments: Vec<Symbol> = Vec::new();
        let mut last_span = expr.span;
        let first_span;
        let mut cursor = &*expr;
        loop {
            match &cursor.kind {
                ExprKind::Field {
                    base,
                    name,
                    name_span,
                } => {
                    last_span = *name_span;
                    segments.push(name.clone());
                    cursor = base.as_ref();
                }
                ExprKind::Path(name) => {
                    segments.push(name.clone());
                    first_span = cursor.span;
                    break;
                }
                _ => return,
            }
        }
        segments.reverse();
        if segments.len() < 2 {
            return;
        }
        // A lexical binding shadows any module interpretation; an owned
        // declaration only shadows an *import* binding, not a fully-qualified
        // module path (`main.Helper` from within `main`).
        if self.lexically_bound(&segments[0]) {
            return;
        }
        let name = segments.pop().unwrap();
        let imported = if segments.len() == 1 {
            self.imported_module(&segments[0])
        } else {
            None
        };
        let imported = if imported.is_some() && self.owned_shadows(&segments[0]) {
            None
        } else {
            imported
        };
        if imported.is_some() {
            let alias = segments[0].clone();
            let uses = self
                .res
                .module_alias_uses
                .entry((first_span.src, alias))
                .or_default();
            if !uses.contains(&first_span) {
                uses.push(first_span);
            }
        }
        let module = imported.or_else(|| self.module_for_prefix(&segments));
        let Some(module) = module else {
            return;
        };
        if let Some(def) = self.module_item(module, &name, expr.span, false) {
            self.res.node_def.insert(expr.id, def);
            self.record_use(def, expr.id, last_span, true, UseKind::Value);
            expr.kind = ExprKind::Path(name);
        }
    }

    /// True when `name` is bound lexically (value/type scope) or by an owned
    /// declaration of the current module, shadowing a module import.
    /// True when `name` is bound in a lexical scope (local value or type/generic
    /// parameter), shadowing any module interpretation.
    pub(crate) fn lexically_bound(&self, name: &Symbol) -> bool {
        self.value_scopes
            .iter()
            .any(|scope| scope.contains_key(name))
            || self
                .type_scopes
                .iter()
                .any(|scope| scope.contains_key(name))
    }

    /// True when the current module owns a declaration named `name`, which
    /// shadows a module *import* binding of the same name.
    pub(crate) fn owned_shadows(&self, name: &Symbol) -> bool {
        self.scope().values.contains_key(name) || self.scope().types.contains_key(name)
    }

    // -- patterns ----------------------------------------------------------

    pub(crate) fn resolve_pattern(&mut self, pat: &Pat) {
        let mut seen: HashMap<Symbol, Span> = HashMap::new();
        self.resolve_pattern_in(pat, &mut seen);
    }

    /// Dispatches a pattern, threading the pattern's own binding set. An
    /// or-pattern's alternatives share their `DefId` map **by design**, so each
    /// alternative gets a fresh `seen` — `x | x` binds once, but `(p, p)` inside
    /// one alternative is a duplicate (Phase 02 §6 **E0203**).
    fn resolve_pattern_in(&mut self, pat: &Pat, seen: &mut HashMap<Symbol, Span>) {
        match &pat.kind {
            PatKind::Or(alts) => {
                let mut shared: HashMap<Symbol, DefId> = HashMap::new();
                for alt in alts {
                    let mut alt_seen: HashMap<Symbol, Span> = HashMap::new();
                    self.resolve_pattern_shared(alt, &mut shared, &mut alt_seen);
                }
            }
            _ => self.resolve_pattern_single(pat, seen),
        }
    }

    /// Reports **E0203** when `name` is already bound inside this pattern, else
    /// records it. Shadowing between scopes stays allowed; this is only *within*
    /// one pattern.
    fn note_pattern_duplicate(
        &mut self,
        name: &Symbol,
        span: Span,
        seen: &mut HashMap<Symbol, Span>,
    ) {
        if let Some(previous) = seen.get(name).copied() {
            self.errors.push(
                Diagnostic::error(
                    "E0203",
                    format!("the binding `{name}` is bound twice in this pattern"),
                )
                .with_primary(span, "duplicate binding")
                .with_note(
                    Diagnostic::note("previous definition")
                        .with_primary(previous, "first bound here"),
                ),
            );
        } else {
            seen.insert(name.clone(), span);
        }
    }

    /// A pattern with no top-level `Or`; nested or-patterns are dispatched back
    /// through `resolve_pattern_in`.
    fn resolve_pattern_single(&mut self, pat: &Pat, seen: &mut HashMap<Symbol, Span>) {
        match &pat.kind {
            PatKind::Wild | PatKind::None | PatKind::Literal(_) | PatKind::Range { .. } => {}
            PatKind::Binding {
                name, name_span, ..
            } => {
                self.note_pattern_duplicate(name, pat.span, seen);
                let def = self.define_local(name, pat.span, *name_span, false);
                self.res.node_def.insert(pat.id, def);
            }
            PatKind::Result { is_ok, sub } => {
                let key = if *is_ok { "Ok" } else { "Err" };
                if let Some(&def) = self.prelude_values.get(&sym(key)) {
                    self.res.variant_def.insert(pat.id, def);
                    self.record_use(def, pat.id, pat.span, false, UseKind::Variant);
                }
                self.resolve_pattern_in(sub, seen);
            }
            PatKind::Tuple(elems) => {
                for elem in elems {
                    self.resolve_pattern_in(elem, seen);
                }
            }
            PatKind::Struct { fields, .. } => {
                for (_, sub) in fields {
                    if let Some(sub) = sub {
                        self.resolve_pattern_in(sub, seen);
                    }
                }
            }
            PatKind::Enum { args, .. } => {
                for arg in args {
                    self.resolve_pattern_in(arg, seen);
                }
            }
            PatKind::Or(_) => self.resolve_pattern_in(pat, seen),
        }
    }

    /// Like `resolve_pattern_single`, but reuses a name's `DefId` from `shared`
    /// instead of allocating a fresh one, so every alternative of one
    /// or-pattern maps a given name to the same binding.
    fn resolve_pattern_shared(
        &mut self,
        pat: &Pat,
        shared: &mut HashMap<Symbol, DefId>,
        seen: &mut HashMap<Symbol, Span>,
    ) {
        match &pat.kind {
            PatKind::Wild | PatKind::None | PatKind::Literal(_) | PatKind::Range { .. } => {}
            PatKind::Binding {
                name, name_span, ..
            } => {
                self.note_pattern_duplicate(name, pat.span, seen);
                let def = if let Some(&def) = shared.get(name) {
                    def
                } else {
                    let def = self.define_local(name, pat.span, *name_span, false);
                    shared.insert(name.clone(), def);
                    def
                };
                self.res.node_def.insert(pat.id, def);
            }
            PatKind::Result { is_ok, sub } => {
                let key = if *is_ok { "Ok" } else { "Err" };
                if let Some(&def) = self.prelude_values.get(&sym(key)) {
                    self.res.variant_def.insert(pat.id, def);
                    self.record_use(def, pat.id, pat.span, false, UseKind::Variant);
                }
                self.resolve_pattern_shared(sub, shared, seen);
            }
            PatKind::Tuple(elems) => {
                for elem in elems {
                    self.resolve_pattern_shared(elem, shared, seen);
                }
            }
            PatKind::Struct { fields, .. } => {
                for (_, sub) in fields {
                    if let Some(sub) = sub {
                        self.resolve_pattern_shared(sub, shared, seen);
                    }
                }
            }
            PatKind::Enum { args, .. } => {
                for arg in args {
                    self.resolve_pattern_shared(arg, shared, seen);
                }
            }
            PatKind::Or(alts) => {
                // A nested or threads the enclosing scope so a name bound
                // inside it reuses the outer alternative's `DefId` (phase-46
                // rev 12); otherwise a sibling alternative would allocate a
                // fresh binding for the same name and the arm body could not
                // read a single local. Each alternative gets a fresh `seen`, as
                // in `resolve_pattern_in`, so re-binding across alternatives is
                // not a duplicate.
                for alt in alts {
                    let mut alt_seen: HashMap<Symbol, Span> = HashMap::new();
                    self.resolve_pattern_shared(alt, shared, &mut alt_seen);
                }
            }
        }
    }
}

/// Collects the type and constant references that form an item's externally
/// visible signature. Function bodies are deliberately not walked: locals are
/// not part of the API surface (Phase 43 §33).
fn collect_surface_types(
    item: &Item,
    types: &mut Vec<(NodeId, Span)>,
    consts: &mut Vec<(NodeId, Span)>,
    predicates: &mut Vec<(Symbol, Span)>,
) {
    match item {
        // Phase 55 §2.2: expanded before resolution.
        Item::ItemWhen(_) => {}
        Item::ForType(_) => {}
        Item::Export(decl) => collect_surface_types(&decl.item, types, consts, predicates),
        Item::Internal(decl) => collect_surface_types(&decl.item, types, consts, predicates),
        Item::Struct(decl) => {
            collect_generics_surface(&decl.generics, types, consts);
            for field in &decl.fields {
                collect_type_surface(&field.ty, types, consts);
            }
            for method in &decl.methods {
                collect_method_surface(method, types, consts);
            }
        }
        Item::Enum(decl) => {
            collect_generics_surface(&decl.generics, types, consts);
            for variant in &decl.variants {
                for payload in &variant.payload {
                    collect_type_surface(payload, types, consts);
                }
            }
        }
        Item::Fn(decl) => {
            collect_generics_surface(&decl.generics, types, consts);
            for param in &decl.params {
                collect_type_surface(&param.ty, types, consts);
            }
            if let Some(ret) = &decl.ret {
                collect_type_surface(ret, types, consts);
            }
            if let Some(clause) = &decl.where_clause {
                collect_predicate_surface(clause, types, consts, predicates);
            }
        }
        Item::Class(decl) => {
            collect_generics_surface(&decl.generics, types, consts);
            if let Some(base) = &decl.base {
                collect_type_surface(base, types, consts);
            }
            for iface in &decl.interfaces {
                collect_type_surface(iface, types, consts);
            }
            for member in &decl.members {
                match member {
                    ClassMember::Field(field) => collect_type_surface(&field.ty, types, consts),
                    ClassMember::Method(method) => collect_method_surface(method, types, consts),
                }
            }
        }
        Item::Interface(decl) => {
            collect_generics_surface(&decl.generics, types, consts);
            for sup in &decl.supers {
                collect_type_surface(sup, types, consts);
            }
            for method in &decl.methods {
                collect_method_surface(method, types, consts);
            }
        }
        Item::Distinct(decl) => collect_type_surface(&decl.base, types, consts),
        Item::TypeAlias(_) => {}
        Item::TypePredicate(decl) => {
            collect_generics_surface(&decl.generics, types, consts);
            collect_predicate_surface(&decl.formula, types, consts, predicates);
        }
        Item::Const(decl) => {
            if let Some(ty) = &decl.ty {
                collect_type_surface(ty, types, consts);
            }
        }
        Item::Global(decl) => {
            if let Some(ty) = &decl.ty {
                collect_type_surface(ty, types, consts);
            }
        }
        Item::Extend(decl) => {
            // Phase 43 P43.5.5 (A43-03): an exported extension exposes its
            // receiver, bounds, `where` clause and method signatures.
            collect_generics_surface(&decl.generics, types, consts);
            collect_type_surface(&decl.target, types, consts);
            if let Some(clause) = &decl.where_clause {
                collect_predicate_surface(clause, types, consts, predicates);
            }
            for method in &decl.methods {
                collect_method_surface(method, types, consts);
            }
        }
        Item::Overload(_)
        | Item::Implements(_)
        | Item::Import(_)
        | Item::CImport(_)
        | Item::BuildInput(_)
        | Item::BuildGenerator(_) => {}
    }
}

fn collect_method_surface(
    method: &MethodDecl,
    types: &mut Vec<(NodeId, Span)>,
    consts: &mut Vec<(NodeId, Span)>,
) {
    for param in &method.params {
        collect_type_surface(&param.ty, types, consts);
    }
    if let Some(ret) = &method.ret {
        collect_type_surface(ret, types, consts);
    }
}

fn collect_generics_surface(
    generics: &[GenericParam],
    types: &mut Vec<(NodeId, Span)>,
    consts: &mut Vec<(NodeId, Span)>,
) {
    for generic in generics {
        for bound in &generic.bounds {
            collect_type_surface(bound, types, consts);
        }
    }
}

fn collect_type_surface(
    ty: &TypeRef,
    types: &mut Vec<(NodeId, Span)>,
    consts: &mut Vec<(NodeId, Span)>,
) {
    types.push((ty.id, ty.span));
    match &ty.kind {
        TypeRefKind::Path { segments } => {
            for segment in segments {
                for arg in &segment.args {
                    collect_type_surface(arg, types, consts);
                }
            }
        }
        TypeRefKind::Tuple(elems) => {
            for elem in elems {
                collect_type_surface(elem, types, consts);
            }
        }
        TypeRefKind::Array { elem, len } => {
            collect_type_surface(elem, types, consts);
            consts.push((len.id, len.span));
        }
        TypeRefKind::Slice(elem)
        | TypeRefKind::Optional(elem)
        | TypeRefKind::PackExpansion(elem)
        | TypeRefKind::Access { ty: elem, .. } => collect_type_surface(elem, types, consts),
        TypeRefKind::Func { params, ret, .. } => {
            for param in params {
                collect_type_surface(param, types, consts);
            }
            collect_type_surface(ret, types, consts);
        }
        TypeRefKind::Const(c) => consts.push((c.id, c.span)),
        TypeRefKind::Error => {}
    }
}

fn collect_predicate_surface(
    expr: &PredicateExpr,
    types: &mut Vec<(NodeId, Span)>,
    consts: &mut Vec<(NodeId, Span)>,
    predicates: &mut Vec<(Symbol, Span)>,
) {
    match expr {
        PredicateExpr::Target { .. } => {}
        PredicateExpr::Property { ty, .. } | PredicateExpr::Compare { ty, .. } => {
            collect_type_surface(ty, types, consts);
        }
        PredicateExpr::ConstCompare { left, right, .. } => {
            for operand in [left, right] {
                match operand.index_base() {
                    Some(base) => collect_type_surface(&base, types, consts),
                    None => collect_type_surface(operand, types, consts),
                }
            }
        }
        PredicateExpr::Satisfies { ty, iface, .. } => {
            collect_type_surface(ty, types, consts);
            collect_type_surface(iface, types, consts);
        }
        PredicateExpr::Apply { name, args, span } => {
            predicates.push((name.clone(), *span));
            for arg in args {
                collect_type_surface(arg, types, consts);
            }
        }
        PredicateExpr::Not(inner, _) | PredicateExpr::Paren(inner, _) => {
            collect_predicate_surface(inner, types, consts, predicates);
        }
        PredicateExpr::And(a, b, _) | PredicateExpr::Or(a, b, _) => {
            collect_predicate_surface(a, types, consts, predicates);
            collect_predicate_surface(b, types, consts, predicates);
        }
        PredicateExpr::Literal { .. } => {}
    }
}

/// Phase 55 §2.3 item 8 (P55-04): an item set is used in the module that declares
/// it. Publishing it (`export`/`internal`) or binding one through an `import` is
/// **E5509**.
fn item_set_locality(span: Span, message: &str, label: &str) -> Diagnostic {
    Diagnostic::error("E5509", message)
        .with_primary(span, label)
        .with_note(Diagnostic::note(
            "an item set is the compile-time registry that `for item` walks and `NAME.count` \
             reads; it is not a value and is not visible to another module",
        ))
}

/// The node id of an item declaration (the canonical accessor; `Item::span` is
/// the canonical span accessor). Public so a later stage can map an item back to
/// its definition - the item-set membership rule needs exactly that.
pub fn item_node_id(item: &Item) -> NodeId {
    match item {
        Item::ItemWhen(decl) => decl.id,
        Item::ForType(decl) => decl.id,
        Item::Struct(decl) => decl.id,
        Item::Enum(decl) => decl.id,
        Item::Fn(decl) => decl.id,
        Item::Class(decl) => decl.id,
        Item::Interface(decl) => decl.id,
        Item::Distinct(decl) => decl.id,
        Item::Extend(decl) => decl.id,
        Item::Implements(decl) => decl.id,
        Item::Overload(decl) => decl.id,
        Item::TypePredicate(decl) => decl.id,
        Item::TypeAlias(decl) => decl.id,
        Item::Const(decl) => decl.id,
        Item::Global(decl) => decl.id,
        Item::BuildInput(decl) => decl.id,
        Item::BuildGenerator(decl) => decl.id,
        Item::Import(decl) => decl.id,
        Item::CImport(decl) => decl.id,
        Item::Export(decl) => decl.id,
        Item::Internal(decl) => decl.id,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::{ModuleGraph, ModulePath};
    use span::SourceMap;
    use symbol::sym;

    fn one_module_graph(source: span::SourceId) -> ModuleGraph {
        let mut graph = ModuleGraph::new();
        graph.alloc_module(ModulePath::new(vec![sym("main")]), source);
        graph
    }

    /// CR-resolve-11: a duplicate `type predicate` in one module is E0203, not a
    /// silent overwrite.
    #[test]
    fn a_duplicate_predicate_is_e0203() {
        let mut sm = SourceMap::new();
        let src = sm.add(
            "t.tn",
            "type predicate P<T> = T.Copyable;\n\
             type predicate P<T> = T.Movable;\n",
        );
        let parsed = parser::parse(&sm, src);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let result = resolve(&parsed.ast, src);
        assert!(
            result
                .errors
                .iter()
                .any(|diagnostic| diagnostic.code == "E0203"),
            "{:?}",
            result.errors
        );
    }

    /// Phase 48 rev 15 (S20): every extension records the declaration of its
    /// receiver type, and a receiver with no defining module records `None`.
    #[test]
    fn an_extension_records_its_receiver_type() {
        let mut sm = SourceMap::new();
        let src = sm.add(
            "t.tn",
            "struct S {}\n\
             extension SM for S {\n\
                 function m(read self): i32 { return 1; }\n\
             }\n\
             extension Zero for i32 {\n\
                 function zero(): i32 { return 0; }\n\
             }\n",
        );
        let parsed = parser::parse(&sm, src);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let result = resolve(&parsed.ast, src);
        assert!(result.errors.is_empty(), "{:?}", result.errors);

        let def_of = |name: &str| {
            result
                .defs
                .iter()
                .find(|def| def.name.as_ref() == name)
                .map(|def| def.id)
                .unwrap_or_else(|| panic!("no def named {name}"))
        };
        let recv_of = |name: &str| {
            *result
                .res
                .extension_receiver
                .get(&def_of(name))
                .unwrap_or_else(|| panic!("no receiver recorded for {name}"))
        };
        let s = def_of("S");
        assert_eq!(
            recv_of("SM"),
            Some(s),
            "a pack over a nominal type records that type's declaration"
        );
        assert_eq!(
            result.defs.get(s).span.src,
            src,
            "the recorded declaration is the one this module defines"
        );
        // A builtin primitive resolves to a `BuiltinType` declaration. Its span is
        // the dummy span of the calling file, so the same-module rule must exclude
        // the kind explicitly instead of comparing sources alone.
        let zero = recv_of("Zero").expect("a primitive receiver resolves to a builtin declaration");
        assert_eq!(
            result.defs.get(zero).kind,
            DefKind::BuiltinType,
            "a primitive receiver is a compiler-provided type, not a module declaration"
        );
    }

    /// CR-resolve-10: the entry point pairs `asts` with `graph.modules` by index,
    /// so a mismatched slice is rejected at entry instead of losing modules or
    /// panicking later.
    #[test]
    fn resolve_modules_requires_one_crate_per_module() {
        let mut sm = SourceMap::new();
        let source = sm.add("main.tn", "");
        let graph = one_module_graph(source);

        let mut missing: Vec<Crate> = Vec::new();
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            resolve_modules(&graph, &mut missing)
        }));
        assert!(
            outcome.is_err(),
            "a missing crate must not resolve silently"
        );

        let mut extra: Vec<Crate> = vec![Crate { items: Vec::new() }, Crate { items: Vec::new() }];
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            resolve_modules(&graph, &mut extra)
        }));
        assert!(outcome.is_err(), "an extra crate must be rejected at entry");

        let mut exact: Vec<Crate> = vec![Crate { items: Vec::new() }];
        let result = resolve_modules(&graph, &mut exact);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }
}
