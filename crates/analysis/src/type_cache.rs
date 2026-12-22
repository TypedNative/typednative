//! A persistent type-check cache (Phase 56 rev 63).
//!
//! The parse cache of rev 60 avoids re-lexing/re-parsing unchanged sources. This
//! cache is its type-level counterpart: it stores the coherent front-end data
//! (the ASTs, resolved definitions, `CheckResult`, use index and expression
//! spans) keyed by the exact source set, the analysis options that affect type
//! checking, and the package graph. A hit skips resolution, the whole-crate type
//! check and the semantic prelude validation; the current `SourceMap` still
//! comes from the parse cache, so the cached spans stay valid.
//!
//! The unit is the compilation, not a single module: a module set is the
//! smallest sound unit because the checker's tables are crate-wide. A changed
//! module changes the fingerprint and misses; reverting it can hit the retained
//! older entry.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use diag::Diagnostic;
use pkg::graph::PackageGraph;

use crate::frontend::FrontendData;
use crate::options::AnalysisOptions;

/// A type-cache hit or miss counter, read by the tests and the session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TypeCacheStats {
    pub hits: u64,
    pub misses: u64,
    pub entries: usize,
    /// The times a body-only edit reused the unchanged modules' checked
    /// results inside the checker (Phase 56 rev 70).
    pub incremental: u64,
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct TypeKey {
    pub(crate) root: PathBuf,
    /// Bindings after discovery, including compatibility aliases. A change in
    /// which file provides a module invalidates even a body-only candidate.
    pub(crate) bindings: Vec<(String, u32, u32)>,
    /// `(source name, content hash)` for every source of the compilation,
    /// sorted by name.
    pub(crate) sources: Vec<(String, u64)>,
    pub(crate) options: u64,
    pub(crate) packages: u64,
    /// The package graph without its source digest. The per-module reuse
    /// compares this instead of [`TypeKey::packages`]: every source digest is
    /// already in [`TypeKey::sources`] and every declaration is checked by
    /// fingerprint, so a body edit must not look like a new package graph.
    pub(crate) packages_structure: u64,
}

impl TypeKey {
    /// The CLI consumes the checked program, not the package's complete
    /// file inventory. Discovery has just revalidated the package graph.
    /// Edits outside the reachable graph only change the aggregate digest.
    pub(crate) fn same_dependencies(&self, other: &Self) -> bool {
        self.root == other.root
            && self.options == other.options
            && self.packages_structure == other.packages_structure
            && self.bindings == other.bindings
            && self.sources == other.sources
    }
}

#[derive(Clone)]
pub(crate) struct CachedType {
    /// The daemon already owns the successful frontend through BuildCache::last.
    pub data: Option<FrontendData>,
    pub diagnostics: Vec<Diagnostic>,
    /// The exact key this entry was produced for.
    pub key: TypeKey,
    /// The identity of the parse cache that produced the ASTs (Phase 56 rev
    /// 70): cached `NodeId`s may only be replayed against the same one.
    pub parse_id: u64,
    /// The declaration fingerprint of every source (Phase 56 rev 70).
    pub declarations: Vec<(String, u64)>,
    /// The resolved definition order at the time of the check.
    pub definition_sequence: u64,
    /// How many types the declaration phase had interned before body checking.
    pub declaration_type_count: usize,
    /// The diagnostics a full check would regenerate only for a changed module:
    /// body-check and finish diagnostics, without the declaration-level ones.
    pub reused_diagnostics: Vec<Diagnostic>,
}

const MAX_TYPE_CACHE_ENTRIES: usize = 4;

#[derive(Default)]
pub struct TypeCache {
    pub(crate) metadata_only: bool,
    entries: HashMap<TypeKey, Arc<CachedType>>,
    order: VecDeque<TypeKey>,
    hits: u64,
    misses: u64,
    incremental: u64,
}

impl fmt::Debug for TypeCache {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TypeCache")
            .field("stats", &self.stats())
            .finish()
    }
}

/// A type cache shared by every analysis of one session.
pub type SharedTypeCache = Arc<Mutex<TypeCache>>;

/// A fresh, empty type cache.
pub fn shared_type_cache() -> SharedTypeCache {
    Arc::new(Mutex::new(TypeCache::default()))
}

impl TypeCache {
    /// BuildCache retains the matching semantic result, including its MIR
    /// type suffix. Only that generation can seed the next daemon request.
    pub(crate) fn daemon() -> SharedTypeCache {
        Arc::new(Mutex::new(Self {
            metadata_only: true,
            ..Self::default()
        }))
    }

    pub fn stats(&self) -> TypeCacheStats {
        TypeCacheStats {
            hits: self.hits,
            misses: self.misses,
            entries: self.entries.len(),
            incremental: self.incremental,
        }
    }

    pub(crate) fn get(&mut self, key: &TypeKey) -> Option<CachedType> {
        if let Some(entry) = self.entries.get(key).filter(|e| e.data.is_some()) {
            self.hits += 1;
            return Some(entry.as_ref().clone());
        }
        self.misses += 1;
        None
    }

    pub(crate) fn insert(&mut self, key: TypeKey, entry: CachedType) {
        if self.entries.insert(key.clone(), Arc::new(entry)).is_none() {
            self.order.push_back(key);
        }
        let limit = if self.metadata_only {
            1
        } else {
            MAX_TYPE_CACHE_ENTRIES
        };
        while self.order.len() > limit {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            }
        }
    }

    /// Finds a retained compilation whose declaration layout matches the
    /// current one and whose changed sources are body-only edits (Phase 56 rev
    /// 70). The parse cache identity must match: cached `NodeId`s are only
    /// meaningful against the cache that minted them.
    pub(crate) fn incremental_candidate(
        &self,
        key: &TypeKey,
        declarations: &[(String, u64)],
        parse_id: u64,
    ) -> Option<Arc<CachedType>> {
        for entry_key in self.order.iter().rev() {
            let Some(entry) = self.entries.get(entry_key) else {
                continue;
            };
            if entry.parse_id != parse_id
                || entry.key.root != key.root
                || entry.key.bindings != key.bindings
                || entry.key.options != key.options
                || entry.key.packages_structure != key.packages_structure
                || entry.key.sources.len() != key.sources.len()
            {
                continue;
            }
            let mut different = false;
            let mut compatible = true;
            for ((name, hash), (cached_name, cached_hash)) in
                key.sources.iter().zip(&entry.key.sources)
            {
                if name != cached_name {
                    compatible = false;
                    break;
                }
                if hash == cached_hash {
                    continue;
                }
                different = true;
                let current = declarations
                    .iter()
                    .find(|(candidate, _)| candidate == name)
                    .map(|(_, hash)| *hash);
                let cached = entry
                    .declarations
                    .iter()
                    .find(|(candidate, _)| candidate == name)
                    .map(|(_, hash)| *hash);
                if current.is_none() || current != cached {
                    compatible = false;
                    break;
                }
            }
            if compatible && different {
                return Some(Arc::clone(entry));
            }
        }
        None
    }

    /// Records that the checker reused an unchanged module's result.
    pub(crate) fn record_incremental(&mut self) {
        self.incremental += 1;
    }
}

/// The key of a compilation. `sources` must be sorted by source name.
pub(crate) fn type_key(
    root: &std::path::Path,
    sources: Vec<(String, u64)>,
    options: &AnalysisOptions,
    no_gc_mode: bool,
    partial_moves: bool,
    packages: &PackageGraph,
) -> TypeKey {
    TypeKey {
        root: crate::normalize_path(root),
        bindings: Vec::new(),
        sources,
        options: options_hash(options, no_gc_mode, partial_moves),
        packages: package_hash(packages),
        packages_structure: package_structure_hash(packages),
    }
}

/// The options that can change the front end's type result. The rename opt-ins
/// are query-time options and are deliberately excluded; `no_gc_mode` and
/// `partial_moves` include the root package's `semantics` overrides.
fn options_hash(options: &AnalysisOptions, no_gc_mode: bool, partial_moves: bool) -> u64 {
    let mut hash = DefaultHasher::new();
    options.target_triple.hash(&mut hash);
    options.target_cpu.hash(&mut hash);
    options.target_features.hash(&mut hash);
    options.native_simd_lanes.hash(&mut hash);
    options.strict_memory.hash(&mut hash);
    options.no_gc.hash(&mut hash);
    options.deny_unknown_attrs.hash(&mut hash);
    options.deny_trusted.hash(&mut hash);
    options.trusted_budget.hash(&mut hash);
    options.locked.hash(&mut hash);
    options.c_include_paths.hash(&mut hash);
    options.c_defines.hash(&mut hash);
    options.c_std.hash(&mut hash);
    options.c_lang.hash(&mut hash);
    options.c_sysroot.hash(&mut hash);
    options.cache_dir.hash(&mut hash);
    options.shared.hash(&mut hash);
    options.scope_names.hash(&mut hash);
    options.prune_generated.hash(&mut hash);
    options.text_filter.is_some().hash(&mut hash);
    options.stop_after_resolution.hash(&mut hash);
    options.require_hermetic.hash(&mut hash);
    options.allow_dependency_actions.hash(&mut hash);
    no_gc_mode.hash(&mut hash);
    partial_moves.hash(&mut hash);
    hash.finish()
}

fn package_hash(packages: &PackageGraph) -> u64 {
    // Hash the graph deterministically: package ids, metadata, roots, digests
    // and dependencies sorted by local name. `Debug` alone is not stable enough
    // because it can reflect map iteration order.
    let mut hash = DefaultHasher::new();
    packages.is_synthetic().hash(&mut hash);
    packages.len().hash(&mut hash);
    for index in 0..packages.len() {
        let package = packages.get(pkg::graph::PackageId(index as u32));
        package.id.hash(&mut hash);
        package.instance.hash(&mut hash);
        format!("{:?}", package.metadata).hash(&mut hash);
        package.root.hash(&mut hash);
        package.manifest.hash(&mut hash);
        package.content_hash.hash(&mut hash);
        let mut dependencies = package.dependencies.clone();
        dependencies.sort_by_key(|dependency| dependency.local_name.as_ref().to_string());
        for dependency in dependencies {
            dependency.local_name.as_ref().hash(&mut hash);
            format!("{:?}", dependency.class).hash(&mut hash);
            dependency.package.as_ref().hash(&mut hash);
            format!("{:?}", dependency.requirement).hash(&mut hash);
            format!("{:?}", dependency.source).hash(&mut hash);
            dependency.resolved.hash(&mut hash);
        }
    }
    hash.finish()
}

/// The package graph without the source digests (Phase 56 rev 70). The
/// per-module reuse has already compared every reachable source's content and
/// declaration fingerprint, so only the package identity and edges matter.
fn package_structure_hash(packages: &PackageGraph) -> u64 {
    let mut hash = DefaultHasher::new();
    packages.is_synthetic().hash(&mut hash);
    packages.len().hash(&mut hash);
    for index in 0..packages.len() {
        let package = packages.get(pkg::graph::PackageId(index as u32));
        package.id.hash(&mut hash);
        package.instance.hash(&mut hash);
        format!("{:?}", package.metadata).hash(&mut hash);
        package.root.hash(&mut hash);
        package.manifest.hash(&mut hash);
        let mut dependencies = package.dependencies.clone();
        dependencies.sort_by_key(|dependency| dependency.local_name.as_ref().to_string());
        for dependency in dependencies {
            dependency.local_name.as_ref().hash(&mut hash);
            format!("{:?}", dependency.class).hash(&mut hash);
            dependency.package.as_ref().hash(&mut hash);
            format!("{:?}", dependency.requirement).hash(&mut hash);
            format!("{:?}", dependency.source).hash(&mut hash);
            dependency.resolved.hash(&mut hash);
        }
    }
    hash.finish()
}
