//! Phase 44 increment 6: the per-target `NamespaceRootTable` (design §49–§51,
//! §67.1, §68).
//!
//! A [`BuildGraph`]'s namespace roots are a flat, per-target list. This module
//! finalizes them into the per-target `NamespaceRootTable` that Phase 43 module
//! discovery will consume: every normal target receives the reserved `std` root
//! (design §51), explicit roots are bound by first import segment, and a
//! `GeneratedSource` root is visible only while its producing action's key is
//! current in the [`GenerationState`] (design §67.1). Finalization is
//! deterministic, runs
//! after the [`BuildGraph`] freezes and before module discovery (design §68),
//! and never executes an action (design §44, §90).
//!
//! There is no action execution here: recorded generation outcomes arrive
//! through [`GenerationState`]. The executor records `(product, action, key)`
//! after a successful run or cache hit; a generated root is valid iff the
//! producing action is still present and its key matches the recorded one. The
//! driver also consumes the table's visible bindings for Phase 43 discovery
//! ([`NamespaceRootTable::source_directories`], rev 11).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use diag::Diagnostic;
use symbol::{sym, Symbol};

use crate::actions::ActionGraph;
use crate::buildgraph::{
    BuildGraph, BuildTarget, NamespaceRoot, NamespaceRootId, NamespaceRootProvider, ProductId,
    TargetId,
};
use crate::state::{action_identity, action_state_key, product_state_key, GenerationState};
use pkg::graph::{PackageGraph, PackageId};
use pkg::manifest::DependencyClass;

/// Two non-generated roots claim the same first import segment on one target.
pub const NAMESPACE_ROOT_COLLISION: &str = "E4413";
/// A root's provider references a package/product its target does not own or
/// depend on (or a product absent from the frozen graph).
pub const ROOT_ESCAPES_PACKAGE: &str = "E4414";
/// A custom root claims the reserved `std` root (design §51).
pub const RESERVED_STD_ROOT: &str = "E4420";
/// A generated namespace root collides with another root on the same target.
pub const GENERATED_NAMESPACE_COLLISION: &str = "E4429";

/// Whether a root is visible to module resolution (design §67.1).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RootValidity {
    /// A normal root, or a generated root whose producer is current.
    Valid,
    /// No generation result is recorded (the producing action has not run).
    NotGenerated,
    /// A result exists but its action/key no longer matches the current graph.
    Stale,
    /// The provider names a package/product absent from the frozen graph.
    Missing,
}

impl RootValidity {
    fn name(self) -> &'static str {
        match self {
            RootValidity::Valid => "valid",
            RootValidity::NotGenerated => "not-generated",
            RootValidity::Stale => "stale",
            RootValidity::Missing => "missing",
        }
    }
}

/// One candidate binding of a logical root name on a target.
#[derive(Clone, Debug)]
pub struct NamespaceRootEntry {
    pub id: NamespaceRootId,
    pub name: Symbol,
    pub target: TargetId,
    pub provider: NamespaceRootProvider,
    pub validity: RootValidity,
}

impl NamespaceRootEntry {
    pub fn is_visible(&self) -> bool {
        self.validity == RootValidity::Valid
    }
}

/// The finalized roots of one target: `name -> root id`, sorted by name.
#[derive(Clone, Debug)]
pub struct TargetRootTable {
    pub target: TargetId,
    pub package: PackageId,
    pub roots: Vec<(Symbol, NamespaceRootId)>,
}

impl TargetRootTable {
    /// The root id bound to the first import segment `name`, if visible.
    pub fn get(&self, name: &str) -> Option<NamespaceRootId> {
        self.roots
            .iter()
            .find(|(root, _)| root.as_ref() == name)
            .map(|(_, id)| *id)
    }
}

/// The finalized per-target namespace-root tables (design §49). `entries`
/// retains every candidate (including non-visible generated roots) for the
/// inspection dump; `targets` holds the visible bindings Phase 43 discovery
/// consumes through [`NamespaceRootTable::source_directories`].
#[derive(Clone, Debug)]
pub struct NamespaceRootTable {
    entries: Vec<NamespaceRootEntry>,
    targets: Vec<TargetRootTable>,
    frozen: bool,
}

impl NamespaceRootTable {
    pub fn entries(&self) -> &[NamespaceRootEntry] {
        &self.entries
    }

    pub fn tables(&self) -> &[TargetRootTable] {
        &self.targets
    }

    pub fn table_for(&self, target: TargetId) -> Option<&TargetRootTable> {
        self.targets.iter().find(|table| table.target == target)
    }

    pub fn is_frozen(&self) -> bool {
        self.frozen
    }

    /// Whether `name` on `target` is bound by a `GeneratedSource` provider
    /// (Phase 49 §7.1). Phase 43 discovery uses this to decide whether a bare
    /// root alias may resolve `<alias>.tn` (generated) or stays a directory.
    pub fn is_generated_root(&self, target: TargetId, name: &str) -> bool {
        self.entries.iter().any(|entry| {
            entry.target == target
                && entry.name.as_ref() == name
                && matches!(entry.provider, NamespaceRootProvider::GeneratedSource(_))
        })
    }

    /// The visible roots of `target` that name a real source directory, as
    /// `(first import segment, absolute directory)` pairs in root-name order,
    /// for Phase 43 discovery to consume (phase-43 §13). The reserved `std` root
    /// is synthetic and excluded; a `PackageProduct` maps to the dependency
    /// target's source directory, and a valid `GeneratedSource` maps to the
    /// directory of its producing action's first declared output.
    pub fn source_directories(
        &self,
        packages: &PackageGraph,
        graph: &BuildGraph,
        actions: &ActionGraph,
        target: TargetId,
    ) -> Vec<(String, PathBuf)> {
        let Some(table) = self.table_for(target) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (name, id) in &table.roots {
            let Some(entry) = self
                .entries
                .iter()
                .find(|entry| entry.id == *id && entry.target == target)
            else {
                continue;
            };
            if let Some(dir) = provider_dir(packages, graph, actions, &entry.provider) {
                out.push((name.to_string(), dir));
            }
        }
        out
    }

    /// Renders the deterministic inspection dump. Targets and entries are
    /// written in allocation order and entries within a target in name order,
    /// so identical inputs render byte-identically.
    pub fn dump(&self, packages: &PackageGraph) -> String {
        let mut out = String::new();
        let visible = self
            .entries
            .iter()
            .filter(|entry| entry.is_visible())
            .count();
        let _ = writeln!(
            out,
            "namespace-root-table targets={} roots={} visible={}",
            self.targets.len(),
            self.entries.len(),
            visible
        );
        for table in &self.targets {
            let owner = packages.get(table.package);
            let names = table
                .roots
                .iter()
                .map(|(name, _)| name.to_string())
                .collect::<Vec<_>>()
                .join(",");
            let _ = writeln!(
                out,
                "target-roots target={} package={} roots={}",
                table.target.0,
                owner.display_name(),
                if names.is_empty() {
                    "-".to_string()
                } else {
                    names
                }
            );
        }
        for entry in &self.entries {
            let _ = writeln!(
                out,
                "root-binding {} target={} name={} {} validity={}",
                entry.id.0,
                entry.target.0,
                entry.name,
                provider_field(&entry.provider, packages),
                entry.validity.name()
            );
        }
        out
    }
}

/// The finalized table plus its diagnostics.
pub struct NamespaceRootBuild {
    pub table: NamespaceRootTable,
    pub diagnostics: Vec<Diagnostic>,
}

/// Finalizes the per-target namespace-root tables from a frozen [`BuildGraph`]
/// and [`ActionGraph`]. Diagnostics are deterministic and per target; the table
/// is frozen on construction even when diagnostics are reported.
pub fn build(
    packages: &PackageGraph,
    graph: &BuildGraph,
    actions: &ActionGraph,
    generations: &GenerationState,
) -> NamespaceRootBuild {
    let mut diagnostics = Vec::new();
    let mut entries = Vec::new();
    let mut targets = Vec::new();
    // The reserved `std` roots get ids after every declared root so table ids
    // stay globally unique and deterministic.
    let std_base = graph.namespace_roots().len() as u32;
    for (index, target) in graph.targets().iter().enumerate() {
        let mut target_entries = vec![NamespaceRootEntry {
            id: NamespaceRootId(std_base + index as u32),
            name: sym("std"),
            target: target.id,
            provider: NamespaceRootProvider::StandardLibrary,
            validity: RootValidity::Valid,
        }];
        for root in graph.namespace_roots() {
            if root.target != target.id {
                continue;
            }
            let validity = classify(
                packages,
                graph,
                actions,
                generations,
                target,
                root,
                &mut diagnostics,
            );
            target_entries.push(NamespaceRootEntry {
                id: root.id,
                name: root.name.clone(),
                target: target.id,
                provider: root.provider.clone(),
                validity,
            });
        }
        // A stable sort on the name keeps the reserved `std` first when a
        // custom root claims the same segment.
        target_entries.sort_by(|a, b| a.name.cmp(&b.name));
        detect_collisions(target, &target_entries, &mut diagnostics);
        let mut roots: Vec<(Symbol, NamespaceRootId)> = Vec::new();
        for entry in &target_entries {
            if entry.is_visible() && !roots.iter().any(|(name, _)| name == &entry.name) {
                roots.push((entry.name.clone(), entry.id));
            }
        }
        targets.push(TargetRootTable {
            target: target.id,
            package: target.package,
            roots,
        });
        entries.extend(target_entries);
    }
    NamespaceRootBuild {
        table: NamespaceRootTable {
            entries,
            targets,
            frozen: true,
        },
        diagnostics,
    }
}

/// Classifies one root's visibility, reporting ownership escapes (**E4414**).
fn classify(
    packages: &PackageGraph,
    graph: &BuildGraph,
    actions: &ActionGraph,
    generations: &GenerationState,
    target: &BuildTarget,
    root: &NamespaceRoot,
    diagnostics: &mut Vec<Diagnostic>,
) -> RootValidity {
    match &root.provider {
        NamespaceRootProvider::StandardLibrary => RootValidity::Valid,
        NamespaceRootProvider::LocalSourceTree {
            package,
            source_root: _,
        }
        | NamespaceRootProvider::LocalSubtree {
            package,
            source_root: _,
            relative: _,
        } => {
            if allowed_packages(packages, target.package).contains(package) {
                RootValidity::Valid
            } else {
                diagnostics.push(escape_diagnostic(
                    packages,
                    target,
                    root,
                    *package,
                    &format!("package `{}`", package_name(packages, *package)),
                ));
                RootValidity::Missing
            }
        }
        NamespaceRootProvider::PackageProduct(product)
        | NamespaceRootProvider::GeneratedSource(product) => {
            let Some(owner) = graph.product(*product) else {
                diagnostics.push(escape_diagnostic(
                    packages,
                    target,
                    root,
                    target.package,
                    &format!("product {}", product.0),
                ));
                return RootValidity::Missing;
            };
            let Some(product_target) = graph.target(owner.target) else {
                // Phase 44 §18: `Missing` means the provider names a
                // package/product absent from the frozen graph, and that is
                // also E4414. This used to return silently (CR-build-07).
                diagnostics.push(
                    Diagnostic::error(
                        ROOT_ESCAPES_PACKAGE,
                        format!(
                            "namespace root `{}` on target {} references product {}, whose \
                             target {} is absent from the frozen graph",
                            root.name, target.id.0, product.0, owner.target.0
                        ),
                    )
                    .with_note(Diagnostic::note(
                        "phase-44 §18: a `Missing` provider is reported as E4414",
                    )),
                );
                return RootValidity::Missing;
            };
            if !allowed_packages(packages, target.package).contains(&product_target.package) {
                diagnostics.push(escape_diagnostic(
                    packages,
                    target,
                    root,
                    product_target.package,
                    &format!("product {}", product.0),
                ));
                return RootValidity::Missing;
            }
            match &root.provider {
                NamespaceRootProvider::GeneratedSource(product) => {
                    generated_validity(packages, actions, generations, graph, *product)
                }
                _ => RootValidity::Valid,
            }
        }
    }
}

/// A generated source is visible iff the [`GenerationState`] records a current
/// key for its `(product, producing action)` pair (design §67.1). The product's
/// `produced_by` action fixes which action the key must match, so one action's
/// key can never validate an unrelated product. With an empty state — the case
/// until the executor records outcomes — every generated root is
/// [`RootValidity::NotGenerated`]; a recorded but mismatched key is
/// [`RootValidity::Stale`]; a result whose action is no longer in the graph is
/// also stale.
fn generated_validity(
    packages: &PackageGraph,
    actions: &ActionGraph,
    generations: &GenerationState,
    graph: &BuildGraph,
    product: ProductId,
) -> RootValidity {
    let Some(action_id) = graph
        .product(product)
        .and_then(|product| product.produced_by)
    else {
        return RootValidity::NotGenerated;
    };
    let Some(action) = actions
        .actions()
        .iter()
        .find(|action| action.id == action_id)
    else {
        return RootValidity::Stale;
    };
    let identity = action_identity(packages.get(action.package), action);
    let kind = graph
        .product(product)
        .map(|product| product.kind)
        .unwrap_or(crate::buildgraph::ProductKind::GeneratedSource);
    let product_key = product_state_key(kind, &identity);
    let action_key = action_state_key(&identity);
    if generations.is_current(&product_key, &action_key, &action.key.0) {
        RootValidity::Valid
    } else if generations.key_of(&product_key, &action_key).is_some() {
        RootValidity::Stale
    } else {
        RootValidity::NotGenerated
    }
}

/// The absolute source directory a visible root provider names, or `None` when
/// the provider is synthetic (`std`). `PackageProduct` resolves through the
/// product's owning target; `GeneratedSource` uses the producing action's first
/// declared output directory (deterministic; outputs of one generated root are
/// expected to share a directory).
fn provider_dir(
    packages: &PackageGraph,
    graph: &BuildGraph,
    actions: &ActionGraph,
    provider: &NamespaceRootProvider,
) -> Option<PathBuf> {
    match provider {
        NamespaceRootProvider::StandardLibrary => None,
        NamespaceRootProvider::LocalSourceTree {
            package,
            source_root,
        } => Some(packages.get(*package).root.join(source_root)),
        NamespaceRootProvider::LocalSubtree {
            package,
            source_root,
            relative,
        } => Some(packages.get(*package).root.join(source_root).join(relative)),
        NamespaceRootProvider::PackageProduct(product) => {
            let owner = graph.product(*product)?;
            graph.target_source_dir(packages, owner.target)
        }
        NamespaceRootProvider::GeneratedSource(product) => {
            let owner = graph.product(*product)?;
            let action = actions
                .actions()
                .iter()
                .find(|action| Some(action.id) == owner.produced_by)?;
            // SPEC-GAP: phase-44 §18 rev 11 — the spec fixes the generated
            // provider and its validity but not the directory a generated root
            // names. The deterministic conservative choice is the parent of the
            // producing action's first declared output. (delivery report
            // T-G11-REM.)
            let output = action.outputs.first()?;
            let package = packages.get(action.package);
            let full = package.root.join(output);
            Some(
                full.parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| package.root.clone()),
            )
        }
    }
}

/// The packages a target may bind a root to: its own package plus every
/// resolved normal/dev dependency (design §53, §71).
fn allowed_packages(packages: &PackageGraph, owner: PackageId) -> Vec<PackageId> {
    let mut allowed = vec![owner];
    for dependency in &packages.get(owner).dependencies {
        if !matches!(
            dependency.class,
            DependencyClass::Normal | DependencyClass::Dev
        ) {
            continue;
        }
        if let Some(resolved) = dependency.resolved {
            if !allowed.contains(&resolved) {
                allowed.push(resolved);
            }
        }
    }
    allowed
}

fn detect_collisions(
    target: &BuildTarget,
    entries: &[NamespaceRootEntry],
    diagnostics: &mut Vec<Diagnostic>,
) {
    let mut first: BTreeMap<Symbol, usize> = BTreeMap::new();
    for (index, entry) in entries.iter().enumerate() {
        match first.get(&entry.name) {
            Some(&previous) => {
                let previous = &entries[previous];
                let reserved = previous.provider == NamespaceRootProvider::StandardLibrary
                    || entry.provider == NamespaceRootProvider::StandardLibrary;
                let generated = is_generated(&previous.provider) || is_generated(&entry.provider);
                let code = if reserved {
                    RESERVED_STD_ROOT
                } else if generated {
                    GENERATED_NAMESPACE_COLLISION
                } else {
                    NAMESPACE_ROOT_COLLISION
                };
                diagnostics.push(collision_diagnostic(code, target, entry, previous));
            }
            None => {
                first.insert(entry.name.clone(), index);
            }
        }
    }
}

fn collision_diagnostic(
    code: &str,
    target: &BuildTarget,
    entry: &NamespaceRootEntry,
    previous: &NamespaceRootEntry,
) -> Diagnostic {
    let message = if code == RESERVED_STD_ROOT {
        "a custom namespace root claims the reserved `std` root".to_string()
    } else {
        format!(
            "namespace root `{}` is bound more than once on target {}",
            entry.name, target.id.0
        )
    };
    Diagnostic::error(code, message)
        .with_note(Diagnostic::note(format!(
            "first bound by {} (root {})",
            provider_name(&previous.provider),
            previous.id.0
        )))
        .with_note(Diagnostic::note(format!(
            "target {} owns package `{}`",
            target.id.0, target.package.0
        )))
}

fn escape_diagnostic(
    packages: &PackageGraph,
    target: &BuildTarget,
    root: &NamespaceRoot,
    package: PackageId,
    what: &str,
) -> Diagnostic {
    Diagnostic::error(
        ROOT_ESCAPES_PACKAGE,
        format!(
            "namespace root `{}` on target {} references {}, which the target does not own or depend on",
            root.name,
            target.id.0,
            what
        ),
    )
    .with_note(Diagnostic::note(format!(
        "owns package `{}`; only its own tree and resolved normal/dev dependencies are bindable",
        package_name(packages, target.package)
    )))
    .with_note(Diagnostic::note(format!(
        "referenced package id {}",
        package.0
    )))
}

fn is_generated(provider: &NamespaceRootProvider) -> bool {
    matches!(provider, NamespaceRootProvider::GeneratedSource(_))
}

fn provider_name(provider: &NamespaceRootProvider) -> &'static str {
    match provider {
        NamespaceRootProvider::StandardLibrary => "standard library",
        NamespaceRootProvider::LocalSourceTree { .. } => "local source tree",
        NamespaceRootProvider::LocalSubtree { .. } => "local subtree",
        NamespaceRootProvider::PackageProduct(_) => "package product",
        NamespaceRootProvider::GeneratedSource(_) => "generated source",
    }
}

fn provider_field(provider: &NamespaceRootProvider, packages: &PackageGraph) -> String {
    match provider {
        NamespaceRootProvider::StandardLibrary => "provider=standard-library".to_string(),
        NamespaceRootProvider::LocalSourceTree {
            package,
            source_root,
        } => format!(
            "provider=local-source-tree package={} source-root={}",
            package_name(packages, *package),
            portable(source_root)
        ),
        NamespaceRootProvider::LocalSubtree {
            package,
            source_root,
            relative,
        } => format!(
            "provider=local-subtree package={} source-root={} relative={}",
            package_name(packages, *package),
            portable(source_root),
            portable(relative)
        ),
        NamespaceRootProvider::PackageProduct(product) => {
            format!("provider=package-product product={}", product.0)
        }
        NamespaceRootProvider::GeneratedSource(product) => {
            format!("provider=generated-source product={}", product.0)
        }
    }
}

fn package_name(packages: &PackageGraph, package: PackageId) -> String {
    packages
        .iter()
        .find(|data| data.id == package)
        .map(|data| data.display_name())
        .unwrap_or_else(|| format!("<package {}>", package.0))
}

/// The build target owning the compiled root file (CR-driver-04: moved out of
/// the driver).
///
/// The owner is the target whose source directory is a prefix of `input`,
/// preferring the deepest match. Only that target's finalized namespace-root
/// table is consumed by module discovery; with no match (synthetic input, or a
/// package with no build target) discovery keeps the root-file-relative search.
pub fn target_owning_root_file(
    packages: &PackageGraph,
    graph: &BuildGraph,
    input: &str,
) -> Option<TargetId> {
    target_owning_root_file_with_fs(packages, graph, input, &pkg::fs::Host)
}

/// Select the owning target using the same source tree as package resolution.
pub fn target_owning_root_file_with_fs(
    packages: &PackageGraph,
    graph: &BuildGraph,
    input: &str,
    fs: &dyn pkg::fs::FileSystem,
) -> Option<TargetId> {
    // CR-driver-14: a failed `canonicalize` used to mix a raw input with
    // canonicalized directories, so the prefix comparison failed and the whole
    // namespace-root bridge was disabled silently. When the input cannot be
    // canonicalized, both sides are compared lexically (same shape), so a
    // deleted/unavailable directory does not change resolution semantics.
    let canonical_input = fs.canonicalize(Path::new(input)).ok();
    let input = canonical_input
        .clone()
        .unwrap_or_else(|| lexical_absolute(Path::new(input)));
    let mut best: Option<(usize, TargetId)> = None;
    for target in graph.targets() {
        let Some(dir) = graph.target_source_dir(packages, target.id) else {
            continue;
        };
        let dir = if canonical_input.is_some() {
            fs.canonicalize(&dir)
                .unwrap_or_else(|_| lexical_absolute(&dir))
        } else {
            lexical_absolute(&dir)
        };
        if !input.starts_with(&dir) {
            continue;
        }
        let depth = dir.components().count();
        let deeper = match best {
            Some((best_depth, _)) => depth > best_depth,
            None => true,
        };
        if deeper {
            best = Some((depth, target.id));
        }
    }
    best.map(|(_, target)| target)
}

/// An absolute, lexically normalized path: `canonicalize`'s fallback for
/// CR-driver-14. It makes the path absolute against the current directory and
/// removes `.`/`..` components without touching the filesystem, so two paths that
/// name the same tree keep a comparable prefix when the real path cannot be read.
fn lexical_absolute(path: &Path) -> PathBuf {
    use std::path::Component;
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };
    let mut out = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// A `/`-separated relative path so dumps do not depend on the host separator.
fn portable(path: &Path) -> String {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::{ActionConfig, ActionId, DeclaredAction, ExecutionConstraint, ToolRef};
    use crate::buildgraph::{
        CustomNamespaceRoot, CustomRootProvider, CustomTarget, ProductKind, TargetKind,
    };
    use span::SourceMap;
    use std::collections::HashMap;
    use std::fs;
    use std::path::PathBuf;

    const MANIFEST: &str = r#"{ "name": "app", "version": "0.1.0" }"#;

    fn tree(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("target")
            .join("tn_tests")
            .join("phase44_roots")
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

    fn packages_of(name: &str, files: &[(&str, &str)]) -> PackageGraph {
        let dir = tree(name, files);
        let root_file = dir.join("app").join("src").join("main.tn");
        let mut sm = SourceMap::new();
        let resolution = pkg::resolve(&mut sm, &root_file.to_string_lossy(), false);
        assert!(
            resolution.diagnostics.is_empty(),
            "{:?}",
            resolution.diagnostics
        );
        resolution.graph
    }

    fn default_graph() -> (BuildGraph, PackageGraph) {
        default_graph_named("default")
    }

    /// The same graph in its own tree: two tests sharing one scratch directory
    /// race with `tree`'s `remove_dir_all` (CR-ty-14 split, unrelated flake
    /// found by the workspace run).
    fn default_graph_named(name: &str) -> (BuildGraph, PackageGraph) {
        let packages = packages_of(
            name,
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
            ],
        );
        let graph = crate::buildgraph::lower(&packages);
        (graph, packages)
    }

    /// A graph for `app` with one custom target carrying `roots`.
    fn custom_graph(
        name: &str,
        extra_files: &[(&str, &str)],
        roots: Vec<CustomNamespaceRoot>,
    ) -> (BuildGraph, PackageGraph) {
        let mut files = vec![
            ("app/package.tn.json", MANIFEST),
            ("app/src/main.tn", "function main(): void {}\n"),
        ];
        files.extend_from_slice(extra_files);
        let packages = packages_of(name, &files);
        let mut custom = HashMap::new();
        custom.insert(
            packages.root(),
            vec![CustomTarget {
                name: "game".to_string(),
                kind: TargetKind::Executable,
                span: span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0)),
                suite: false,
                root: PathBuf::from("src/main.tn"),
                namespace_roots: roots,
                link_libraries: Vec::new(),
                abi_baseline: None,
                scopes: Vec::new(),
                install: None,
            }],
        );
        let graph = crate::buildgraph::lower_with(&packages, &custom, &empty_actions(&packages));
        (graph, packages)
    }

    fn local_subtree(name: &str, relative: &str) -> CustomNamespaceRoot {
        CustomNamespaceRoot {
            name: name.to_string(),
            provider: CustomRootProvider::Concrete(NamespaceRootProvider::LocalSubtree {
                package: PackageId(0),
                source_root: PathBuf::from("src"),
                relative: PathBuf::from(relative),
            }),
        }
    }

    fn empty_actions(packages: &PackageGraph) -> ActionGraph {
        crate::actions::build(packages, &HashMap::new(), &ActionConfig::default(), false).graph
    }

    fn codes(build: &NamespaceRootBuild) -> Vec<String> {
        build
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code.clone())
            .collect()
    }

    fn has(build: &NamespaceRootBuild, code: &str) -> bool {
        codes(build).iter().any(|candidate| candidate == code)
    }

    #[test]
    fn every_target_receives_the_reserved_std_root() {
        let (graph, packages) = default_graph();
        let build = build(
            &packages,
            &graph,
            &empty_actions(&packages),
            &GenerationState::new(),
        );
        assert!(build.diagnostics.is_empty(), "{:?}", build.diagnostics);
        assert!(build.table.is_frozen());
        let table = build.table.table_for(TargetId(0)).expect("target table");
        assert_eq!(
            table.get("std"),
            Some(
                build
                    .table
                    .entries()
                    .iter()
                    .find(|entry| entry.name.as_ref() == "std")
                    .expect("std entry")
                    .id
            )
        );
        let std = build
            .table
            .entries()
            .iter()
            .find(|entry| entry.name.as_ref() == "std")
            .expect("std entry");
        assert_eq!(std.provider, NamespaceRootProvider::StandardLibrary);
        assert_eq!(std.validity, RootValidity::Valid);
    }

    #[test]
    fn explicit_roots_are_bound_in_name_order() {
        let (graph, packages) = custom_graph(
            "ordered",
            &[],
            vec![
                local_subtree("render", "src/render"),
                local_subtree("audio", "src/audio"),
            ],
        );
        let build = build(
            &packages,
            &graph,
            &empty_actions(&packages),
            &GenerationState::new(),
        );
        assert!(build.diagnostics.is_empty(), "{:?}", build.diagnostics);
        let table = build.table.table_for(TargetId(0)).expect("target table");
        let names: Vec<String> = table
            .roots
            .iter()
            .map(|(name, _)| name.to_string())
            .collect();
        assert_eq!(names, vec!["app", "audio", "render", "std"]);
    }

    fn declared_action() -> DeclaredAction {
        DeclaredAction {
            span: span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0)),
            tool: ToolRef::System {
                name: "gen".to_string(),
            },
            inputs: Vec::new(),
            outputs: vec![PathBuf::from("generated/types.tn")],
            args: Vec::new(),
            execution: ExecutionConstraint::Host,
            failure: None,
            observed: None,
        }
    }

    fn generated_actions(packages: &PackageGraph) -> ActionGraph {
        let mut declared = HashMap::new();
        declared.insert(packages.root(), vec![declared_action()]);
        crate::actions::build(packages, &declared, &ActionConfig::default(), false).graph
    }

    /// A graph for `app` with one custom target binding a generated root named
    /// `shaders` to its first declared action.
    fn generated_graph(name: &str) -> (BuildGraph, PackageGraph, ActionGraph) {
        let packages = packages_of(
            name,
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                ("app/generated/types.tn", ""),
            ],
        );
        let actions = generated_actions(&packages);
        let mut custom = HashMap::new();
        custom.insert(
            packages.root(),
            vec![CustomTarget {
                name: "game".to_string(),
                kind: TargetKind::Executable,
                span: span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0)),
                suite: false,
                root: PathBuf::from("src/main.tn"),
                namespace_roots: vec![CustomNamespaceRoot {
                    name: "shaders".to_string(),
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
        let graph = crate::buildgraph::lower_with(&packages, &custom, &actions);
        (graph, packages, actions)
    }

    #[test]
    fn generated_root_requires_a_current_result() {
        let (graph, packages, actions) = generated_graph("generated");
        let key = actions.actions()[0].key.clone();
        // Lowering allocates a `GeneratedSource` product produced by action 0.
        let product = graph
            .products()
            .iter()
            .find(|product| product.kind == ProductKind::GeneratedSource)
            .expect("generated product");
        assert_eq!(product.produced_by, Some(ActionId(0)));

        // No recorded result: not generated, hence not visible.
        let none = build(&packages, &graph, &actions, &GenerationState::new());
        assert!(none.diagnostics.is_empty(), "{:?}", none.diagnostics);
        assert!(none
            .table
            .table_for(TargetId(0))
            .expect("table")
            .get("shaders")
            .is_none());

        // A matching record makes the root visible.
        let mut state = GenerationState::new();
        let action = &actions.actions()[0];
        let identity = action_identity(packages.get(action.package), action);
        state.record(
            &product_state_key(product.kind, &identity),
            &action_state_key(&identity),
            &key.0,
        );
        let current = build(&packages, &graph, &actions, &state);
        assert!(current.diagnostics.is_empty(), "{:?}", current.diagnostics);
        assert!(current
            .table
            .table_for(TargetId(0))
            .expect("table")
            .get("shaders")
            .is_some());

        // A mismatched key is stale and must not remain visible.
        let mut stale = GenerationState::new();
        stale.record(
            &product_state_key(product.kind, &identity),
            &action_state_key(&identity),
            "sha256:stale",
        );
        let stale_build = build(&packages, &graph, &actions, &stale);
        assert!(
            stale_build.diagnostics.is_empty(),
            "{:?}",
            stale_build.diagnostics
        );
        assert!(stale_build
            .table
            .table_for(TargetId(0))
            .expect("table")
            .get("shaders")
            .is_none());
        let entry = stale_build
            .table
            .entries()
            .iter()
            .find(|entry| entry.name.as_ref() == "shaders")
            .expect("shaders entry");
        assert_eq!(entry.validity, RootValidity::Stale);
    }

    #[test]
    fn source_directories_maps_local_roots_and_excludes_std() {
        let (graph, packages) = custom_graph(
            "source_dirs",
            &[],
            vec![local_subtree("render", "runtime/render")],
        );
        let actions = empty_actions(&packages);
        let build = build(&packages, &graph, &actions, &GenerationState::new());
        assert!(build.diagnostics.is_empty(), "{:?}", build.diagnostics);
        let dirs = build
            .table
            .source_directories(&packages, &graph, &actions, TargetId(0));
        let names: Vec<&str> = dirs.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            vec!["app", "render"],
            "`std` is synthetic and excluded"
        );
        let app_root = packages.get(packages.root()).root.clone();
        assert_eq!(dirs[0].1, app_root.join(Path::new("src")));
        assert_eq!(
            dirs[1].1,
            app_root
                .join(Path::new("src"))
                .join(Path::new("runtime"))
                .join(Path::new("render"))
        );
    }

    #[test]
    fn source_directories_includes_only_a_current_generated_root() {
        let (graph, packages, actions) = generated_graph("source_dirs_generated");
        let none = build(&packages, &graph, &actions, &GenerationState::new());
        assert!(none
            .table
            .source_directories(&packages, &graph, &actions, TargetId(0))
            .iter()
            .all(|(name, _)| name != "shaders"));

        let product = graph
            .products()
            .iter()
            .find(|product| product.kind == ProductKind::GeneratedSource)
            .expect("generated product");
        let mut state = GenerationState::new();
        let action = &actions.actions()[0];
        let identity = action_identity(packages.get(action.package), action);
        state.record(
            &product_state_key(product.kind, &identity),
            &action_state_key(&identity),
            &actions.actions()[0].key.0,
        );
        let current = build(&packages, &graph, &actions, &state);
        let dirs = current
            .table
            .source_directories(&packages, &graph, &actions, TargetId(0));
        let (_, generated_dir) = dirs
            .iter()
            .find(|(name, _)| name == "shaders")
            .expect("a valid generated root is a directory alias");
        // The declared output is `generated/types.tn`.
        assert_eq!(
            generated_dir,
            &packages.get(packages.root()).root.join("generated")
        );
    }

    #[test]
    fn duplicate_non_generated_roots_report_e4413() {
        let (graph, packages) = custom_graph(
            "collision",
            &[],
            vec![
                local_subtree("render", "src/a"),
                local_subtree("render", "src/b"),
            ],
        );
        let build = build(
            &packages,
            &graph,
            &empty_actions(&packages),
            &GenerationState::new(),
        );
        assert!(
            has(&build, NAMESPACE_ROOT_COLLISION),
            "{:?}",
            build.diagnostics
        );
    }

    #[test]
    fn generated_collision_reports_e4429() {
        let packages = packages_of(
            "generated_collision",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                ("app/generated/types.tn", ""),
            ],
        );
        let actions = generated_actions(&packages);
        let mut custom = HashMap::new();
        custom.insert(
            packages.root(),
            vec![CustomTarget {
                name: "game".to_string(),
                kind: TargetKind::Executable,
                span: span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0)),
                suite: false,
                root: PathBuf::from("src/main.tn"),
                namespace_roots: vec![
                    local_subtree("shaders", "src/a"),
                    CustomNamespaceRoot {
                        name: "shaders".to_string(),
                        provider: CustomRootProvider::Generated {
                            package: packages.root(),
                            action: 0,
                        },
                    },
                ],
                link_libraries: Vec::new(),
                abi_baseline: None,
                scopes: Vec::new(),
                install: None,
            }],
        );
        let graph = crate::buildgraph::lower_with(&packages, &custom, &actions);
        let build = build(&packages, &graph, &actions, &GenerationState::new());
        assert!(
            has(&build, GENERATED_NAMESPACE_COLLISION),
            "{:?}",
            build.diagnostics
        );
    }

    #[test]
    fn custom_std_root_reports_e4420() {
        let (graph, packages) =
            custom_graph("reserved_std", &[], vec![local_subtree("std", "src/std")]);
        let build = build(
            &packages,
            &graph,
            &empty_actions(&packages),
            &GenerationState::new(),
        );
        assert!(has(&build, RESERVED_STD_ROOT), "{:?}", build.diagnostics);
    }

    #[test]
    fn provider_escaping_package_reports_e4414() {
        let packages = packages_of(
            "escapes",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                (
                    "other/package.tn.json",
                    r#"{ "name": "other", "version": "0.1.0" }"#,
                ),
                (
                    "other/src/other.tn",
                    "export function value(): i32 { return 1; }\n",
                ),
            ],
        );
        // `other` is package 1 but is not a dependency of `app`, so binding its
        // tree as a root escapes package ownership.
        let mut custom = HashMap::new();
        custom.insert(
            packages.root(),
            vec![CustomTarget {
                name: "game".to_string(),
                kind: TargetKind::Executable,
                span: span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0)),
                suite: false,
                root: PathBuf::from("src/main.tn"),
                namespace_roots: vec![CustomNamespaceRoot {
                    name: "other".to_string(),
                    provider: CustomRootProvider::Concrete(
                        NamespaceRootProvider::LocalSourceTree {
                            package: PackageId(1),
                            source_root: PathBuf::from("src"),
                        },
                    ),
                }],
                link_libraries: Vec::new(),
                abi_baseline: None,
                scopes: Vec::new(),
                install: None,
            }],
        );
        let graph = crate::buildgraph::lower_with(&packages, &custom, &empty_actions(&packages));
        let build = build(
            &packages,
            &graph,
            &empty_actions(&packages),
            &GenerationState::new(),
        );
        assert!(has(&build, ROOT_ESCAPES_PACKAGE), "{:?}", build.diagnostics);
    }

    #[test]
    fn dependency_product_root_binds_a_package_product() {
        let packages = packages_of(
            "package_product",
            &[
                (
                    "app/package.tn.json",
                    r#"{ "name": "app", "version": "0.1.0",
                        "dependencies": { "lib": { "path": "../lib" } } }"#,
                ),
                ("app/src/main.tn", "function main(): void {}\n"),
                (
                    "lib/package.tn.json",
                    r#"{ "name": "lib", "version": "0.1.0" }"#,
                ),
                (
                    "lib/src/lib.tn",
                    "export function value(): i32 { return 1; }\n",
                ),
            ],
        );
        let mut custom = HashMap::new();
        custom.insert(
            packages.root(),
            vec![CustomTarget {
                name: "game".to_string(),
                kind: TargetKind::Executable,
                span: span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0)),
                suite: false,
                root: PathBuf::from("src/main.tn"),
                namespace_roots: vec![CustomNamespaceRoot {
                    name: "physics".to_string(),
                    provider: CustomRootProvider::Concrete(NamespaceRootProvider::PackageProduct(
                        ProductId(1),
                    )),
                }],
                link_libraries: Vec::new(),
                abi_baseline: None,
                scopes: Vec::new(),
                install: None,
            }],
        );
        let graph = crate::buildgraph::lower_with(&packages, &custom, &empty_actions(&packages));
        // `app`'s custom target is product 0; `lib`'s default library is 1.
        let build = build(
            &packages,
            &graph,
            &empty_actions(&packages),
            &GenerationState::new(),
        );
        assert!(build.diagnostics.is_empty(), "{:?}", build.diagnostics);
        assert_eq!(build.table.tables().len(), 2);
        assert!(build
            .table
            .table_for(TargetId(0))
            .expect("table")
            .get("physics")
            .is_some());
    }

    #[test]
    fn dump_is_deterministic() {
        let (graph, packages) =
            custom_graph("dump", &[], vec![local_subtree("render", "src/render")]);
        let first = build(
            &packages,
            &graph,
            &empty_actions(&packages),
            &GenerationState::new(),
        );
        let second = build(
            &packages,
            &graph,
            &empty_actions(&packages),
            &GenerationState::new(),
        );
        let dump = first.table.dump(&packages);
        assert_eq!(dump, second.table.dump(&packages));
        assert!(
            dump.contains("namespace-root-table targets=1 roots=3 visible=3"),
            "{dump}"
        );
        assert!(
            dump.contains("provider=standard-library validity=valid"),
            "{dump}"
        );
        assert!(dump.contains("provider=local-subtree"), "{dump}");
    }

    /// The target owning the compiled root file is the one whose source
    /// directory prefixes it (CR-driver-04).
    #[test]
    fn target_owning_root_file_finds_the_deepest_prefix() {
        let (graph, packages) = default_graph_named("target_owning");
        let root = packages.get(packages.root()).root.clone();
        let root_file = root.join("src").join("main.tn");
        assert_eq!(
            target_owning_root_file(&packages, &graph, &root_file.to_string_lossy()),
            Some(TargetId(0))
        );
        // A file that does not exist yet still matches lexically (CR-driver-14:
        // `canonicalize` fails for it, so both sides are normalized lexically).
        let missing = root.join("src").join("..").join("src").join("other.tn");
        assert_eq!(
            target_owning_root_file(&packages, &graph, &missing.to_string_lossy()),
            Some(TargetId(0))
        );
        // A path outside every target's source directory has no owner.
        let outside = std::env::temp_dir()
            .join("tn-roots-outside")
            .join("main.tn");
        assert_eq!(
            target_owning_root_file(&packages, &graph, &outside.to_string_lossy()),
            None
        );
    }

    /// CR-driver-14: when `canonicalize` fails, both sides of the prefix
    /// comparison are built lexically, so `.`/`..` do not change the match.
    #[test]
    fn a_lexical_path_is_absolute_and_normalized() {
        let relative = lexical_absolute(Path::new("a/./b/../c"));
        assert!(relative.is_absolute(), "{relative:?}");
        assert!(relative.ends_with(Path::new("a").join("c")), "{relative:?}");
        let absolute = std::env::temp_dir().join("a").join("b");
        let normalized = lexical_absolute(&absolute.join("..").join("b"));
        assert_eq!(normalized, absolute);
    }
}
