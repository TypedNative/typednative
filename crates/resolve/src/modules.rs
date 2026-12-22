//! Phase 43 module model: [`ModuleId`], [`ModulePath`], [`ModuleGraph`], and
//! [`ExportMap`].
//!
//! One `.tn` file defines exactly one namespace. Module identity is
//! `LogicalRoot + RelativeModulePath`, never an absolute filesystem path, so a
//! later package phase can add named roots without changing import semantics.
//! An [`ExportMap`] holds only declarations owned by its module, which
//! structurally forbids re-export.
//!
//! Discovery itself (mapping `import a.b.c;` to a file and building the graph)
//! runs in the driver, which parses each loaded file.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::{Path, PathBuf};

use ast::NodeId;
use symbol::Symbol;

use span::{SourceId, SourceMap, Span};

use crate::{DefId, DefTable, ModulePackages, Resolution};

/// Identifies a module (one source file) within a compilation.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct ModuleId(pub u32);

/// Identifies a logical source root. Phase 43 has exactly one (the project
/// root); the type exists so Phase 44 can add named roots.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct SourceRootId(pub u32);

/// A logical module path such as `render.camera`, stored as its segments.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct ModulePath(Vec<Symbol>);

impl ModulePath {
    pub fn new(segments: impl IntoIterator<Item = Symbol>) -> ModulePath {
        ModulePath(segments.into_iter().collect())
    }

    pub fn segments(&self) -> &[Symbol] {
        &self.0
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn last(&self) -> Option<&Symbol> {
        self.0.last()
    }

    /// Drops the final segment (`a.b.C` -> `a.b`), or `None` at the root.
    pub fn parent(&self) -> Option<ModulePath> {
        if self.0.len() <= 1 {
            None
        } else {
            Some(ModulePath(self.0[..self.0.len() - 1].to_vec()))
        }
    }

    /// The source-root-relative file this module maps to (`a/b/c.tn`).
    pub fn relative_file(&self) -> PathBuf {
        let mut path = PathBuf::new();
        let last = self.0.len().saturating_sub(1);
        for (index, segment) in self.0.iter().enumerate() {
            if index == last {
                path.push(format!("{segment}.tn"));
            } else {
                path.push(segment.as_ref());
            }
        }
        path
    }

    /// A host-independent case-folded key used to detect path collisions.
    pub fn case_key(&self) -> String {
        self.0
            .iter()
            .map(|segment| segment.to_lowercase())
            .collect::<Vec<_>>()
            .join("/")
    }
}

impl fmt::Display for ModulePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, segment) in self.0.iter().enumerate() {
            if index > 0 {
                f.write_str(".")?;
            }
            f.write_str(segment)?;
        }
        Ok(())
    }
}

/// The target an `import` binds its local name to: either a whole module or a
/// single declaration owned by one (Phase 43 §15). An import never allocates a
/// new [`DefId`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportTarget {
    Module(ModuleId),
    Def(DefId),
}

/// The declarations a module publishes across its boundary. Only declarations
/// owned by the module appear here; there is no imported target, so re-export
/// is impossible by construction.
#[derive(Clone, Debug, Default)]
pub struct ExportMap {
    items: HashMap<Symbol, DefId>,
}

impl ExportMap {
    pub fn new() -> ExportMap {
        ExportMap::default()
    }

    /// Inserts an owned declaration. Returns whether the name was new.
    pub fn insert(&mut self, name: Symbol, def: DefId) -> bool {
        self.items.insert(name, def).is_none()
    }

    /// Inserts an owned declaration only when the name is still free: the
    /// first declaration in source order wins (CR-resolve-06). A duplicate
    /// exported name is reported elsewhere; this only makes which `DefId` the
    /// map names independent of hash iteration order.
    pub(crate) fn insert_first(&mut self, name: Symbol, def: DefId) -> bool {
        if self.items.contains_key(&name) {
            return false;
        }
        self.items.insert(name, def).is_none()
    }

    pub fn get(&self, name: &Symbol) -> Option<DefId> {
        self.items.get(name).copied()
    }

    pub fn contains(&self, name: &Symbol) -> bool {
        self.items.contains_key(name)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The map in name order, so a caller that renders or diffs it is stable
    /// across runs (the backing store is a `HashMap`).
    pub fn iter(&self) -> impl Iterator<Item = (&Symbol, DefId)> {
        let mut entries: Vec<(&Symbol, DefId)> =
            self.items.iter().map(|(name, def)| (name, *def)).collect();
        entries.sort_by(|a, b| a.0.as_ref().cmp(b.0.as_ref()));
        entries.into_iter()
    }

    /// The exported definitions in a stable order (CR-resolve-06).
    ///
    /// `Resolution::exported` is a `HashSet<DefId>`, whose iteration order
    /// depends on the per-set hash seed, so anything built by walking it — the
    /// export map, the module scope's exports — used to pick a different
    /// survivor for two same-named exports from run to run. Sorting by
    /// `(source, span)` makes the order the source order (with `DefId` as the
    /// final tie-break), so "the first declaration wins" is a rule, not a hash
    /// accident.
    pub(crate) fn exported_in_source_order(defs: &DefTable, res: &Resolution) -> Vec<DefId> {
        let mut exported: Vec<DefId> = res.exported.iter().copied().collect();
        exported.sort_by_key(|def| {
            let data = defs.get(*def);
            (data.span.src.0, data.span.lo.0, data.span.hi.0, def.0)
        });
        exported
    }

    /// Builds the export map of a resolved module from its `export`ed
    /// declarations. Imports never create defs, so nothing else can appear.
    pub fn from_resolution(defs: &DefTable, res: &Resolution) -> ExportMap {
        let mut map = ExportMap::new();
        for def in Self::exported_in_source_order(defs, res) {
            map.insert_first(defs.get(def).name.clone(), def);
        }
        map
    }

    /// The exported declarations owned by the module whose source is `source`
    /// (Phase 43 increment 3). A definition belongs to the module its span
    /// points at, so this filters the global exported set per module.
    pub fn from_exported(defs: &DefTable, res: &Resolution, source: SourceId) -> ExportMap {
        let mut map = ExportMap::new();
        for def in Self::exported_in_source_order(defs, res) {
            let data = defs.get(def);
            if data.span.src == source {
                map.insert_first(data.name.clone(), def);
            }
        }
        map
    }
}

/// One module's identity, source file, recorded imports, and exports.
#[derive(Clone, Debug)]
pub struct ModuleData {
    pub id: ModuleId,
    pub path: ModulePath,
    pub source: span::SourceId,
    pub imports: Vec<crate::ImportBinding>,
    /// Module prefixes named by fully-qualified paths (`engine.world.World`
    /// records `engine.world`). A fully-qualified reference loads a module
    /// without an `import` declaration, so it is a real dependency edge for the
    /// Phase 50 layer check even though it is not a name binding.
    pub qualified_refs: Vec<(ModulePath, Span)>,
    pub exports: ExportMap,
}

/// Actual source mapping for one loaded logical binding. The prefix is the
/// alias stripped before resolving a file inside `directory` (empty for the
/// ordinary source root); it cannot be recovered from module-path depth.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleSourceRoot {
    pub directory: PathBuf,
    pub logical_prefix: ModulePath,
}

/// The discovered module graph, frozen after discovery.
#[derive(Clone, Debug, Default)]
pub struct ModuleGraph {
    pub modules: Vec<ModuleData>,
    pub by_path: HashMap<ModulePath, ModuleId>,
    source_owners: HashMap<SourceId, crate::loader::SourceOwner>,
    generated_sources: HashSet<SourceId>,
    source_roots: HashMap<ModulePath, ModuleSourceRoot>,
    frozen: bool,
}

impl ModuleGraph {
    pub fn new() -> ModuleGraph {
        ModuleGraph::default()
    }

    /// The root module is always `ModuleId(0)`.
    pub fn main(&self) -> ModuleId {
        ModuleId(0)
    }

    pub fn len(&self) -> usize {
        self.modules.len()
    }

    pub fn is_empty(&self) -> bool {
        self.modules.is_empty()
    }

    pub fn get(&self, id: ModuleId) -> &ModuleData {
        &self.modules[id.0 as usize]
    }

    pub fn get_mut(&mut self, id: ModuleId) -> &mut ModuleData {
        &mut self.modules[id.0 as usize]
    }

    pub fn module_for(&self, path: &ModulePath) -> Option<ModuleId> {
        self.by_path.get(path).copied()
    }

    /// Trusted package/product provenance retained from discovery, if supplied.
    pub fn source_owner(&self, source: SourceId) -> Option<&crate::loader::SourceOwner> {
        self.source_owners.get(&source)
    }

    /// Positive generated-provider proof, independent of filename or alias.
    /// False alone does not establish editability for an unknown loader.
    pub fn is_generated_source(&self, source: SourceId) -> bool {
        self.generated_sources.contains(&source)
    }

    /// Actual mapper root and stripped prefix for this loaded logical binding.
    pub fn source_root(&self, path: &ModulePath) -> Option<&ModuleSourceRoot> {
        self.source_roots.get(path)
    }

    /// Inverse source mapping for an ordinary file relocation through this
    /// exact logical binding. Product/generated sources cannot be relocated.
    pub fn relocated_module_path(
        &self,
        binding: &ModulePath,
        destination: &Path,
    ) -> Option<ModulePath> {
        let module = self.get(self.module_for(binding)?);
        if self.is_generated_source(module.source)
            || matches!(
                self.source_owner(module.source),
                Some(crate::loader::SourceOwner::Product { .. })
            )
        {
            return None;
        }
        let root = self.source_root(binding)?;
        let destination = pkg::fs::lexical_path(destination);
        let relative = destination.strip_prefix(&root.directory).ok()?;
        if relative
            .extension()
            .and_then(|extension| extension.to_str())
            != Some("tn")
        {
            return None;
        }
        let mut segments = root.logical_prefix.segments().to_vec();
        for component in relative.with_extension("").components() {
            let std::path::Component::Normal(segment) = component else {
                return None;
            };
            let segment = segment.to_str()?;
            if !crate::loader::valid_segment(segment) {
                return None;
            }
            segments.push(symbol::sym(segment));
        }
        Some(ModulePath::new(segments))
    }

    pub(crate) fn record_source_provenance(
        &mut self,
        module: ModuleId,
        binding: ModulePath,
        owner: Option<crate::loader::SourceOwner>,
        root: Option<ModuleSourceRoot>,
        generated: bool,
    ) {
        debug_assert!(!self.frozen, "module graph is frozen");
        let source = self.get(module).source;
        if let Some(owner) = owner {
            if let Some(previous) = self.source_owners.insert(source, owner.clone()) {
                debug_assert_eq!(previous, owner, "aliases cannot change a source's provider");
            }
        }
        if generated {
            self.generated_sources.insert(source);
        }
        if let Some(root) = root {
            self.source_roots.insert(binding, root);
        }
    }

    /// Allocates a module and records its path. Structure changes are only
    /// legal before [`ModuleGraph::freeze`].
    pub fn alloc_module(&mut self, path: ModulePath, source: span::SourceId) -> ModuleId {
        debug_assert!(!self.frozen, "module graph is frozen");
        let id = ModuleId(self.modules.len() as u32);
        self.by_path.insert(path.clone(), id);
        self.modules.push(ModuleData {
            id,
            path,
            source,
            imports: Vec::new(),
            qualified_refs: Vec::new(),
            exports: ExportMap::new(),
        });
        id
    }

    /// Marks the graph closed: no module, path, or edge may be added after this.
    pub fn freeze(&mut self) {
        self.frozen = true;
    }

    pub fn is_frozen(&self) -> bool {
        self.frozen
    }

    /// Replaces a module's derived export map (algorithm step 2, after freeze).
    pub fn set_exports(&mut self, id: ModuleId, exports: ExportMap) {
        self.modules[id.0 as usize].exports = exports;
    }
}

/// Phase 44 increment 7: maps each discovered module to the package that owns
/// its source file (the deepest package root wins). The result drives
/// `internal` visibility in `resolve`; filesystem proximity never grants
/// access, so a file below a dependency package's root belongs to that
/// dependency even when nested inside the root package's tree.
///
/// The caller passes a [`pkg::graph::PackageIndex`], not the whole
/// `PackageGraph` (CR-resolve-08): ownership plus each package's name and
/// version is everything this crate reads.
pub fn module_packages(
    sm: &SourceMap,
    graph: &ModuleGraph,
    packages: &pkg::graph::PackageIndex,
) -> ModulePackages {
    let package_of = graph
        .modules
        .iter()
        .map(|module| {
            let file = sm.file(module.source).name();
            packages
                .package_for_path(Path::new(file))
                .map(|id| id.0)
                .unwrap_or(0)
        })
        .collect();
    let names = packages.names().map(str::to_string).collect();
    let versions = packages.versions().map(str::to_string).collect();
    let declared = packages.declared().collect();
    ModulePackages::new(package_of, names, versions).with_declared(declared)
}

/// Phase 48 I2 §5.6: an extension method is selectable only when its extension
/// is **active** in the calling module — locally declared or explicitly imported
/// as a named exported extension. Importing the containing module does not
/// activate it (Phase 43 rev 8). Method resolution already filters receiver-dot
/// candidates; this pass covers the remaining method selections (`for` protocol
/// hooks) and reports **E4806**, distinguishing an exported extension that needs
/// an explicit import from a non-exported or anonymous one.
///
/// `method_uses` carries the `(node, method)` pairs the type checker selected
/// (plain calls plus `for` protocol hooks); passing them in keeps this crate
/// free of a dependency on `ty`.
pub fn check_extension_visibility(
    graph: &ModuleGraph,
    defs: &DefTable,
    res: &Resolution,
    method_uses: &[(NodeId, DefId)],
    method_use_spans: &HashMap<NodeId, Span>,
    handler: &diag::Handler,
) {
    let source_module: HashMap<SourceId, ModuleId> = graph
        .modules
        .iter()
        .map(|module| (module.source, module.id))
        .collect();
    let mut direct_imports: HashMap<ModuleId, HashSet<ModuleId>> = HashMap::new();
    for module in &graph.modules {
        for binding in &module.imports {
            let full = ModulePath::new(binding.path.iter().cloned());
            if let Some(target) = graph.module_for(&full) {
                direct_imports.entry(module.id).or_default().insert(target);
            }
        }
    }
    for &(node, mdef) in method_uses {
        if !res.extension_methods.contains(&mdef) {
            continue;
        }
        let Some(span) = method_use_spans.get(&node).copied() else {
            continue;
        };
        let Some(&caller) = source_module.get(&span.src) else {
            continue;
        };
        let method = defs.get(mdef);
        let Some(&ext) = res.extension_block_of_method.get(&mdef) else {
            // An `implements` method (or the synthetic prelude exemption, whose
            // synthetic `<prelude>` source is not a module). `implements`
            // methods follow their type's defining module: visible when that
            // module is directly imported (Phase 43 §25). The prelude extension
            // is active in every module (Phase 48 §5.12).
            let Some(&defining) = source_module.get(&method.span.src) else {
                continue;
            };
            if caller == defining
                || direct_imports
                    .get(&caller)
                    .is_some_and(|imports| imports.contains(&defining))
            {
                continue;
            }
            handler.emit(
                diag::Diagnostic::error(
                    "E4305",
                    format!(
                        "extension method `{}` is not visible in module `{}`",
                        method.name,
                        graph.get(caller).path
                    ),
                )
                .with_primary(span, "its defining module is not directly imported")
                .with_note(
                    diag::Diagnostic::note(format!(
                        "defined in module `{}`",
                        graph.get(defining).path
                    ))
                    .with_primary(method.span, "add a direct `import` of this module"),
                ),
            );
            continue;
        };
        let active = res.global_extensions.contains(&ext)
            || res
                .active_extensions
                .get(&span.src)
                .is_some_and(|set| set.contains(&ext));
        if active {
            continue;
        }
        let ext_name = defs.get(ext).name.clone();
        let exported_named = res.exported.contains(&ext) && ext_name.as_ref() != "extension";
        // Phase 50 I1 §2.5 / Phase 48 rev 15: a standard-library pack that
        // extends a type of **another** module is never activated by importing a
        // library module (or by the prelude); the implicit activation is
        // **E5004**, not the generic E4806. A pack of its receiver type's own
        // module is in the active set and never reaches this branch.
        if res.library_extensions.contains(&ext) {
            handler.emit(
                diag::Diagnostic::error(
                    "E5004",
                    format!(
                        "standard-library extension `{ext_name}` is not active in module `{}`",
                        graph.get(caller).path
                    ),
                )
                .with_primary(span, "extension method is not active at this call site")
                .with_note(diag::Diagnostic::note(format!(
                    "`{ext_name}` belongs to the standard library and extends a type of \
                     another module, so importing a library module does not activate it and \
                     the prelude never does; activate it explicitly (Phase 50 §2.5, Phase 48 \
                     §5.6)"
                ))),
            );
            continue;
        }
        let note = if exported_named {
            diag::Diagnostic::note(format!(
                "`{ext_name}` is exported; activate it with an explicit \
                 `import <module>.{ext_name}` — a pack declared by another module is not \
                 activated by importing the module that declares its receiver type (Phase 48 \
                 §5.6 rev 15)"
            ))
        } else {
            diag::Diagnostic::note(format!(
                "`{ext_name}` is not visible here; anonymous and non-exported extensions \
                 are active only in their declaring module"
            ))
        };
        handler.emit(
            diag::Diagnostic::error(
                "E4806",
                format!(
                    "extension `{ext_name}` is not active in module `{}`",
                    graph.get(caller).path
                ),
            )
            .with_primary(span, "extension method is not active at this call site")
            .with_note(note),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::DefKind;
    use span::{SourceId, SourceMap};
    use symbol::sym;

    #[test]
    fn export_map_holds_owned_names_only() {
        let mut map = ExportMap::new();
        assert!(map.is_empty());
        assert!(map.insert(sym("Camera"), DefId(7)));
        assert!(!map.insert(sym("Camera"), DefId(7)));
        assert!(map.contains(&sym("Camera")));
        assert_eq!(map.get(&sym("Camera")), Some(DefId(7)));
        assert_eq!(map.len(), 1);
        assert_eq!(map.iter().count(), 1);
    }

    /// CR-resolve-06: `Resolution::exported` is a `HashSet`, so the survivor of
    /// two same-named exports used to depend on the per-set hash seed. The
    /// export map must name the first declaration in source order, every time.
    #[test]
    fn a_duplicate_export_name_resolves_in_source_order() {
        let mut defs = DefTable::default();
        let mut sm = SourceMap::new();
        let src = sm.add("dup.tn", "first\nsecond\n");
        let earlier = defs.alloc(
            DefKind::Fn,
            sym("f"),
            span::Span::new(src, span::BytePos(0), span::BytePos(5)),
            span::Span::new(src, span::BytePos(0), span::BytePos(5)),
            None,
            None,
        );
        let later = defs.alloc(
            DefKind::Fn,
            sym("f"),
            span::Span::new(src, span::BytePos(6), span::BytePos(12)),
            span::Span::new(src, span::BytePos(6), span::BytePos(12)),
            None,
            None,
        );
        // A fresh `HashSet` per iteration gets a fresh random seed, so an
        // order-dependent builder would diverge within this loop.
        for attempt in 0..32 {
            let mut res = Resolution::default();
            if attempt % 2 == 0 {
                res.exported.insert(later);
                res.exported.insert(earlier);
            } else {
                res.exported.insert(earlier);
                res.exported.insert(later);
            }
            let all = ExportMap::from_resolution(&defs, &res);
            assert_eq!(all.get(&sym("f")), Some(earlier), "attempt {attempt}");
            let owned = ExportMap::from_exported(&defs, &res, src);
            assert_eq!(owned.get(&sym("f")), Some(earlier), "attempt {attempt}");
            assert_eq!(owned.len(), 1, "one name, not two entries");
        }
    }

    /// The map renders in name order, not hash order.
    #[test]
    fn export_map_iterates_in_name_order() {
        let mut map = ExportMap::new();
        for name in ["zeta", "alpha", "mid"] {
            map.insert(sym(name), DefId(0));
        }
        let names: Vec<String> = map.iter().map(|(name, _)| name.to_string()).collect();
        assert_eq!(names, vec!["alpha", "mid", "zeta"]);
    }

    #[test]
    fn export_map_from_resolution_is_owned_and_flattened() {
        let mut sm = SourceMap::new();
        let source = "\
export struct Camera { fov: f32, }
function internal() {}
export function make(): i32 { return 1; }
";
        let src = sm.add("camera.tn", source);
        let parsed = parser::parse(&sm, src);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let resolved = crate::resolve(&parsed.ast, src);
        assert!(resolved.errors.is_empty(), "{:?}", resolved.errors);
        let map = ExportMap::from_resolution(&resolved.defs, &resolved.res);
        assert!(map.contains(&sym("Camera")));
        assert!(map.contains(&sym("make")));
        assert!(!map.contains(&sym("internal")));
    }

    #[test]
    fn import_binding_and_target_identity() {
        let binding = crate::ImportBinding {
            local_name: sym("Camera"),
            local_name_span: span::Span::new(SourceId(0), span::BytePos(0), span::BytePos(0)),
            path: vec![sym("render"), sym("camera"), sym("Camera")],
            path_spans: vec![span::Span::new(
                SourceId(0),
                span::BytePos(0),
                span::BytePos(0),
            )],
            alias: None,
            alias_span: None,
            span: span::Span::new(SourceId(0), span::BytePos(0), span::BytePos(0)),
            exported: false,
        };
        assert_eq!(binding.local_name.as_ref(), "Camera");
        assert_eq!(binding.path.len(), 3);
        // Aliases rebind the local name but never the target.
        let aliased = crate::ImportBinding {
            local_name: sym("Cam"),
            local_name_span: binding.local_name_span,
            path: binding.path.clone(),
            path_spans: binding.path_spans.clone(),
            alias: Some(sym("Cam")),
            alias_span: Some(binding.local_name_span),
            span: binding.span,
            exported: false,
        };
        assert_eq!(aliased.local_name.as_ref(), "Cam");
        assert_eq!(aliased.path, binding.path);
        // `ImportTarget` keeps module and declaration identity distinct.
        assert_ne!(
            ImportTarget::Module(ModuleId(1)),
            ImportTarget::Def(DefId(1))
        );
    }

    #[test]
    fn module_graph_alloc_lookup_and_freeze() {
        let mut graph = ModuleGraph::new();
        let root = graph.alloc_module(ModulePath::new(vec![sym("main")]), SourceId(0));
        let nested = graph.alloc_module(
            ModulePath::new(vec![sym("render"), sym("camera")]),
            SourceId(1),
        );
        assert_eq!(graph.main(), root);
        assert_eq!(graph.len(), 2);
        assert_eq!(
            graph.module_for(&ModulePath::new(vec![sym("render"), sym("camera")])),
            Some(nested)
        );
        assert_eq!(graph.get(nested).path.to_string(), "render.camera");
        assert_eq!(
            graph
                .get(nested)
                .path
                .relative_file()
                .to_string_lossy()
                .replace('\\', "/"),
            "render/camera.tn"
        );
        assert!(!graph.is_frozen());
        graph.freeze();
        assert!(graph.is_frozen());
    }

    #[test]
    fn module_path_parent_and_case_key() {
        let path = ModulePath::new(vec![sym("a"), sym("B"), sym("c")]);
        assert_eq!(path.parent().unwrap().to_string(), "a.B");
        assert_eq!(
            ModulePath::new(vec![sym("A"), sym("b"), sym("C")]).case_key(),
            path.case_key()
        );
    }

    /// Phase 50 I1 §2.5: an inactive extension owned by a standard-library layer
    /// module is **E5004** (not the generic E4806). This is the test-only
    /// control for the rule: the reserved-root member import that would activate
    /// a real library pack is not yet supported, so a synthetic library module
    /// exercises the check directly.
    #[test]
    fn library_extension_inactive_is_e5004() {
        let mut graph = ModuleGraph::new();
        graph.alloc_module(ModulePath::new(vec![sym("main")]), SourceId(0));
        graph.alloc_module(ModulePath::new(vec![sym("std"), sym("time")]), SourceId(1));
        graph.freeze();

        let lib_span = Span::new(SourceId(1), span::BytePos(0), span::BytePos(0));
        let mut defs = DefTable::default();
        let ext = defs.alloc(
            crate::table::DefKind::Extension,
            sym("TimeExt"),
            lib_span,
            lib_span,
            None,
            None,
        );
        let method = defs.alloc(
            crate::table::DefKind::Method,
            sym("plus"),
            lib_span,
            lib_span,
            None,
            None,
        );
        let mut res = Resolution::default();
        res.extension_methods.insert(method);
        res.extension_block_of_method.insert(method, ext);
        res.exported.insert(ext);
        res.library_extensions.insert(ext);

        let node = NodeId(7);
        let uses = vec![(node, method)];
        let mut spans = HashMap::new();
        spans.insert(
            node,
            Span::new(SourceId(0), span::BytePos(3), span::BytePos(4)),
        );

        let handler = diag::Handler::new();
        check_extension_visibility(&graph, &defs, &res, &uses, &spans, &handler);
        assert_eq!(
            handler
                .diagnostics()
                .iter()
                .filter(|d| d.code == "E5004")
                .count(),
            1,
            "{:?}",
            handler.diagnostics()
        );
    }

    /// A user (non-library) inactive extension keeps the Phase 48 **E4806**.
    #[test]
    fn user_extension_inactive_keeps_e4806() {
        let mut graph = ModuleGraph::new();
        graph.alloc_module(ModulePath::new(vec![sym("main")]), SourceId(0));
        graph.alloc_module(ModulePath::new(vec![sym("owner")]), SourceId(1));
        graph.freeze();

        let owner_span = Span::new(SourceId(1), span::BytePos(0), span::BytePos(0));
        let mut defs = DefTable::default();
        let ext = defs.alloc(
            crate::table::DefKind::Extension,
            sym("CounterExt"),
            owner_span,
            owner_span,
            None,
            None,
        );
        let method = defs.alloc(
            crate::table::DefKind::Method,
            sym("bumped"),
            owner_span,
            owner_span,
            None,
            None,
        );
        let mut res = Resolution::default();
        res.extension_methods.insert(method);
        res.extension_block_of_method.insert(method, ext);
        res.exported.insert(ext);

        let node = NodeId(9);
        let uses = vec![(node, method)];
        let mut spans = HashMap::new();
        spans.insert(
            node,
            Span::new(SourceId(0), span::BytePos(3), span::BytePos(4)),
        );

        let handler = diag::Handler::new();
        check_extension_visibility(&graph, &defs, &res, &uses, &spans, &handler);
        assert_eq!(
            handler
                .diagnostics()
                .iter()
                .filter(|d| d.code == "E4806")
                .count(),
            1,
            "{:?}",
            handler.diagnostics()
        );
    }
}
