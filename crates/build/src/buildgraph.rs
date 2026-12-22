//! Phase 44 increment 3: the default `BuildGraph` for a package without
//! `build.tn` (design §25–§33, §79, §108).
//!
//! A package's declarative metadata is lowered to a frozen [`BuildGraph`]
//! deterministically from the [`PackageGraph`]: the default source root is
//! `src/` (design §26); a package with `src/main.tn` yields one `Executable`
//! target rooted at that file (design §27), and a package whose `.tn` sources
//! live under `src/` yields one `Library` target rooted at `src/`. A package
//! with neither is an **empty build** — no targets, no diagnostics — matching
//! the design's "no build required" posture. This is a data/analysis stage:
//! default and custom builds share one IR (design §79), and the graph is a
//! debug-only surface until codegen consumes it.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use diag::Diagnostic;
use span::Span;
use symbol::{sym, Symbol};

use crate::actions::{ActionConfig, ActionGraph, ActionId};
use crate::buildtn::{
    CLibraryKind, CPlan, CSourceEntry, C_EXCLUDE_UNKNOWN, C_PATH_MISSING, C_PATH_WRONG_KIND,
    INSTALL_OVERLAPS_SCOPE, ROOT_ESCAPES_PACKAGE,
};
use pkg::graph::{PackageData, PackageGraph, PackageId};

/// The conventional source root for a package without `build.tn` (design §26).
pub const DEFAULT_SOURCE_ROOT: &str = "src";

/// The conventional executable root for a package without `build.tn` (§27).
pub const DEFAULT_EXECUTABLE: &str = "src/main.tn";

/// Target identity inside one frozen build graph (design §33).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct TargetId(pub u32);

/// Product identity inside one frozen build graph (design §33).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct ProductId(pub u32);

/// Artifact identity inside one frozen build graph (design §33).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct ArtifactId(pub u32);

/// Namespace-root identity inside one frozen build graph (design §33).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct NamespaceRootId(pub u32);

/// Initial target kinds (design §34). The default convention synthesizes
/// `Executable` and `Library`; `Test` and `BuildTool` arrive with later
/// increments.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TargetKind {
    Executable,
    Library,
    Test,
}

/// Product kinds (design §38). `Namespace` and `NativeLink` arrive with later
/// increments; `GeneratedSource` is produced by a build action (design §66–§67,
/// Phase 44 §18).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ProductKind {
    Executable,
    Library,
    GeneratedSource,
}

/// Typed artifacts (design §39). `GeneratedSource` and `NamespaceRoot` arrive
/// with later increments.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ArtifactKind {
    Executable,
    Library,
}

/// One product of the frozen graph (design §38): the capability a target
/// exposes to other targets. A `GeneratedSource` product additionally records
/// the producing action, so [`crate::roots`] and the executor can key the
/// generation state by `(product, action)` (design §67.1).
#[derive(Clone, Debug)]
pub struct Product {
    pub id: ProductId,
    pub kind: ProductKind,
    pub target: TargetId,
    /// The action that produces a `GeneratedSource` product; `None` otherwise.
    pub produced_by: Option<ActionId>,
}

/// One typed artifact of the frozen graph (design §39). Phase 49A additionally
/// carries the compilation's [`pkg::native::NativeAbiKey`] as artifact metadata
/// (spec §5.3): every `extern(native)` provider and consumer records its
/// ABI-relevant projection, checked before execution. `None` means no key was
/// recorded, which is the absent-metadata case (**E4913**).
///
/// `native_provider` marks an artifact that a consumer **references** as an
/// `extern(native)` provider (spec §5.4 "consumer/provider pair"). Only marked
/// artifacts participate in the compatibility check, so an unrelated keyless
/// artifact is never reported as E4913.
#[derive(Clone, Debug)]
pub struct Artifact {
    pub id: ArtifactId,
    pub kind: ArtifactKind,
    pub target: TargetId,
    pub native_abi: Option<pkg::native::NativeAbiKey>,
    pub native_provider: bool,
}

/// One namespace root provider (design §50). `StandardLibrary` is the reserved
/// `std` root every normal target receives (design §51); `LocalSourceTree` and
/// `LocalSubtree` are the default/increment-4 aliases; `PackageProduct` and
/// `GeneratedSource` name a build product (a dependency target or a generated
/// source tree) and are finalized by the per-target
/// [`crate::roots`] table.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum NamespaceRootProvider {
    /// The reserved `std` root (design §51).
    StandardLibrary,
    /// A package's (own, or bound dependency's) source tree — the default
    /// `src/` root or a `dep.namespace()` binding.
    LocalSourceTree {
        package: PackageId,
        source_root: PathBuf,
    },
    /// A named subtree of a package's source tree (`namespace_path`).
    LocalSubtree {
        package: PackageId,
        source_root: PathBuf,
        relative: PathBuf,
    },
    /// A dependency target's product (design §53).
    PackageProduct(ProductId),
    /// A generated source product (design §66–§67).
    GeneratedSource(ProductId),
}

/// A custom target declared by `build.tn` (Phase 44 increment 4). It carries
/// only the builder's explicit wiring; the package's own source tree becomes an
/// implicit local-source-tree namespace root, exactly as for the default
/// convention.
#[derive(Clone, Debug)]
pub struct CustomTarget {
    pub name: String,
    pub kind: TargetKind,
    /// The `build.tn` call that declared the target, where a graph-time
    /// refusal (a missing test directory, §21 item 1) is reported.
    pub span: Span,
    /// `b.test_suite` (a directory read one level deep) rather than `b.test`
    /// (one module), §21 item 1.
    pub suite: bool,
    /// Package-relative root, either a single module or a source directory.
    pub root: PathBuf,
    pub namespace_roots: Vec<CustomNamespaceRoot>,
    /// The `b.c` declarations this target links, in `link_c_*` call order
    /// (§20.5 item 1). Indices into the owning package's `CPlan` list.
    pub link_libraries: Vec<usize>,
    /// `target.abi_baseline("path")` (Phase 44 §23): the package-relative baseline manifest of
    /// Phase 53 §2.29. Declared here, read by the build that compares.
    pub abi_baseline: Option<PathBuf>,
    /// `target.scope_path(name, relative)` (Phase 44 §26), in call order.
    pub scopes: Vec<CustomScope>,
    /// `target.install_dir(relative)` (Phase 44 §27) and the call that declared it.
    pub install: Option<(PathBuf, Span)>,
}

/// One `scope_path` declaration of a custom target (Phase 44 §26 item 1).
#[derive(Clone, Debug)]
pub struct CustomScope {
    pub name: String,
    /// Package-relative, already checked for lexical escapes by the evaluator.
    pub relative: PathBuf,
    /// The `build.tn` call, where a graph-time refusal is reported.
    pub span: Span,
}

/// One entry of a program's scope table (Phase 44 §26 item 5): a name and its package-relative
/// directory, `/`-separated. The implicit `project` scope (the package root) comes first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub name: String,
    pub path: String,
}

/// One `target.namespace(...)` / `target.namespace_path(...)` root.
#[derive(Clone, Debug)]
pub struct CustomNamespaceRoot {
    pub name: String,
    pub provider: CustomRootProvider,
}

/// A root declared by `build.tn`, before lowering resolves it to a concrete
/// graph provider. Generated roots name the `action`-th declared action of the
/// owning package; lowering turns that into a `GeneratedSource(ProductId)`
/// product so the action→product association is explicit (design §67).
#[derive(Clone, Debug)]
pub enum CustomRootProvider {
    Concrete(NamespaceRootProvider),
    Generated { package: PackageId, action: usize },
}

/// One namespace root of the frozen graph (design §33, §97).
#[derive(Clone, Debug)]
pub struct NamespaceRoot {
    pub id: NamespaceRootId,
    pub name: Symbol,
    pub target: TargetId,
    pub provider: NamespaceRootProvider,
}

/// One build target of the frozen graph (design §33–§34). `root` and the
/// namespace provider's `source_root` are portable paths relative to the
/// owning package root, so an inspection dump never embeds absolute paths.
#[derive(Clone, Debug)]
pub struct BuildTarget {
    pub id: TargetId,
    pub name: Symbol,
    pub kind: TargetKind,
    pub package: PackageId,
    pub root: PathBuf,
    pub product: ProductId,
    /// The C link inputs of §20.5 item 1, in declaration order.
    pub link_inputs: Vec<LinkInput>,
    /// The members of a `TargetKind::Test` target (§21 item 1), in the
    /// §20.2 item 3 order; empty for every other kind.
    pub members: Vec<PathBuf>,
    /// The declared baseline manifest of Phase 53 §2.29 (Phase 44 §23), package-relative.
    pub abi_baseline: Option<PathBuf>,
    /// The scope table of an executable or test target (Phase 44 §26): `project` first, then the
    /// declared scopes in call order; empty for a library.
    pub scopes: Vec<Scope>,
    /// The package-relative install directory of an executable (Phase 44 §27), `/`-separated.
    pub install: Option<String>,
}

/// One link input of a build target (Phase 44 §20.5 item 1): the entries
/// are kept in `link_c_*` call order, so the linker sees a deterministic
/// command line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkInput {
    /// A C archive, shared library or system library, by its index in
    /// [`BuildGraph::c_libraries`].
    CLibrary(usize),
}

/// A `b.c` artifact with its source list expanded at graph-freeze time
/// (Phase 44 §20.3): the evaluator recorded the declarations, this stage read
/// the package tree.
#[derive(Clone, Debug)]
pub struct CLibrary {
    pub package: PackageId,
    pub plan: CPlan,
    /// The expanded `.c` files, package-relative, in normalized path order.
    pub sources: Vec<PathBuf>,
    /// `b.c.executable` only: the TypedNative library target this host links
    /// (§20.5 item 4). Lowering resolves the plan's index, because only it
    /// allocates target ids.
    pub typednative: Option<TargetId>,
}

/// A directory a linked C library offers to `import c` (Phase 49 §7.9 item 1): one of its include
/// directories or the directory of one of its export headers, with the library it comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedHeaderRoot {
    pub library: String,
    pub dir: PathBuf,
}

/// The frozen default build graph: a deterministic lowering of a
/// [`PackageGraph`] that both default and custom builds share (design §79).
#[derive(Clone, Debug)]
pub struct BuildGraph {
    targets: Vec<BuildTarget>,
    /// Phase 44 §20.1: the `b.c` artifacts, with their expansion done (§20.3).
    c_libraries: Vec<CLibrary>,
    products: Vec<Product>,
    artifacts: Vec<Artifact>,
    namespace_roots: Vec<NamespaceRoot>,
    frozen: bool,
    /// Diagnostics produced while lowering the graph (CR-build-06). The graph
    /// itself is a data structure, so its failures travel with it instead of
    /// being dropped; the driver emits them before using the graph.
    diagnostics: Vec<Diagnostic>,
}

impl BuildGraph {
    /// Phase 44 §20.5 item 2: the C artifacts of the frozen graph, in
    /// declaration order (package order, then `b.c` order).
    pub fn c_libraries(&self) -> &[CLibrary] {
        &self.c_libraries
    }

    /// The header roots of the C libraries `target` links (`link_c_*`), in the order they were
    /// linked: for each library its include directories, then the directory of each export header
    /// (Phase 49 §7.9 item 1). Paths are absolute under the package that declared the library; a
    /// directory is listed once, at its first position.
    pub fn linked_header_roots(
        &self,
        target: TargetId,
        packages: &PackageGraph,
    ) -> Vec<LinkedHeaderRoot> {
        let Some(target) = self.target(target) else {
            return Vec::new();
        };
        let mut roots: Vec<LinkedHeaderRoot> = Vec::new();
        for input in &target.link_inputs {
            let LinkInput::CLibrary(index) = input;
            let Some(library) = self.c_libraries.get(*index) else {
                continue;
            };
            let package_root = &packages.get(library.package).root;
            let includes = library
                .plan
                .includes
                .iter()
                .map(|dir| package_root.join(dir));
            let header_dirs =
                library.plan.headers.iter().filter_map(|header| {
                    package_root.join(header).parent().map(|p| p.to_path_buf())
                });
            for dir in includes.chain(header_dirs) {
                if !roots.iter().any(|root| root.dir == dir) {
                    roots.push(LinkedHeaderRoot {
                        library: library.plan.name.clone(),
                        dir,
                    });
                }
            }
        }
        roots
    }

    /// The declared C libraries that export `header` (a package-relative path ends with it) but
    /// that `target` does not link (Phase 49 section 7.9 item 3): what the E4904 note names when
    /// a function imported through that header has no definition at link.
    pub fn unlinked_header_exporters(&self, target: TargetId, header: &str) -> Vec<String> {
        let Some(target) = self.target(target) else {
            return Vec::new();
        };
        let linked: Vec<usize> = target
            .link_inputs
            .iter()
            .map(|LinkInput::CLibrary(index)| *index)
            .collect();
        let mut names: Vec<String> = Vec::new();
        for (index, library) in self.c_libraries.iter().enumerate() {
            let exports = library
                .plan
                .headers
                .iter()
                .any(|path| path.ends_with(Path::new(header)));
            if exports && !linked.contains(&index) && !names.contains(&library.plan.name) {
                names.push(library.plan.name.clone());
            }
        }
        names
    }

    pub fn targets(&self) -> &[BuildTarget] {
        &self.targets
    }

    pub fn products(&self) -> &[Product] {
        &self.products
    }

    pub fn artifacts(&self) -> &[Artifact] {
        &self.artifacts
    }

    pub fn namespace_roots(&self) -> &[NamespaceRoot] {
        &self.namespace_roots
    }

    /// The diagnostics lowering produced (empty for a well-formed graph).
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// The product with `id`, if any (additive lookup for root finalization).
    pub fn product(&self, id: ProductId) -> Option<&Product> {
        self.products.get(id.0 as usize)
    }

    /// The target with `id`, if any (additive lookup for root finalization).
    pub fn target(&self, id: TargetId) -> Option<&BuildTarget> {
        self.targets.get(id.0 as usize)
    }

    /// Phase 49C: appends a `GeneratedSource(ProductId)` product produced by
    /// `action` and the namespace root that binds `name` to it, returning the
    /// product id. The restricted pre-discovery generation stage calls this for
    /// each integrated C import, so the generated namespace flows through the
    /// same Phase 44 provider/validity machinery as any other generated root.
    ///
    /// This is the **one restricted exception** to "a frozen graph is not
    /// mutated": spec §7.4 authorizes the `import c` provider — and only it —
    /// to add roots before `ModuleGraph` freeze. `is_frozen()` stays `true`
    /// while this appends, so the marker records the exception.
    // SPEC-GAP: phase-49 §7.4 / P49-16 — restricted pre-discovery provider
    // mutates a frozen build graph by design.
    pub fn add_generated_root(
        &mut self,
        target: TargetId,
        name: Symbol,
        action: ActionId,
    ) -> ProductId {
        let product = ProductId(self.products.len() as u32);
        self.products.push(Product {
            id: product,
            kind: ProductKind::GeneratedSource,
            target,
            produced_by: Some(action),
        });
        let root = NamespaceRootId(self.namespace_roots.len() as u32);
        self.namespace_roots.push(NamespaceRoot {
            id: root,
            name,
            target,
            provider: NamespaceRootProvider::GeneratedSource(product),
        });
        product
    }

    /// The absolute source directory of `target`: its owning package root joined
    /// with the target's source root (`src/main.tn` -> `<pkg>/src`, `src` ->
    /// `<pkg>/src`). Used by the Phase 43 root-table bridge, which must not
    /// know how a target root maps to a directory.
    pub fn target_source_dir(&self, packages: &PackageGraph, target: TargetId) -> Option<PathBuf> {
        let target = self.target(target)?;
        let package = packages.get(target.package);
        Some(package.root.join(source_root_of(&target.root)))
    }

    pub fn is_frozen(&self) -> bool {
        self.frozen
    }

    /// Phase 49A §5.3: records the compilation's `NativeAbiKey` in every
    /// artifact's metadata. The build graph is target-agnostic at lowering
    /// time, so the driver stamps the key once the target configuration is
    /// known; a provider artifact's own metadata (when a real separately
    /// compiled provider exists) is never overwritten because it is already
    /// present.
    pub fn stamp_native_abi(&mut self, key: &pkg::native::NativeAbiKey) {
        for artifact in &mut self.artifacts {
            if artifact.native_abi.is_none() {
                artifact.native_abi = Some(key.clone());
            }
        }
    }

    /// Records (or clears) one artifact's `NativeAbiKey` metadata. A real
    /// separately compiled provider would populate this from its own artifact
    /// metadata before the Phase 49A compatibility check runs.
    pub fn set_artifact_native_abi(
        &mut self,
        id: ArtifactId,
        key: Option<pkg::native::NativeAbiKey>,
    ) {
        if let Some(artifact) = self.artifacts.iter_mut().find(|a| a.id == id) {
            artifact.native_abi = key;
        }
    }

    /// The artifact with `id`, if any.
    pub fn artifact(&self, id: ArtifactId) -> Option<&Artifact> {
        self.artifacts.iter().find(|a| a.id == id)
    }

    /// Phase 49A §5.4: marks `id` as an `extern(native)` provider **referenced**
    /// by a consumer, so the compatibility check visits it. Unmarked artifacts
    /// are unrelated and never checked.
    pub fn mark_native_provider(&mut self, id: ArtifactId) {
        if let Some(artifact) = self.artifacts.iter_mut().find(|a| a.id == id) {
            artifact.native_provider = true;
        }
    }

    /// The referenced `extern(native)` provider artifacts, in allocation order.
    pub fn native_provider_ids(&self) -> Vec<ArtifactId> {
        self.artifacts
            .iter()
            .filter(|a| a.native_provider)
            .map(|a| a.id)
            .collect()
    }

    /// Renders the deterministic inspection dump (design §107:
    /// "build graph inspection is deterministic"). Targets, products,
    /// artifacts, and namespace roots are written in allocation order, which
    /// follows package order, so identical inputs render byte-identically.
    pub fn dump(&self, packages: &PackageGraph) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "build-graph targets={} products={} artifacts={} namespace-roots={}",
            self.targets.len(),
            self.products.len(),
            self.artifacts.len(),
            self.namespace_roots.len()
        );
        for target in &self.targets {
            let owner = packages.get(target.package);
            let _ = write!(
                out,
                "target {} kind={} name={} package={} root={} product={}",
                target.id.0,
                target_kind(target.kind),
                target.name,
                owner.display_name(),
                portable(&target.root),
                target.product.0
            );
            // §20.5 item 1: the link inputs are part of the frozen graph, so the
            // inspection dump shows them. A target without C libraries keeps the
            // exact line it had.
            if !target.link_inputs.is_empty() {
                let links = target
                    .link_inputs
                    .iter()
                    .map(|input| match input {
                        LinkInput::CLibrary(index) => self
                            .c_libraries
                            .get(*index)
                            .map(|library| library.plan.name.clone())
                            .unwrap_or_else(|| format!("<c-library {index}>")),
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                let _ = write!(out, " links={links}");
            }
            // Phase 44 §23: a declared ABI baseline is part of the frozen graph.
            if let Some(baseline) = &target.abi_baseline {
                let _ = write!(out, " abi-baseline={}", portable(baseline));
            }
            // Phase 44 §26 item 5: the declared scopes are part of the frozen graph. A target that
            // declares none keeps the exact line it had (the implicit `project` is not printed).
            if target.scopes.len() > 1 {
                let scopes = target
                    .scopes
                    .iter()
                    .skip(1)
                    .map(|scope| format!("{}:{}", scope.name, scope.path))
                    .collect::<Vec<_>>()
                    .join(",");
                let _ = write!(out, " scopes={scopes}");
            }
            // Phase 44 §27 item 4: a declared install directory is part of the frozen graph.
            if let Some(install) = &target.install {
                let _ = write!(out, " install={install}");
            }
            // §21 item 1: a suite's member list is part of the frozen graph, so
            // the inspection dump lists it in the §20.2 item 3 order. A target
            // without members keeps the exact line it had.
            if !target.members.is_empty() {
                let members = target
                    .members
                    .iter()
                    .map(|member| portable(member))
                    .collect::<Vec<_>>()
                    .join(",");
                let _ = write!(out, " members={members}");
            }
            let _ = writeln!(out);
        }
        for product in &self.products {
            let _ = writeln!(
                out,
                "product {} kind={} target={}",
                product.id.0,
                product_kind(product.kind),
                product.target.0
            );
        }
        for artifact in &self.artifacts {
            let _ = writeln!(
                out,
                "artifact {} kind={} target={}",
                artifact.id.0,
                artifact_kind(artifact.kind),
                artifact.target.0
            );
        }
        for (index, library) in self.c_libraries.iter().enumerate() {
            let sources = if library.sources.is_empty() {
                "-".to_string()
            } else {
                library
                    .sources
                    .iter()
                    .map(|source| portable(source))
                    .collect::<Vec<_>>()
                    .join(",")
            };
            let _ = write!(
                out,
                "c-library {} kind={} name={} package={} sources={}",
                index,
                library.plan.kind.as_str(),
                library.plan.name,
                packages.get(library.package).display_name(),
                sources
            );
            if let Some(target) = library.typednative {
                let _ = write!(out, " typednative={}", target.0);
            }
            let _ = writeln!(out);
        }
        for root in &self.namespace_roots {
            match &root.provider {
                NamespaceRootProvider::StandardLibrary => {
                    let _ = writeln!(
                        out,
                        "namespace-root {} name={} target={} provider=standard-library",
                        root.id.0, root.name, root.target.0
                    );
                }
                NamespaceRootProvider::LocalSourceTree {
                    package,
                    source_root,
                } => {
                    let owner = packages.get(*package);
                    let _ = writeln!(
                        out,
                        "namespace-root {} name={} target={} provider=local-source-tree package={} source-root={}",
                        root.id.0,
                        root.name,
                        root.target.0,
                        owner.display_name(),
                        portable(source_root)
                    );
                }
                NamespaceRootProvider::LocalSubtree {
                    package,
                    source_root,
                    relative,
                } => {
                    let owner = packages.get(*package);
                    let _ = writeln!(
                        out,
                        "namespace-root {} name={} target={} provider=local-subtree package={} source-root={} relative={}",
                        root.id.0,
                        root.name,
                        root.target.0,
                        owner.display_name(),
                        portable(source_root),
                        portable(relative)
                    );
                }
                NamespaceRootProvider::PackageProduct(product) => {
                    let _ = writeln!(
                        out,
                        "namespace-root {} name={} target={} provider=package-product product={}",
                        root.id.0, root.name, root.target.0, product.0
                    );
                }
                NamespaceRootProvider::GeneratedSource(product) => {
                    let _ = writeln!(
                        out,
                        "namespace-root {} name={} target={} provider=generated-source product={}",
                        root.id.0, root.name, root.target.0, product.0
                    );
                }
            }
        }
        out
    }
}

/// Lowers a frozen [`PackageGraph`] to the default [`BuildGraph`]. Deterministic
/// for identical inputs: packages are visited in graph order and each package
/// contributes at most one target. Kept for callers that have no action graph;
/// generated roots cannot appear on this path.
pub fn lower(packages: &PackageGraph) -> BuildGraph {
    let empty =
        crate::actions::build(packages, &HashMap::new(), &ActionConfig::default(), false).graph;
    lower_with(packages, &HashMap::new(), &empty)
}

/// The C-free entry: a caller with no `b.c` declarations (a test, or a
/// compilation without `build.tn`) passes no C map.
pub fn lower_with(
    packages: &PackageGraph,
    custom: &HashMap<PackageId, Vec<CustomTarget>>,
    actions: &ActionGraph,
) -> BuildGraph {
    lower_all(packages, custom, actions, &[])
}

/// Lowers a frozen [`PackageGraph`] to one [`BuildGraph`] (design §79). A
/// package with a custom [`CustomTarget`] set from `build.tn` contributes those
/// targets; every other package keeps the default `src/`/`src/main.tn`
/// convention. A `Generated` custom root allocates a `GeneratedSource` product
/// produced by the named action of `actions` (design §67). Packages are visited
/// in graph order, so identity allocation is deterministic for identical
/// inputs.
/// The C-aware entry: `c_libraries` carries every package's `b.c`
/// declarations, which this stage expands against the package tree (§20.3).
pub fn lower_all(
    packages: &PackageGraph,
    custom: &HashMap<PackageId, Vec<CustomTarget>>,
    actions: &ActionGraph,
    c_libraries: &[CLibrary],
) -> BuildGraph {
    lower_all_with_fs(packages, custom, actions, c_libraries, &pkg::fs::Host)
}

/// Lower targets with source inspection confined to the supplied input tree.
pub fn lower_all_with_fs(
    packages: &PackageGraph,
    custom: &HashMap<PackageId, Vec<CustomTarget>>,
    actions: &ActionGraph,
    c_libraries: &[CLibrary],
    fs: &dyn pkg::fs::FileSystem,
) -> BuildGraph {
    let mut builder = Builder::new(actions, fs);
    for package in packages.iter() {
        // The package's C artifacts were expanded before the action graph froze
        // (§20.3/§20.4); lowering only resolves their TypedNative link
        // against the target ids this package allocates below.
        let c_base = builder.c_libraries.len();
        let target_base = builder.targets.len();
        for library in c_libraries
            .iter()
            .filter(|library| library.package == package.id)
        {
            let mut library = library.clone();
            library.typednative = library
                .plan
                .typednative
                .map(|target| TargetId((target_base + target) as u32));
            builder.c_libraries.push(library);
        }
        match custom.get(&package.id) {
            Some(targets) => {
                for target in targets {
                    builder.custom(package, target, c_base, target_base);
                }
            }
            None => builder.convention(package),
        }
    }
    builder.finish()
}

/// The parts of a lowered target that are not its identity: the explicit
/// namespace roots, the §20.5 link inputs and the §21 member list.
struct TargetParts {
    roots: Vec<CustomNamespaceRoot>,
    link_inputs: Vec<LinkInput>,
    members: Vec<PathBuf>,
    abi_baseline: Option<PathBuf>,
    scopes: Vec<Scope>,
    install: Option<String>,
}

struct Builder<'a> {
    actions: &'a ActionGraph,
    fs: &'a dyn pkg::fs::FileSystem,
    targets: Vec<BuildTarget>,
    products: Vec<Product>,
    artifacts: Vec<Artifact>,
    namespace_roots: Vec<NamespaceRoot>,
    c_libraries: Vec<CLibrary>,
    diagnostics: Vec<Diagnostic>,
}

impl<'a> Builder<'a> {
    fn new(actions: &'a ActionGraph, fs: &'a dyn pkg::fs::FileSystem) -> Builder<'a> {
        Builder {
            actions,
            fs,
            targets: Vec::new(),
            products: Vec::new(),
            artifacts: Vec::new(),
            namespace_roots: Vec::new(),
            c_libraries: Vec::new(),
            diagnostics: Vec::new(),
        }
    }

    /// The global [`ActionId`] of the `index`-th declared action of `package`.
    /// `actions::build` allocates ids in package order then declaration order,
    /// so filtering by package and taking `nth(index)` reproduces the mapping.
    fn action_id_for(&self, package: PackageId, index: usize) -> Option<ActionId> {
        self.actions
            .actions()
            .iter()
            .filter(|action| action.package == package)
            .nth(index)
            .map(|action| action.id)
    }

    fn convention(&mut self, package: &PackageData) {
        let source_root = package.root.join(DEFAULT_SOURCE_ROOT);
        let (kind, root) = if self
            .fs
            .is_regular_file(&package.root.join(DEFAULT_EXECUTABLE))
        {
            (TargetKind::Executable, PathBuf::from(DEFAULT_EXECUTABLE))
        } else if has_tn_source(&source_root, self.fs) {
            (TargetKind::Library, PathBuf::from(DEFAULT_SOURCE_ROOT))
        } else {
            return;
        };
        let roots = vec![CustomNamespaceRoot {
            name: package.metadata.name.to_string(),
            provider: CustomRootProvider::Concrete(NamespaceRootProvider::LocalSourceTree {
                package: package.id,
                source_root: PathBuf::from(DEFAULT_SOURCE_ROOT),
            }),
        }];
        self.push(
            package.metadata.name.clone(),
            package,
            kind,
            root,
            TargetParts {
                roots,
                link_inputs: Vec::new(),
                members: Vec::new(),
                abi_baseline: None,
                scopes: if kind == TargetKind::Executable {
                    vec![project_scope()]
                } else {
                    Vec::new()
                },
                install: None,
            },
        );
    }

    fn custom(
        &mut self,
        package: &PackageData,
        target: &CustomTarget,
        c_base: usize,
        target_base: usize,
    ) {
        let source_root = source_root_of(&target.root);
        // The package's own source tree stays available as an implicit root,
        // exactly as for the default convention; explicit `namespace` and
        // `namespace_path` roots follow in declaration order.
        let mut roots = vec![CustomNamespaceRoot {
            name: package.metadata.name.to_string(),
            provider: CustomRootProvider::Concrete(NamespaceRootProvider::LocalSourceTree {
                package: package.id,
                source_root,
            }),
        }];
        roots.extend(target.namespace_roots.iter().cloned());
        let link_inputs = target
            .link_libraries
            .iter()
            .map(|library| LinkInput::CLibrary(c_base + library))
            .collect();
        // §21 item 1: a test target's members are expanded here, in the stage
        // that freezes the graph (§20.3); a bad declaration is reported and
        // the target is not lowered, exactly as a C path is handled.
        let members = if target.kind == TargetKind::Test {
            match test_members_with_fs(package, target, self.fs) {
                Ok(members) => members,
                Err(error) => {
                    self.diagnostics.push(test_path_diagnostic(target, error));
                    return;
                }
            }
        } else {
            Vec::new()
        };
        // Phase 44 §26 items 3-4: the scope table. `project` is implicit for an executable or a
        // test; each declared directory is checked here, where the graph freezes (§20.3).
        let mut scopes = Vec::new();
        if target.kind != TargetKind::Library {
            scopes.push(project_scope());
            for declared in &target.scopes {
                match check_scope(package, declared, self.fs) {
                    Ok(scope) => scopes.push(scope),
                    Err(diagnostic) => {
                        self.diagnostics.push(diagnostic);
                        return;
                    }
                }
            }
        }
        // Phase 44 §27 item 2: the install directory may not overlap a declared scope.
        let install = match &target.install {
            Some((relative, span)) => {
                if let Err(diagnostic) = check_install(&scopes, relative, *span) {
                    self.diagnostics.push(diagnostic);
                    return;
                }
                Some(portable(relative))
            }
            None => None,
        };
        self.push(
            sym(&target.name),
            package,
            target.kind,
            target.root.clone(),
            TargetParts {
                roots,
                link_inputs,
                members,
                abi_baseline: target.abi_baseline.clone(),
                scopes,
                install,
            },
        );
        // The target ids this package allocates are `target_base + n`, in
        // declaration order, which is how a C executable's TypedNative link was
        // resolved above.
        let _ = target_base;
    }

    fn push(
        &mut self,
        name: Symbol,
        package: &PackageData,
        kind: TargetKind,
        root: PathBuf,
        parts: TargetParts,
    ) {
        let target = TargetId(self.targets.len() as u32);
        let product = ProductId(self.products.len() as u32);
        let artifact = ArtifactId(self.artifacts.len() as u32);
        let (product_kind, artifact_kind) = match kind {
            TargetKind::Executable => (ProductKind::Executable, ArtifactKind::Executable),
            TargetKind::Library | TargetKind::Test => (ProductKind::Library, ArtifactKind::Library),
        };
        self.targets.push(BuildTarget {
            id: target,
            name,
            kind,
            package: package.id,
            root,
            product,
            link_inputs: parts.link_inputs,
            members: parts.members,
            abi_baseline: parts.abi_baseline,
            scopes: parts.scopes,
            install: parts.install,
        });
        self.products.push(Product {
            id: product,
            kind: product_kind,
            target,
            produced_by: None,
        });
        self.artifacts.push(Artifact {
            id: artifact,
            kind: artifact_kind,
            target,
            native_abi: None,
            native_provider: false,
        });
        for root_def in &parts.roots {
            let provider = match &root_def.provider {
                CustomRootProvider::Concrete(provider) => provider.clone(),
                CustomRootProvider::Generated { package, action } => {
                    // The declared action must exist: `buildtn` only produces a
                    // `Generated` root from a handle it just created. If it is
                    // absent (should not happen), the root is not bound to a
                    // phantom product *and* the inconsistency is reported
                    // (CR-build-06): a silent drop left a namespace root that
                    // never becomes visible with no diagnostic (ENG-2.8).
                    let Some(action_id) = self.action_id_for(*package, *action) else {
                        self.diagnostics.push(
                            Diagnostic::error(
                                crate::buildtn::INVALID_BUILD_TN,
                                format!(
                                    "generated namespace root `{}` names action {} of package `{}`, \
                                     which has no such action",
                                    root_def.name,
                                    action,
                                    package.0
                                ),
                            )
                            .with_note(Diagnostic::note(
                                "phase-44 §18: a generated root must name an action declared by \
                                 its owning package",
                            )),
                        );
                        continue;
                    };
                    // SPEC-GAP: phase-44 §18 rev 10 — the design corpus calls the
                    // generated product a `GeneratedNamespace` and the artifact a
                    // `GeneratedSource`; the frozen Phase 44 provider spelling is
                    // `NamespaceRootProvider::GeneratedSource(ProductId)`, so the
                    // product uses `ProductKind::GeneratedSource` to match the
                    // provider the spec actually freezes. (delivery report G11.)
                    let generated = ProductId(self.products.len() as u32);
                    self.products.push(Product {
                        id: generated,
                        kind: ProductKind::GeneratedSource,
                        target,
                        produced_by: Some(action_id),
                    });
                    NamespaceRootProvider::GeneratedSource(generated)
                }
            };
            let namespace_root = NamespaceRootId(self.namespace_roots.len() as u32);
            self.namespace_roots.push(NamespaceRoot {
                id: namespace_root,
                name: sym(&root_def.name),
                target,
                provider,
            });
        }
    }

    fn finish(self) -> BuildGraph {
        BuildGraph {
            targets: self.targets,
            products: self.products,
            artifacts: self.artifacts,
            namespace_roots: self.namespace_roots,
            c_libraries: self.c_libraries,
            frozen: true,
            diagnostics: self.diagnostics,
        }
    }
}

/// Phase 44 §20.2/§20.3: expands the recorded C declarations against the
/// package tree, in normalized path order, and reports a path that does not
/// exist (**E4435**), a file where a directory was declared (or a non-`.c`
/// source, **E4436**) and an `exclude_source` the expansion did not produce
/// (**W4435**).
///
/// This runs **before** the action graph freezes (§20.4 item 1): each expanded
/// source becomes a compile action, so the list has to exist first. The
/// evaluator still reads no file system; this stage does, once.
pub fn expand_c(
    packages: &PackageGraph,
    plans: &HashMap<PackageId, Vec<CPlan>>,
) -> (Vec<CLibrary>, Vec<Diagnostic>) {
    let mut libraries = Vec::new();
    let mut diagnostics = Vec::new();
    for package in packages.iter() {
        let Some(plans) = plans.get(&package.id) else {
            continue;
        };
        // Phase 44 §20.2 item 4: one place decides whether a declared path leaves the
        // package through a symbolic link, so every kind of path gets the same answer.
        let escapes = |diagnostics: &mut Vec<Diagnostic>, plan: &CPlan, path: &Path| {
            let Some(real) = escaped_target(&package.root, path) else {
                return false;
            };
            diagnostics.push(
                Diagnostic::error(
                    ROOT_ESCAPES_PACKAGE,
                    format!(
                        "`{}` resolves to `{}`, outside the package root; a symbolic link may not \
                     carry a `build.tn` path out of its package (Phase 44 §20.2 item 4)",
                        path.display(),
                        real.display()
                    ),
                )
                .with_primary(plan.span, "resolves outside the package"),
            );
            true
        };
        for plan in plans {
            let mut expanded: Vec<PathBuf> = Vec::new();
            for entry in &plan.sources {
                match entry {
                    CSourceEntry::File(path) => {
                        if escapes(&mut diagnostics, plan, path) {
                            continue;
                        }
                        let full = package.root.join(path);
                        if full.exists() && !full.is_file() {
                            diagnostics.push(
                                Diagnostic::error(
                                    C_PATH_WRONG_KIND,
                                    format!(
                                        "`{}` is a directory; `add_source_file` takes one `.c` \
                                         file",
                                        path.display()
                                    ),
                                )
                                .with_primary(plan.span, "not a file"),
                            );
                            continue;
                        }
                        if !full.is_file() {
                            diagnostics.push(
                                Diagnostic::error(
                                    C_PATH_MISSING,
                                    format!(
                                        "`{}` does not exist (declared by the C library `{}`)",
                                        path.display(),
                                        plan.name
                                    ),
                                )
                                .with_primary(plan.span, "missing source"),
                            );
                            continue;
                        }
                        if !is_c_file(path) {
                            diagnostics.push(
                                Diagnostic::error(
                                    C_PATH_WRONG_KIND,
                                    format!(
                                        "`{}` is not a `.c` file; a C source is spelled with the \
                                         `.c` extension",
                                        path.display()
                                    ),
                                )
                                .with_primary(plan.span, "not a C source"),
                            );
                            continue;
                        }
                        expanded.push(path.clone());
                    }
                    CSourceEntry::Directory(path) | CSourceEntry::Tree(path) => {
                        let recursive = matches!(entry, CSourceEntry::Tree(_));
                        if escapes(&mut diagnostics, plan, path) {
                            continue;
                        }
                        let full = package.root.join(path);
                        if !full.is_dir() {
                            let (code, message) = if full.exists() {
                                (C_PATH_WRONG_KIND, "is a file, not a directory")
                            } else {
                                (C_PATH_MISSING, "does not exist")
                            };
                            diagnostics.push(
                                Diagnostic::error(code, format!("`{}` {message}", path.display()))
                                    .with_primary(plan.span, "source directory"),
                            );
                            continue;
                        }
                        collect_c_files(&full, recursive, &mut expanded, &package.root);
                    }
                }
            }
            // §20.2 item 4: a file the walk found may itself be a symbolic link
            // out of the package; it is reported once and dropped from the list.
            expanded.retain(|source| !escapes(&mut diagnostics, plan, source));
            // §20.2 item 3: normalized path order, never the directory listing.
            expanded.sort_by_key(|left| normalized_key(left));
            expanded.dedup();
            for excluded in &plan.excluded {
                if !expanded.iter().any(|source| source == excluded) {
                    diagnostics.push(
                        Diagnostic::warning(
                            C_EXCLUDE_UNKNOWN,
                            format!(
                                "`{}` is not produced by the expansion of `{}`; `exclude_source` \
                                 only removes a file `add_source_*` found",
                                excluded.display(),
                                plan.name
                            ),
                        )
                        .with_primary(plan.span, "nothing to exclude"),
                    );
                }
            }
            // §20.2 item 5: an include directory that does not exist is E4435.
            for include in &plan.includes {
                if escapes(&mut diagnostics, plan, include) {
                    continue;
                }
                if !package.root.join(include).is_dir() {
                    diagnostics.push(
                        Diagnostic::error(
                            C_PATH_MISSING,
                            format!("include directory `{}` does not exist", include.display()),
                        )
                        .with_primary(plan.span, "missing include directory"),
                    );
                }
            }
            for header in &plan.headers {
                if escapes(&mut diagnostics, plan, header) {
                    continue;
                }
                if !package.root.join(header).is_file() {
                    diagnostics.push(
                        Diagnostic::error(
                            C_PATH_MISSING,
                            format!("exported header `{}` does not exist", header.display()),
                        )
                        .with_primary(plan.span, "missing header"),
                    );
                }
            }
            // A prebuilt library is a file the linker will open.
            if matches!(
                plan.kind,
                CLibraryKind::PrebuiltStatic | CLibraryKind::PrebuiltShared
            ) {
                if let Some(path) = &plan.prebuilt {
                    if escapes(&mut diagnostics, plan, path) {
                        continue;
                    }
                    if !package.root.join(path).is_file() {
                        diagnostics.push(
                            Diagnostic::error(
                                C_PATH_MISSING,
                                format!("prebuilt library `{}` does not exist", path.display()),
                            )
                            .with_primary(plan.span, "missing library"),
                        );
                    }
                }
            }
            libraries.push(CLibrary {
                package: package.id,
                plan: plan.clone(),
                sources: expanded,
                // Only lowering allocates target ids (see `lower_all`).
                typednative: None,
            });
        }
    }
    (libraries, diagnostics)
}

/// The source directory that owns a target root: `src/main.tn` -> `src`,
/// `src` -> `src`.
fn source_root_of(root: &Path) -> PathBuf {
    if root.extension().and_then(|extension| extension.to_str()) == Some("tn") {
        match root.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
            _ => PathBuf::from("."),
        }
    } else {
        root.to_path_buf()
    }
}

/// Whether `dir` contains at least one `.tn` file below it, skipping `target`
/// and `.git` directories and symlinks (the package-source selection rule).
fn has_tn_source(dir: &Path, fs: &dyn pkg::fs::FileSystem) -> bool {
    let Ok(entries) = fs.read_dir(dir) else {
        return false;
    };
    for entry in entries {
        if entry.is_symlink {
            continue;
        }
        let path = entry.path;
        if entry.is_dir {
            if matches!(
                path.file_name().and_then(|n| n.to_str()),
                Some("target" | ".git")
            ) {
                continue;
            }
            if has_tn_source(&path, fs) {
                return true;
            }
        } else if entry.is_file && path.extension().and_then(|e| e.to_str()) == Some("tn") {
            return true;
        }
    }
    false
}

fn target_kind(kind: TargetKind) -> &'static str {
    match kind {
        TargetKind::Executable => "executable",
        TargetKind::Library => "library",
        TargetKind::Test => "test",
    }
}

fn product_kind(kind: ProductKind) -> &'static str {
    match kind {
        ProductKind::Executable => "executable",
        ProductKind::Library => "library",
        ProductKind::GeneratedSource => "generated-source",
    }
}

fn artifact_kind(kind: ArtifactKind) -> &'static str {
    match kind {
        ArtifactKind::Executable => "executable",
        ArtifactKind::Library => "library",
    }
}

/// A `/`-separated relative path so dumps do not depend on the host separator.
fn portable(path: &Path) -> String {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// Phase 44 §20.2 item 4: the real location of `relative`, when it is **outside**
/// the package root. The lexer of `build.tn` already refuses a literal `..`
/// (E4414 at the evaluator), so what this catches is a symbolic link inside the
/// package that resolves outside it: without the check, `build.tn` could read
/// any file the process may read, and the build would stop being reproducible
/// from the package's own tree.
///
/// A path that does not exist is not an escape (that is E4435); a package root
/// that cannot be canonicalized is not reported here either.
pub fn escaped_target(root: &Path, relative: &Path) -> Option<PathBuf> {
    escaped_target_with_fs(root, relative, &pkg::fs::Host)
}

fn escaped_target_with_fs(
    root: &Path,
    relative: &Path,
    fs: &dyn pkg::fs::FileSystem,
) -> Option<PathBuf> {
    let real = fs.canonicalize(&root.join(relative)).ok()?;
    let root = fs.canonicalize(root).ok()?;
    if real.starts_with(&root) {
        None
    } else {
        Some(real)
    }
}

/// The implicit scope of every executable and test target (Phase 44 §26 item 4): the package root.
fn project_scope() -> Scope {
    Scope {
        name: "project".to_string(),
        path: ".".to_string(),
    }
}

/// Phase 44 §26 item 3: a declared scope directory must stay inside the package (E4414), exist
/// (E4435) and be a directory (E4436).
fn check_scope(
    package: &PackageData,
    declared: &CustomScope,
    fs: &dyn pkg::fs::FileSystem,
) -> Result<Scope, Diagnostic> {
    let shown = portable(&declared.relative);
    if escaped_target_with_fs(&package.root, &declared.relative, fs).is_some() {
        return Err(Diagnostic::error(
            ROOT_ESCAPES_PACKAGE,
            format!(
                "scope `{}` resolves outside the package; a scope path is package-relative \
                 (Phase 44 §26 item 3)",
                declared.name
            ),
        )
        .with_primary(declared.span, "resolves outside the package"));
    }
    let path = package.root.join(&declared.relative);
    if fs.is_file(&path) {
        return Err(Diagnostic::error(
            C_PATH_WRONG_KIND,
            format!(
                "scope `{}` names `{shown}`, which is a file; a scope is a directory \
                 (Phase 44 §26 item 3)",
                declared.name
            ),
        )
        .with_primary(declared.span, "a file, not a directory"));
    }
    if !fs.is_dir(&path) {
        return Err(Diagnostic::error(
            C_PATH_MISSING,
            format!(
                "scope `{}` names `{shown}`, which does not exist (Phase 44 §26 item 3)",
                declared.name
            ),
        )
        .with_primary(declared.span, "missing"));
    }
    Ok(Scope {
        name: declared.name.clone(),
        path: shown,
    })
}

/// Phase 44 §27 item 2: the install directory may not equal, contain or lie inside a declared
/// scope directory (E4442). `.` is the package root, so it overlaps every scope and is overlapped
/// by every install directory that is not itself a sibling-free path.
fn check_install(scopes: &[Scope], install: &Path, span: Span) -> Result<(), Diagnostic> {
    let normal = |text: &str| -> PathBuf {
        let mut out = PathBuf::new();
        for part in text.split('/') {
            if !part.is_empty() && part != "." {
                out.push(part);
            }
        }
        out
    };
    let install = normal(&portable(install));
    for scope in scopes.iter().skip(1) {
        let directory = normal(&scope.path);
        if install.starts_with(&directory) || directory.starts_with(&install) {
            return Err(Diagnostic::error(
                INSTALL_OVERLAPS_SCOPE,
                format!(
                    "the install directory `{}` overlaps the scope `{}` (`{}`); an install                      directory may not equal, contain or lie inside a scope directory                      (Phase 44 §27 item 2)",
                    portable(&install),
                    scope.name,
                    scope.path
                ),
            )
            .with_primary(span, "overlaps a scope directory"));
        }
    }
    Ok(())
}

/// Why a test target's declared path cannot be expanded.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TestPathError {
    /// The path does not exist.
    Missing,
    /// `b.test` named a directory, or `b.test_suite` a file.
    WrongKind,
    /// The path resolves outside the package.
    Escapes,
}

/// §21 item 1: the members of a test target, in the §20.2 item 3 order.
///
/// `b.test` names one module. `b.test_suite` names a directory that is read
/// **one level deep**: a nested directory is a package of its own (§21 item 2),
/// so it is never swept into the enclosing suite. A `.tn` file without a Phase 00
/// §5.4 directive header is skipped - membership is the header, and the
/// directory may hold a helper module that a member imports.
pub fn test_members(
    package: &PackageData,
    target: &CustomTarget,
) -> Result<Vec<PathBuf>, TestPathError> {
    test_members_with_fs(package, target, &pkg::fs::Host)
}

fn test_members_with_fs(
    package: &PackageData,
    target: &CustomTarget,
    fs: &dyn pkg::fs::FileSystem,
) -> Result<Vec<PathBuf>, TestPathError> {
    if escaped_target_with_fs(&package.root, &target.root, fs).is_some() {
        return Err(TestPathError::Escapes);
    }
    let path = package.root.join(&target.root);
    if target.suite {
        if fs.is_file(&path) {
            return Err(TestPathError::WrongKind);
        }
        if !fs.is_dir(&path) {
            return Err(TestPathError::Missing);
        }
        let entries = fs.read_dir(&path).map_err(|_| TestPathError::Missing)?;
        let mut members = Vec::new();
        for entry in entries {
            if !entry.is_file {
                continue;
            }
            let member = entry.path;
            if member.extension().and_then(|extension| extension.to_str()) != Some("tn") {
                continue;
            }
            let Ok(text) = fs.read_to_string(&member) else {
                continue;
            };
            if !has_directive_header(&text) {
                continue;
            }
            members.push(
                member
                    .strip_prefix(&package.root)
                    .map(Path::to_path_buf)
                    .unwrap_or(member),
            );
        }
        members.sort_by_key(|member| portable(member));
        return Ok(members);
    }
    if fs.is_dir(&path) {
        return Err(TestPathError::WrongKind);
    }
    if !fs.is_file(&path) {
        return Err(TestPathError::Missing);
    }
    if path.extension().and_then(|extension| extension.to_str()) != Some("tn") {
        return Err(TestPathError::WrongKind);
    }
    Ok(vec![target.root.clone()])
}

/// The diagnostic of a test target whose declared path cannot be expanded.
/// `tn test` reports the same line from package mode, so the two surfaces cannot
/// disagree about a `b.test`/`b.test_suite` mistake.
pub fn test_path_diagnostic(target: &CustomTarget, error: TestPathError) -> Diagnostic {
    match error {
        TestPathError::Escapes => Diagnostic::error(
            ROOT_ESCAPES_PACKAGE,
            format!(
                "test target `{}` resolves outside the package; a test path is package-relative \
                 (Phase 44 §20.2 item 5)",
                target.name
            ),
        )
        .with_primary(target.span, "resolves outside the package"),
        TestPathError::Missing => Diagnostic::error(
            C_PATH_MISSING,
            format!(
                "test target `{}` names `{}`, which does not exist (Phase 44 §21 item 1)",
                target.name,
                portable(&target.root)
            ),
        )
        .with_primary(target.span, "missing"),
        TestPathError::WrongKind => Diagnostic::error(
            C_PATH_WRONG_KIND,
            format!(
                "test target `{}` gave `{}` the wrong kind of path: `b.test` takes a `.tn` module \
                 and `b.test_suite` a directory (Phase 44 §21 item 1)",
                target.name,
                portable(&target.root)
            ),
        )
        .with_primary(target.span, "wrong kind of path"),
    }
}

/// Whether `text` begins with a Phase 00 §5.4 directive header: a
/// `//@ run-pass`, `//@ compile-fail` or `//@ runtime-fail` line in the leading
/// block of blank lines and comments, before the first line that is neither.
fn has_directive_header(text: &str) -> bool {
    let mut in_block = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if in_block {
            if trimmed.contains("*/") {
                in_block = false;
            }
            continue;
        }
        if trimmed.is_empty() {
            continue;
        }
        if let Some(comment) = trimmed.strip_prefix("//") {
            let directive = comment.strip_prefix('@').map(str::trim).unwrap_or("");
            if matches!(directive, "run-pass" | "compile-fail" | "runtime-fail") {
                return true;
            }
            continue;
        }
        if trimmed.starts_with("/*") {
            if !trimmed.contains("*/") {
                in_block = true;
            }
            continue;
        }
        return false;
    }
    false
}

/// Whether a path names a `.c` source (Phase 44 §20.2 item 2: only `.c` is a
/// C source; headers and everything else are ignored).
fn is_c_file(path: &Path) -> bool {
    path.extension().and_then(|extension| extension.to_str()) == Some("c")
}

/// Collects the `.c` files of `directory`, recursively when `recursive`, as
/// package-relative paths. `target/` and `.tn-generated/` are never expanded
/// (§20.2 item 4).
fn collect_c_files(directory: &Path, recursive: bool, out: &mut Vec<PathBuf>, root: &Path) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name == "target" || name == ".tn-generated" {
            continue;
        }
        if path.is_dir() {
            if recursive {
                collect_c_files(&path, true, out, root);
            }
            continue;
        }
        if is_c_file(&path) {
            if let Ok(relative) = path.strip_prefix(root) {
                out.push(relative.to_path_buf());
            }
        }
    }
}

/// The comparison key of §20.2 item 3: the normalized path, byte by byte,
/// case-insensitively (a case-insensitive file system may return either case).
fn normalized_key(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/").to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use span::SourceMap;
    use std::fs;

    const MANIFEST: &str = r#"{ "name": "app", "version": "0.1.0" }"#;
    const LIB_MANIFEST: &str = r#"{ "name": "lib", "version": "0.1.0" }"#;

    fn tree(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("target")
            .join("tn_tests")
            .join("phase44_buildgraph")
            .join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for (relative, text) in files {
            let path = dir.join(relative);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(&path, text).unwrap();
        }
        dir
    }

    fn lower_tree(name: &str, files: &[(&str, &str)]) -> (BuildGraph, PackageGraph) {
        let dir = tree(name, files);
        let root_file = dir.join("app").join("main.tn");
        let mut sm = SourceMap::new();
        let resolution = pkg::resolve(&mut sm, &root_file.to_string_lossy(), false);
        assert!(
            resolution.diagnostics.is_empty(),
            "{:?}",
            resolution.diagnostics
        );
        (lower(&resolution.graph), resolution.graph)
    }

    #[test]
    fn src_main_is_a_default_executable() {
        let (graph, _) = lower_tree(
            "executable",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
            ],
        );
        assert!(graph.is_frozen());
        assert_eq!(graph.targets().len(), 1);
        let target = &graph.targets()[0];
        assert_eq!(target.kind, TargetKind::Executable);
        assert_eq!(target.root, PathBuf::from("src/main.tn"));
        assert_eq!(graph.products()[0].kind, ProductKind::Executable);
        assert_eq!(graph.artifacts()[0].kind, ArtifactKind::Executable);
        assert_eq!(graph.namespace_roots()[0].target, target.id);
    }

    #[test]
    fn src_modules_are_a_default_library() {
        let (graph, _) = lower_tree(
            "library",
            &[
                ("app/package.tn.json", MANIFEST),
                (
                    "app/src/value.tn",
                    "export function value(): i32 { return 1; }\n",
                ),
            ],
        );
        assert_eq!(graph.targets().len(), 1);
        let target = &graph.targets()[0];
        assert_eq!(target.kind, TargetKind::Library);
        assert_eq!(target.root, PathBuf::from("src"));
        assert_eq!(graph.products()[0].kind, ProductKind::Library);
        assert_eq!(graph.artifacts()[0].kind, ArtifactKind::Library);
        match &graph.namespace_roots()[0].provider {
            NamespaceRootProvider::LocalSourceTree { source_root, .. } => {
                assert_eq!(source_root, &PathBuf::from("src"));
            }
            other => panic!("expected local-source-tree, got {other:?}"),
        }
    }

    #[test]
    fn src_main_takes_precedence_over_library_modules() {
        let (graph, _) = lower_tree(
            "executable_with_modules",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                (
                    "app/src/value.tn",
                    "export function value(): i32 { return 1; }\n",
                ),
            ],
        );
        assert_eq!(graph.targets().len(), 1);
        assert_eq!(graph.targets()[0].kind, TargetKind::Executable);
        assert_eq!(graph.targets()[0].root, PathBuf::from("src/main.tn"));
    }

    #[test]
    fn package_without_src_is_an_empty_build() {
        let (graph, _) = lower_tree("empty", &[("app/package.tn.json", MANIFEST)]);
        assert!(graph.is_frozen());
        assert!(graph.targets().is_empty());
        assert!(graph.products().is_empty());
        assert!(graph.artifacts().is_empty());
        assert!(graph.namespace_roots().is_empty());
    }

    #[test]
    fn every_package_lowers_in_package_order() {
        let (graph, packages) = lower_tree(
            "chain",
            &[
                (
                    "app/package.tn.json",
                    r#"{ "name": "app", "version": "0.1.0",
                        "dependencies": { "lib": { "path": "../lib" } } }"#,
                ),
                ("app/src/main.tn", "function main(): void {}\n"),
                ("lib/package.tn.json", LIB_MANIFEST),
                (
                    "lib/src/lib.tn",
                    "export function value(): i32 { return 1; }\n",
                ),
            ],
        );
        assert_eq!(packages.len(), 2);
        assert_eq!(graph.targets().len(), 2);
        assert_eq!(graph.targets()[0].kind, TargetKind::Executable);
        assert_eq!(graph.targets()[1].kind, TargetKind::Library);
        assert_eq!(graph.targets()[1].package, pkg::graph::PackageId(1));
    }

    #[test]
    fn kind_names_are_stable() {
        assert_eq!(target_kind(TargetKind::Executable), "executable");
        assert_eq!(target_kind(TargetKind::Library), "library");
        assert_eq!(target_kind(TargetKind::Test), "test");
        assert_eq!(product_kind(ProductKind::Executable), "executable");
        assert_eq!(product_kind(ProductKind::Library), "library");
        assert_eq!(
            product_kind(ProductKind::GeneratedSource),
            "generated-source"
        );
        assert_eq!(artifact_kind(ArtifactKind::Executable), "executable");
        assert_eq!(artifact_kind(ArtifactKind::Library), "library");
    }

    #[test]
    fn a_path_through_the_parent_escapes_the_package() {
        // \u00a720.2 item 4 without a symbolic link: the check is canonicalize plus a
        // prefix comparison, so a `..` that reaches a real file outside the root
        // is rejected the same way a link would be.
        let root = tree(
            "c_escape_probe",
            &[("c/in.c", "int in(void) { return 1; }\n")],
        );
        assert_eq!(escaped_target(&root, Path::new("c/in.c")), None);
        // A path that does not exist is E4435's business, not an escape.
        assert_eq!(escaped_target(&root, Path::new("../missing.c")), None);
        let outside = root
            .parent()
            .expect("parent")
            .join("c_escape_probe_sibling.c");
        std::fs::write(&outside, "int out(void) { return 0; }\n").expect("write sibling");
        assert!(
            escaped_target(&root, Path::new("../c_escape_probe_sibling.c")).is_some(),
            "a path through the parent must resolve outside the package"
        );
        let _ = std::fs::remove_file(&outside);
    }

    #[test]
    fn dump_is_deterministic_for_identical_inputs() {
        let files = [
            (
                "app/package.tn.json",
                r#"{ "name": "app", "version": "0.1.0",
                    "dependencies": { "lib": { "path": "../lib" } } }"#,
            ),
            ("app/src/main.tn", "function main(): void {}\n"),
            ("lib/package.tn.json", LIB_MANIFEST),
            (
                "lib/src/lib.tn",
                "export function value(): i32 { return 1; }\n",
            ),
        ];
        let (graph, packages) = lower_tree("dump_a", &files);
        let again = lower(&packages);
        let first = graph.dump(&packages);
        assert_eq!(first, graph.dump(&packages));
        assert_eq!(first, again.dump(&packages));
        assert!(first.contains("build-graph targets=2 products=2 artifacts=2 namespace-roots=2"));
        assert!(first.contains("kind=executable name=app package=app@0.1.0 root=src/main.tn"));
        assert!(first.contains("kind=library name=lib package=lib@0.1.0 root=src"));
    }

    /// Phase 49A §5.3/§5.4: artifact metadata starts absent and is stamped by
    /// the driver once the target configuration is known.
    #[test]
    fn native_abi_metadata_is_absent_until_stamped() {
        let (mut graph, _) = lower_tree(
            "native_abi_meta",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
            ],
        );
        assert!(graph.artifacts()[0].native_abi.is_none());
        let key = pkg::native::NativeAbiKey::v1(pkg::native::TargetAbi::WindowsMsvc, &[]);
        graph.stamp_native_abi(&key);
        assert_eq!(graph.artifacts()[0].native_abi.as_ref(), Some(&key));
    }

    /// Phase 49A §5.4: the compatibility check hard-rejects absent metadata
    /// (E4913) and a mismatched key (E4914) for a **referenced** provider, and
    /// ignores an unrelated keyless artifact.
    #[test]
    fn native_abi_link_check_rejects_absent_and_mismatched() {
        let (mut graph, _) = lower_tree(
            "native_abi_check",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
            ],
        );
        let key = pkg::native::NativeAbiKey::v1(pkg::native::TargetAbi::WindowsMsvc, &[]);
        let id = graph.artifacts()[0].id;
        let codes = |graph: &BuildGraph| {
            crate::native::check_links(graph, &key)
                .into_iter()
                .map(|d| d.code)
                .collect::<Vec<_>>()
        };

        // An unmarked artifact is unrelated: never reported (issue 2).
        assert!(codes(&graph).is_empty());

        // A referenced provider with absent metadata: E4913.
        graph.mark_native_provider(id);
        assert_eq!(codes(&graph), vec!["E4913".to_string()]);

        // Matching metadata: accepted.
        graph.set_artifact_native_abi(id, Some(key.clone()));
        assert!(crate::native::check_links(&graph, &key).is_empty());

        // Mismatched epoch: E4914.
        let mismatched = pkg::native::NativeAbiKey::new(
            pkg::native::TargetAbi::WindowsMsvc,
            pkg::native::NATIVE_ABI_EPOCH_V1 + 1,
            &[],
        );
        graph.set_artifact_native_abi(id, Some(mismatched));
        let diagnostics = crate::native::check_links(&graph, &key);
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, "E4914");
        assert!(
            diagnostics[0].message.contains("epoch"),
            "{:?}",
            diagnostics[0]
        );
    }
    /// CR-build-06: a generated namespace root naming an action the package
    /// does not have is reported (E4432) instead of being dropped silently.
    #[test]
    fn a_generated_root_naming_an_absent_action_is_e4432() {
        let dir = tree(
            "generated_missing_action",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
            ],
        );
        let root_file = dir.join("app").join("main.tn");
        let mut sm = SourceMap::new();
        let resolution = pkg::resolve(&mut sm, &root_file.to_string_lossy(), false);
        assert!(
            resolution.diagnostics.is_empty(),
            "{:?}",
            resolution.diagnostics
        );
        let packages = resolution.graph;
        let mut custom = HashMap::new();
        custom.insert(
            packages.root(),
            vec![CustomTarget {
                name: "app".to_string(),
                kind: TargetKind::Executable,
                span: span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0)),
                suite: false,
                root: PathBuf::from("src/main.tn"),
                namespace_roots: vec![CustomNamespaceRoot {
                    name: "gen".to_string(),
                    provider: CustomRootProvider::Generated {
                        package: packages.root(),
                        action: 0,
                    },
                }],
                link_libraries: Vec::new(),
                abi_baseline: None,
                scopes: Vec::new(),
                install: None,
            }],
        );
        let empty_actions =
            crate::actions::build(&packages, &HashMap::new(), &ActionConfig::default(), false)
                .graph;
        let graph = lower_with(&packages, &custom, &empty_actions);

        assert!(
            graph
                .diagnostics()
                .iter()
                .any(|diagnostic| diagnostic.code == "E4432"),
            "{:?}",
            graph.diagnostics()
        );
        assert!(
            !graph
                .namespace_roots()
                .iter()
                .any(|root| root.name.as_ref() == "gen"),
            "the dangling root must not be bound"
        );
    }

    /// CR-build-07: a product whose target is absent from the frozen graph is
    /// `Missing` **and** E4414, as phase-44 §18 specifies.
    #[test]
    fn a_product_pointing_at_a_missing_target_is_e4414() {
        let (default_graph, packages) = lower_tree(
            "dangling_product_target",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
            ],
        );
        let target = default_graph.targets()[0].clone();
        let graph = BuildGraph {
            targets: vec![target.clone()],
            c_libraries: Vec::new(),
            products: vec![Product {
                id: ProductId(0),
                kind: ProductKind::Library,
                target: TargetId(99),
                produced_by: None,
            }],
            artifacts: Vec::new(),
            namespace_roots: vec![NamespaceRoot {
                id: NamespaceRootId(0),
                name: sym("gen"),
                target: target.id,
                provider: NamespaceRootProvider::PackageProduct(ProductId(0)),
            }],
            frozen: true,
            diagnostics: Vec::new(),
        };
        let actions =
            crate::actions::build(&packages, &HashMap::new(), &ActionConfig::default(), false)
                .graph;
        let generations = crate::state::GenerationState::new();
        let built = crate::roots::build(&packages, &graph, &actions, &generations);

        assert!(
            built
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E4414"),
            "{:?}",
            built.diagnostics
        );
    }
}
