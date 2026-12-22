//! Package metadata and the frozen [`PackageGraph`].
//!
//! `package.tn.json` is data, not code (design §5): parse and validate it,
//! resolve its path dependencies into other package directories, and freeze a
//! deterministic [`PackageGraph`] before later build stages run (design §62).
//! The graph carries metadata-level identity only: [`PackageId`] is the node
//! identity inside one resolved graph and [`PackageInstanceId`] is the
//! resolved source identity, which never varies by target, HOST/TARGET role,
//! CPU features, or compilation mode (design §10.1) — that axis belongs to
//! the later `CompilationInstanceId`. Each package also carries its SHA-256
//! source digest ([`span::hash`]); the `tn.lock` increment records and verifies
//! it (`--locked`, **E4408**/**E4409**).
//!
//! Manifest parsing lives in [`crate::manifest`], version handling in
//! [`crate::version`], and lockfile verification in [`crate::lockfile`]. An
//! input with no `package.tn.json` keeps the Phase 43 synthetic-package mode
//! (design §85–§86): one synthetic package, no dependencies, module discovery
//! and resolution unchanged.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

use diag::Diagnostic;
use span::hash::portable;
use span::{BytePos, SourceId, SourceMap, Span};
use symbol::{sym, Symbol};

use crate::fs::{FileSystem, Host};
use crate::lockfile;
use crate::manifest::{
    package_hash_with_fs, parse_manifest, DependencySource, PackageDependency, PackageMetadata,
    PackageSemantics, INVALID_METADATA, MANIFEST_FILE,
};
use crate::version::Version;

/// Node identity inside one resolved package graph (design §10).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct PackageId(pub u32);

/// Resolved source identity: canonical name + resolved version + source
/// locator. Target triples, HOST/TARGET roles, CPU features, and compilation
/// modes never enter this identity; they scope the later `CompilationInstanceId`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct PackageInstanceId(pub u32);

const RESOLUTION_FAILED: &str = "E4405";
const SOURCE_UNAVAILABLE: &str = "E4406";
const DEPENDENCY_CYCLE: &str = "E4407";
const INVALID_WORKSPACE_MEMBER: &str = "E4418";
const DUPLICATE_WORKSPACE_MEMBER: &str = "E4419";

/// One package node in the resolved graph.
#[derive(Clone, Debug)]
pub struct PackageData {
    pub id: PackageId,
    pub instance: PackageInstanceId,
    pub metadata: PackageMetadata,
    /// The package directory (the manifest's directory for real packages).
    pub root: PathBuf,
    /// The manifest this package was loaded from; `None` when synthetic.
    pub manifest: Option<PathBuf>,
    /// Span covering this package's manifest; `None` when synthetic.
    pub manifest_span: Option<Span>,
    /// SHA-256 source digest (`sha256:<hex>`); `None` when synthetic.
    pub content_hash: Option<String>,
    pub dependencies: Vec<PackageDependency>,
}

impl PackageData {
    /// `name@version`, the disambiguated display identity for diagnostics.
    pub fn display_name(&self) -> String {
        format!("{}@{}", self.metadata.name, self.metadata.version)
    }
}

/// How the input's package came to exist (design §84–§86).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PackageMode {
    /// A `package.tn.json` was found for the input.
    Manifest,
    /// No manifest: the driver synthesized a dependency-free package.
    Synthetic,
}

/// Memo of `package_for_path` answers, keyed by the path as given (CR-pkg-06:
/// the lookup canonicalizes the path, a filesystem call, and the driver asks once
/// per module). The graph is frozen, so an answer never changes during a run.
/// A clone starts empty; the cache is not part of the graph's identity.
#[derive(Default)]
struct OwnerCache(std::sync::Mutex<std::collections::HashMap<PathBuf, Option<PackageId>>>);

impl Clone for OwnerCache {
    fn clone(&self) -> Self {
        OwnerCache::default()
    }
}

impl std::fmt::Debug for OwnerCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OwnerCache")
    }
}

impl OwnerCache {
    fn lookup(
        &self,
        path: &Path,
        compute: impl FnOnce() -> Option<PackageId>,
    ) -> Option<PackageId> {
        if let Ok(map) = self.0.lock() {
            if let Some(answer) = map.get(path) {
                return *answer;
            }
        }
        let answer = compute();
        if let Ok(mut map) = self.0.lock() {
            map.insert(path.to_path_buf(), answer);
        }
        answer
    }
}

/// The frozen package graph: deterministic package nodes and resolved edges.
#[derive(Clone, Debug)]
pub struct PackageGraph {
    packages: Vec<PackageData>,
    mode: PackageMode,
    frozen: bool,
    owners: OwnerCache,
    snapshot: bool,
}

impl PackageGraph {
    pub fn len(&self) -> usize {
        self.packages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.packages.is_empty()
    }

    /// The graph root is always `PackageId(0)` (design §60).
    pub fn root(&self) -> PackageId {
        PackageId(0)
    }

    pub fn get(&self, id: PackageId) -> &PackageData {
        // CR-pkg-04: this is the crate's primary accessor and ids cross crate
        // boundaries; an out-of-range id is a compiler bug, not a user error, so
        // fail with the id and length instead of a bare index panic.
        assert!(
            (id.0 as usize) < self.packages.len(),
            "PackageId {} is not in this graph ({} package(s))",
            id.0,
            self.packages.len()
        );
        &self.packages[id.0 as usize]
    }

    pub fn iter(&self) -> impl Iterator<Item = &PackageData> {
        self.packages.iter()
    }

    pub fn mode(&self) -> PackageMode {
        self.mode
    }

    pub fn is_synthetic(&self) -> bool {
        self.mode == PackageMode::Synthetic
    }

    pub fn is_frozen(&self) -> bool {
        self.frozen
    }

    /// The package that owns `path`: the deepest package root that is a prefix
    /// of it. Used to enforce Phase 44 `internal` visibility; filesystem
    /// proximity never qualifies, so a file below a dependency's root belongs
    /// to that dependency even when nested inside the root package's tree.
    pub fn package_for_path(&self, path: &Path) -> Option<PackageId> {
        self.owners.lookup(path, || {
            deepest_matching_root(
                self.packages
                    .iter()
                    .map(|package| (package.root.as_path(), package.id)),
                path,
                self.snapshot,
            )
        })
    }
}

/// The deepest package root that prefixes `path` (one implementation shared by
/// [`PackageGraph::package_for_path`] and [`PackageIndex::package_for_path`]).
fn deepest_matching_root<'a>(
    roots: impl Iterator<Item = (&'a Path, PackageId)>,
    path: &Path,
    snapshot: bool,
) -> Option<PackageId> {
    let path = if snapshot {
        crate::fs::lexical_path(path)
    } else {
        std::fs::canonicalize(path)
            .map(plain_path)
            // Unsaved sources can carry Windows verbatim paths while package
            // roots use plain paths; missing files still need the same form.
            .unwrap_or_else(|_| crate::fs::lexical_path(path))
    };
    roots
        .filter(|(root, _)| path.starts_with(root))
        .max_by_key(|(root, _)| root.components().count())
        .map(|(_, id)| id)
}

/// The narrow package view `resolve` consumes (CR-resolve-08): which package
/// owns a source path, plus each package's name and version in `PackageId`
/// order.
///
/// `resolve` needs exactly this to enforce `internal` visibility and to name
/// the module's package in diagnostics; taking a `PackageGraph` gave it the
/// whole representation (manifests, hashes, dependency edges, workspace mode)
/// it never reads, and made a package-model change ripple into the resolver.
#[derive(Clone, Debug, Default)]
pub struct PackageIndex {
    /// `(root, id)` in graph order.
    roots: Vec<(PathBuf, PackageId)>,
    /// `PackageId::0`-indexed names and versions.
    names: Vec<String>,
    versions: Vec<String>,
    /// `true` for a package loaded from a manifest, `false` for the synthetic
    /// package of a compilation no manifest owns (its name is not declared).
    declared: Vec<bool>,
    owners: OwnerCache,
    snapshot: bool,
}

impl PackageIndex {
    /// Captures the identity and path-lookup data of a resolved graph.
    pub fn from_graph(graph: &PackageGraph) -> PackageIndex {
        PackageIndex {
            roots: graph
                .iter()
                .map(|package| (package.root.clone(), package.id))
                .collect(),
            names: graph
                .iter()
                .map(|package| package.metadata.name.to_string())
                .collect(),
            versions: graph
                .iter()
                .map(|package| package.metadata.version.to_string())
                .collect(),
            declared: graph
                .iter()
                .map(|package| package.manifest.is_some())
                .collect(),
            owners: OwnerCache::default(),
            snapshot: graph.snapshot,
        }
    }

    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// Every package name in `PackageId` order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.names.iter().map(String::as_str)
    }

    /// Whether each package (in `PackageId` order) was loaded from a manifest.
    pub fn declared(&self) -> impl Iterator<Item = bool> + '_ {
        self.declared.iter().copied()
    }

    /// Every package version in `PackageId` order.
    pub fn versions(&self) -> impl Iterator<Item = &str> {
        self.versions.iter().map(String::as_str)
    }

    /// The package's declared name, or `<package N>` for an id outside the
    /// index (defensive: ids come from this index).
    pub fn name(&self, id: PackageId) -> &str {
        self.names
            .get(id.0 as usize)
            .map(String::as_str)
            .unwrap_or("<package>")
    }

    /// The package's declared version, or an empty string for an unknown id.
    pub fn version(&self, id: PackageId) -> &str {
        self.versions
            .get(id.0 as usize)
            .map(String::as_str)
            .unwrap_or("")
    }

    /// The package that owns `path`: same rule as
    /// [`PackageGraph::package_for_path`] (the deepest matching root).
    pub fn package_for_path(&self, path: &Path) -> Option<PackageId> {
        self.owners.lookup(path, || {
            deepest_matching_root(
                self.roots.iter().map(|(root, id)| (root.as_path(), *id)),
                path,
                self.snapshot,
            )
        })
    }
}

/// The package stage result: the frozen graph plus every diagnostic.
pub struct PackageResolution {
    pub graph: PackageGraph,
    pub diagnostics: Vec<Diagnostic>,
}

/// A single-file synthetic package rooted at `root_file`'s directory, with no
/// manifest discovery. The editor uses it for an untitled buffer: a buffer with
/// no path of its own must not inherit a package manifest found above the
/// virtual path that names it.
pub fn resolve_synthetic(root_file: &str) -> PackageResolution {
    let start = root_directory(root_file);
    PackageResolution {
        graph: synthetic_graph(&start, root_file),
        diagnostics: Vec::new(),
    }
}

/// Validates the input's package metadata and builds the frozen
/// [`PackageGraph`]. With no manifest the result is a synthetic package and no
/// diagnostics, so Phase 43 behavior is unchanged. A manifest whose
/// `workspaces` list is non-empty is a workspace root: its members are
/// discovered and added as independent packages, and invoking on a member path
/// locates the owning workspace root so one shared `tn.lock` covers the whole
/// workspace. With a manifest and `locked`, `tn.lock` is additionally verified
/// against the graph (**E4408**/**E4409**); without `locked` no drift is
/// reported.
pub fn resolve(sm: &mut SourceMap, root_file: &str, locked: bool) -> PackageResolution {
    resolve_with_fs(sm, root_file, locked, &Host)
}

/// Resolve the canonical package graph using only the supplied read-only inputs.
pub fn resolve_with_fs(
    sm: &mut SourceMap,
    root_file: &str,
    locked: bool,
    fs: &dyn FileSystem,
) -> PackageResolution {
    let start = root_directory_with_fs(root_file, fs);
    let Some(manifest_path) = find_manifest_with_fs(&start, fs) else {
        return PackageResolution {
            graph: synthetic_graph_with_fs(&start, root_file, fs),
            diagnostics: Vec::new(),
        };
    }; // A member invocation resolves against the owning workspace root, so the
       // shared `tn.lock` and the whole-workspace graph are used either way.
    let root_manifest = match workspace_root_for_with_fs(&manifest_path, fs) {
        Ok(Some(root)) => root,
        Ok(None) => manifest_path,
        Err((path, message)) => {
            // CR-pkg-05: a broken ancestor manifest used to fall back to the
            // member's own one-package graph silently (no shared lock, other
            // members unvalidated). Report the ancestor instead.
            return PackageResolution {
                graph: synthetic_graph_with_fs(&start, root_file, fs),
                diagnostics: vec![Diagnostic::error(
                    "E4401",
                    format!(
                        "workspace root `{}` could not be read or parsed: {message}",
                        path.display()
                    ),
                )],
            };
        }
    };

    let mut builder = Builder {
        sm,
        fs,
        diagnostics: Vec::new(),
        packages: Vec::new(),
        instances: HashMap::new(),
    };
    builder.build(&root_manifest);
    builder.detect_cycles();
    let Builder {
        sm: _,
        fs: _,
        mut diagnostics,
        packages,
        instances: _,
    } = builder;
    // The graph always has a root node (`PackageId(0)`); if the root manifest
    // could not be read/parsed, fall back to a synthetic root beside the
    // diagnostics so `get(root())` stays valid for later stages.
    let graph = if packages.is_empty() {
        synthetic_graph_with_fs(&start, root_file, fs)
    } else {
        PackageGraph {
            packages,
            mode: PackageMode::Manifest,
            frozen: true,
            owners: OwnerCache::default(),
            snapshot: fs.is_snapshot(),
        }
    };
    // Lockfile verification needs a clean graph; a bad manifest or an
    // unresolved dependency already fails the stage.
    if !graph.is_synthetic() && diagnostics.is_empty() {
        diagnostics.extend(lockfile::verify_with_fs(sm, &graph, locked, fs));
    }
    PackageResolution { graph, diagnostics }
}

/// The directory the invocation starts from: the input's directory (made
/// absolute), or the working directory when there is no input or the input is a
/// bare file name. A build of `dir/main.tn` resolves the same whether it is run
/// from `dir` or from elsewhere.
fn start_dir(input: Option<&Path>) -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    match input.and_then(Path::parent) {
        Some(dir) if !dir.as_os_str().is_empty() => {
            if dir.is_absolute() {
                dir.to_path_buf()
            } else {
                cwd.join(dir)
            }
        }
        _ => cwd,
    }
}

/// The package `input` belongs to: the directory of the nearest package manifest
/// at or above the invocation's start, or the working directory when there is
/// none. This is the owning *member* of a workspace, not its root.
pub fn package_root_for(input: Option<&Path>) -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    match find_manifest(&start_dir(input)) {
        Some(manifest) => manifest.parent().map(Path::to_path_buf).unwrap_or(cwd),
        None => cwd,
    }
}

/// The project root that build output and the incremental cache belong to. The
/// rule, in one place:
///
/// 1. The owning package is the nearest manifest at or above the start (see
///    [`package_root_for`]).
/// 2. If an ancestor manifest declares a non-empty `workspaces` list that
///    includes that package, the root is that workspace root. The nearest such
///    ancestor wins, so a nested workspace that does not list the package cannot
///    capture it.
/// 3. Otherwise the root is the owning package itself.
/// 4. With no manifest at all, the working directory, where `target/` has always
///    gone.
///
/// Build output and cache for every member of a workspace, and for the workspace
/// root itself, therefore share one `target/`.
pub fn project_root_for(input: Option<&Path>) -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let Some(member_manifest) = find_manifest(&start_dir(input)) else {
        return cwd;
    };
    if let Ok(Some(workspace_manifest)) = workspace_root_for(&member_manifest) {
        return workspace_manifest
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or(cwd);
    }
    member_manifest
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or(cwd)
}

/// The `target/` directory for an invocation on `input`. `TN_TARGET_DIR`, when
/// set and non-empty, replaces it outright (as `CARGO_TARGET_DIR` does for
/// cargo); a relative value is taken from the working directory.
pub fn target_dir_for(input: Option<&Path>) -> PathBuf {
    if let Some(dir) = std::env::var_os("TN_TARGET_DIR").filter(|dir| !dir.is_empty()) {
        let dir = PathBuf::from(dir);
        if dir.is_absolute() {
            return dir;
        }
        return std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(dir);
    }
    project_root_for(input).join("target")
}

/// Searches the input file's directory and its ancestors for a manifest
/// (project discovery, design §84). Dependency discovery never uses this.
fn find_manifest(start: &Path) -> Option<PathBuf> {
    find_manifest_with_fs(start, &Host)
}

fn find_manifest_with_fs(start: &Path, fs: &dyn FileSystem) -> Option<PathBuf> {
    for dir in start.ancestors() {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let candidate = dir.join(MANIFEST_FILE);
        if fs.is_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn root_directory(root_file: &str) -> PathBuf {
    root_directory_with_fs(root_file, &Host)
}

fn root_directory_with_fs(root_file: &str, fs: &dyn FileSystem) -> PathBuf {
    let dir = Path::new(root_file)
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs.canonicalize(dir)
        .map(plain_path)
        .unwrap_or_else(|_| crate::fs::lexical_path(dir))
}

/// Windows canonicalization returns verbatim `\\?\` paths; store and display
/// plain paths so manifest diagnostics stay readable.
pub(crate) fn plain_path(path: PathBuf) -> PathBuf {
    {
        let text = path.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    path
}

/// A workspace member candidate from the root manifest's `workspaces`
/// patterns, before its manifest is loaded.
struct MemberSeed {
    dir: PathBuf,
    pattern: String,
    span: Option<Span>,
}

/// A workspace pattern is a literal member path or a simple trailing-`*`
/// directory glob (`tools/*`); the glob prefix is the path before the `*`.
enum PatternShape {
    Literal(Vec<String>),
    Glob(Vec<String>),
}

/// Locates the workspace root owning `manifest_path`: the nearest ancestor
/// manifest whose `workspaces` patterns match the member's directory. Returns
/// `None` when the package is not a workspace member.
fn workspace_root_for(manifest_path: &Path) -> Result<Option<PathBuf>, (PathBuf, String)> {
    workspace_root_for_with_fs(manifest_path, &Host)
}

fn workspace_root_for_with_fs(
    manifest_path: &Path,
    fs: &dyn FileSystem,
) -> Result<Option<PathBuf>, (PathBuf, String)> {
    let Some(dir) = manifest_path.parent() else {
        return Ok(None);
    };
    for ancestor in dir.ancestors().skip(1) {
        if ancestor.as_os_str().is_empty() {
            continue;
        }
        let candidate = ancestor.join(MANIFEST_FILE);
        if !fs.is_file(&candidate) {
            continue;
        }
        // CR-pkg-05: an ancestor manifest that exists but cannot be read or
        // parsed might be the workspace root; answering `None` would silently
        // resolve the member as its own one-package graph.
        let text = fs
            .read_to_string(&candidate)
            .map_err(|error| (candidate.clone(), error.to_string()))?;
        let manifest = parse_manifest(SourceId(0), &text).map_err(|diagnostics| {
            (
                candidate.clone(),
                diagnostics
                    .first()
                    .map(|diagnostic| diagnostic.message.clone())
                    .unwrap_or_else(|| "invalid manifest".to_string()),
            )
        })?;
        if manifest.metadata.workspaces.is_empty() {
            continue;
        }
        if manifest
            .metadata
            .workspaces
            .iter()
            .any(|pattern| pattern_matches(ancestor, pattern, dir, fs))
        {
            return Ok(Some(candidate));
        }
    }
    Ok(None)
}

/// Whether `pattern` (relative to `root_dir`) names `member_dir`.
fn pattern_matches(root_dir: &Path, pattern: &str, member_dir: &Path, fs: &dyn FileSystem) -> bool {
    match classify_pattern(pattern) {
        Some(PatternShape::Literal(segments)) => {
            same_dir(&join_segments(root_dir, &segments), member_dir, fs)
        }
        Some(PatternShape::Glob(prefix)) => {
            let base = join_segments(root_dir, &prefix);
            let Ok(entries) = fs.read_dir(&base) else {
                return false;
            };
            entries
                .into_iter()
                .any(|entry| entry.is_dir && same_dir(&entry.path, member_dir, fs))
        }
        None => false,
    }
}

/// Expands the root manifest's `workspaces` patterns into member seeds in a
/// deterministic order (by member-relative path, then pattern). Literal
/// patterns always yield one candidate; a glob yields the matching child
/// directories (none is not an error). Unsupported patterns report **E4418**.
fn discover_members(
    root_dir: &Path,
    patterns: &[String],
    spans: &[Span],
    diagnostics: &mut Vec<Diagnostic>,
    fs: &dyn FileSystem,
) -> Vec<MemberSeed> {
    let mut seeds = Vec::new();
    for (index, pattern) in patterns.iter().enumerate() {
        let span = spans.get(index).copied();
        match classify_pattern(pattern) {
            Some(PatternShape::Literal(segments)) => seeds.push(MemberSeed {
                dir: join_segments(root_dir, &segments),
                pattern: pattern.clone(),
                span,
            }),
            Some(PatternShape::Glob(prefix)) => {
                let Ok(entries) = fs.read_dir(&join_segments(root_dir, &prefix)) else {
                    continue;
                };
                for entry in entries {
                    if entry.is_dir {
                        seeds.push(MemberSeed {
                            dir: entry.path,
                            pattern: pattern.clone(),
                            span,
                        });
                    }
                }
            }
            None => {
                let mut diagnostic = Diagnostic::error(
                    INVALID_WORKSPACE_MEMBER,
                    format!("unsupported workspace pattern `{pattern}`"),
                );
                if let Some(span) = span {
                    diagnostic = diagnostic.with_primary(
                        span,
                        "expected a literal path or a trailing `*` directory glob",
                    );
                }
                diagnostics.push(diagnostic.with_note(Diagnostic::note(
                    "workspace patterns are literal member paths or simple directory globs like `tools/*`",
                )));
            }
        }
    }
    seeds.sort_by(|a, b| {
        relative_text(root_dir, &a.dir)
            .cmp(&relative_text(root_dir, &b.dir))
            .then_with(|| a.pattern.cmp(&b.pattern))
    });
    seeds
}

/// Classifies a workspace pattern. `*` matches one directory level and must be
/// the final segment; `..`-escaping and mid-segment/multiple `*` are rejected.
fn classify_pattern(pattern: &str) -> Option<PatternShape> {
    let segments: Vec<String> = pattern
        .split('/')
        .filter(|segment| !segment.is_empty())
        .map(str::to_string)
        .collect();
    if segments.is_empty() || segments.iter().any(|segment| segment.as_str() == "..") {
        return None;
    }
    let stars = segments
        .iter()
        .filter(|segment| segment.contains('*'))
        .count();
    if stars == 0 {
        return Some(PatternShape::Literal(segments));
    }
    if stars == 1 && segments.last().map(String::as_str) == Some("*") {
        return Some(PatternShape::Glob(segments[..segments.len() - 1].to_vec()));
    }
    None
}

fn join_segments(root: &Path, segments: &[String]) -> PathBuf {
    segments
        .iter()
        .fold(root.to_path_buf(), |path, segment| path.join(segment))
}

fn relative_text(root: &Path, path: &Path) -> String {
    portable(path.strip_prefix(root).unwrap_or(path))
}

fn same_dir(a: &Path, b: &Path, fs: &dyn FileSystem) -> bool {
    match (fs.canonicalize(a), fs.canonicalize(b)) {
        (Ok(a), Ok(b)) => plain_path(a) == plain_path(b),
        _ => a == b,
    }
}

fn member_error(seed: &MemberSeed, message: String) -> Diagnostic {
    let mut diagnostic = Diagnostic::error(INVALID_WORKSPACE_MEMBER, message);
    if let Some(span) = seed.span {
        diagnostic = diagnostic.with_primary(span, "this workspace member could not be resolved");
    }
    diagnostic
}

fn member_duplicate(seed: &MemberSeed, first: &str) -> Diagnostic {
    let mut diagnostic = Diagnostic::error(
        DUPLICATE_WORKSPACE_MEMBER,
        format!(
            "workspace member `{}` resolves to a package already listed",
            seed.pattern
        ),
    );
    if let Some(span) = seed.span {
        diagnostic = diagnostic.with_primary(span, "duplicate workspace member");
    }
    diagnostic.with_note(Diagnostic::note(format!(
        "the member directory was already claimed by pattern `{first}`"
    )))
}

fn file_stem(path: &str) -> String {
    Path::new(path)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("main")
        .to_string()
}

fn synthetic_graph(root: &Path, root_file: &str) -> PackageGraph {
    synthetic_graph_with_fs(root, root_file, &Host)
}

fn synthetic_graph_with_fs(root: &Path, root_file: &str, fs: &dyn FileSystem) -> PackageGraph {
    let metadata = PackageMetadata {
        name: sym(&file_stem(root_file)),
        version: Version::default(),
        description: None,
        license: None,
        repository: None,
        private: false,
        compiler: None,
        files: Vec::new(),
        layer: None,
        // A synthetic package declares nothing: the build-wide switches apply.
        semantics: PackageSemantics::default(),
        tests: crate::manifest::PackageTests::default(),
        workspaces: Vec::new(),
    };
    PackageGraph {
        packages: vec![PackageData {
            id: PackageId(0),
            instance: PackageInstanceId(0),
            metadata,
            root: root.to_path_buf(),
            manifest: None,
            manifest_span: None,
            content_hash: None,
            dependencies: Vec::new(),
        }],
        mode: PackageMode::Synthetic,
        frozen: true,
        owners: OwnerCache::default(),
        snapshot: fs.is_snapshot(),
    }
}

/// Identity key of one resolved instance: canonical name, exact version,
/// canonical source directory, and its source digest. Nothing target- or
/// mode-dependent appears here; the digest is what the lockfile records.
#[derive(Clone, PartialEq, Eq, Hash)]
struct InstanceKey {
    name: Symbol,
    version: Version,
    dir: PathBuf,
    hash: String,
}

struct Builder<'a> {
    sm: &'a mut SourceMap,
    fs: &'a dyn FileSystem,
    diagnostics: Vec<Diagnostic>,
    packages: Vec<PackageData>,
    instances: HashMap<InstanceKey, PackageId>,
}

/// A manifest loaded from disk, with its directory, span, and content digest.
struct ParsedFile {
    metadata: PackageMetadata,
    dependencies: Vec<PackageDependency>,
    workspace_spans: Vec<Span>,
    dir: PathBuf,
    manifest_path: PathBuf,
    manifest_span: Span,
    hash: String,
}

/// Why a manifest could not be loaded.
enum LoadFailure {
    Read(String),
    Hash {
        name: Symbol,
        reason: String,
        span: Span,
    },
    Diagnostics(Vec<Diagnostic>),
}

impl Builder<'_> {
    /// Builds the graph for `manifest_path`: the package itself, its
    /// dependency closure, and — when its metadata lists workspaces — every
    /// discovered member as an independent package. Members are allocated after
    /// the root's dependency closure, in sorted member order, so `PackageId`s
    /// stay deterministic.
    fn build(&mut self, manifest_path: &Path) {
        let Some(root) = self.load_root(manifest_path) else {
            return;
        };
        let root_dir = root.dir.clone();
        let workspaces = root.metadata.workspaces.clone();
        let spans = root.workspace_spans.clone();
        let (id, _) = self.insert(root);
        self.expand_from(id);
        if !workspaces.is_empty() {
            self.build_members(&root_dir, &workspaces, &spans);
        }
    }

    /// Loads the root package's manifest. Root read/parse/hash failures keep
    /// the Phase 44 increment-1 diagnostics (**E4401**).
    fn load_root(&mut self, manifest_path: &Path) -> Option<ParsedFile> {
        match self.parse_file(manifest_path) {
            Ok(file) => Some(file),
            Err(LoadFailure::Diagnostics(diagnostics)) => {
                self.diagnostics.extend(diagnostics);
                None
            }
            Err(LoadFailure::Read(reason)) => {
                self.diagnostics.push(
                    Diagnostic::error(
                        INVALID_METADATA,
                        format!(
                            "cannot read package metadata `{}`: {reason}",
                            manifest_path.display()
                        ),
                    )
                    .with_note(Diagnostic::note("the input's package could not be loaded")),
                );
                None
            }
            Err(LoadFailure::Hash { name, reason, span }) => {
                self.diagnostics.push(
                    Diagnostic::error(
                        INVALID_METADATA,
                        format!("cannot hash package source for `{name}`"),
                    )
                    .with_primary(span, reason)
                    .with_note(Diagnostic::note("the package source could not be read")),
                );
                None
            }
        }
    }

    /// Discovers the root's workspace members and adds each as an independent
    /// package. A member that is missing, is not a directory, or lacks a
    /// manifest is **E4418**; a directory claimed twice is **E4419**.
    fn build_members(&mut self, root_dir: &Path, patterns: &[String], spans: &[Span]) {
        let seeds = discover_members(root_dir, patterns, spans, &mut self.diagnostics, self.fs);
        let mut seen: HashMap<PathBuf, String> = HashMap::new();
        if let Ok(root) = self.fs.canonicalize(root_dir).map(plain_path) {
            seen.insert(root, ".".to_string());
        }
        for seed in seeds {
            let canonical = match self.fs.canonicalize(&seed.dir) {
                Ok(path) => plain_path(path),
                Err(_) => {
                    self.diagnostics.push(member_error(
                        &seed,
                        format!("workspace member `{}` does not exist", seed.pattern),
                    ));
                    continue;
                }
            };
            if !self.fs.is_dir(&canonical) {
                self.diagnostics.push(member_error(
                    &seed,
                    format!("workspace member `{}` is not a directory", seed.pattern),
                ));
                continue;
            }
            if let Some(first) = seen.get(&canonical) {
                let duplicate = member_duplicate(&seed, first);
                self.diagnostics.push(duplicate);
                continue;
            }
            seen.insert(canonical.clone(), seed.pattern.clone());
            let manifest_path = canonical.join(MANIFEST_FILE);
            if !self.fs.is_file(&manifest_path) {
                self.diagnostics.push(member_error(
                    &seed,
                    format!(
                        "workspace member `{}` has no `package.tn.json`",
                        seed.pattern
                    ),
                ));
                continue;
            }
            if let Some(file) = self.load_member(&manifest_path, &seed) {
                let (id, is_new) = self.insert(file);
                if is_new {
                    self.expand_from(id);
                }
            }
        }
    }

    /// Loads one member manifest. Unreadable/malformed members report
    /// **E4418** (or the parser's **E4401** for malformed JSON).
    fn load_member(&mut self, manifest_path: &Path, seed: &MemberSeed) -> Option<ParsedFile> {
        match self.parse_file(manifest_path) {
            Ok(file) => Some(file),
            Err(LoadFailure::Diagnostics(diagnostics)) => {
                self.diagnostics.extend(diagnostics);
                None
            }
            Err(LoadFailure::Read(reason)) | Err(LoadFailure::Hash { reason, .. }) => {
                self.diagnostics.push(member_error(
                    seed,
                    format!(
                        "workspace member `{}` could not be loaded: {reason}",
                        seed.pattern
                    ),
                ));
                None
            }
        }
    }

    /// Reads, parses, and hashes one manifest. The manifest's own directory is
    /// the package root.
    fn parse_file(&mut self, manifest_path: &Path) -> Result<ParsedFile, LoadFailure> {
        let text = self
            .fs
            .read_to_string(manifest_path)
            .map_err(|error| LoadFailure::Read(error.to_string()))?;
        let src = self
            .sm
            .add(manifest_path.to_string_lossy().into_owned(), text.clone());
        let manifest_span = Span::new(src, BytePos(0), BytePos(text.len() as u32));
        let manifest = parse_manifest(src, &text).map_err(LoadFailure::Diagnostics)?;
        let dir = manifest_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        let hash = package_hash_with_fs(&dir, self.fs).map_err(|reason| LoadFailure::Hash {
            name: manifest.metadata.name.clone(),
            reason,
            span: manifest_span,
        })?;
        Ok(ParsedFile {
            metadata: manifest.metadata,
            dependencies: manifest.dependencies,
            workspace_spans: manifest.workspace_spans,
            dir,
            manifest_path: manifest_path.to_path_buf(),
            manifest_span,
            hash,
        })
    }

    /// Allocates a loaded package unless an identical instance (same canonical
    /// name, version, directory, and content hash) already exists, in which
    /// case the existing `PackageId` is reused.
    fn insert(&mut self, file: ParsedFile) -> (PackageId, bool) {
        let key = InstanceKey {
            name: file.metadata.name.clone(),
            version: file.metadata.version.clone(),
            dir: file.dir.clone(),
            hash: file.hash.clone(),
        };
        if let Some(existing) = self.instances.get(&key).copied() {
            return (existing, false);
        }
        let id = self.alloc(
            file.metadata,
            file.dir,
            Some(file.manifest_path),
            Some(file.manifest_span),
            Some(file.hash),
            file.dependencies,
        );
        self.instances.insert(key, id);
        (id, true)
    }

    /// Resolves `id`'s dependency closure breadth-first, so `PackageId`s are
    /// stable for identical inputs.
    fn expand_from(&mut self, id: PackageId) {
        let mut queue = VecDeque::from([id]);
        while let Some(next) = queue.pop_front() {
            self.expand(next, &mut queue);
        }
    }

    /// Resolves every declared dependency of `id` in deterministic order and
    /// queues newly discovered packages (breadth-first, so `PackageId`s are
    /// stable for identical inputs).
    fn expand(&mut self, id: PackageId, queue: &mut VecDeque<PackageId>) {
        let count = self.packages[id.0 as usize].dependencies.len();
        for index in 0..count {
            let dep = self.packages[id.0 as usize].dependencies[index].clone();
            let declaring_dir = self.packages[id.0 as usize].root.clone();
            let resolved = self.resolve_dependency(&dep, &declaring_dir, queue);
            self.packages[id.0 as usize].dependencies[index].resolved = resolved;
        }
    }

    fn resolve_dependency(
        &mut self,
        dep: &PackageDependency,
        declaring_dir: &Path,
        queue: &mut VecDeque<PackageId>,
    ) -> Option<PackageId> {
        match &dep.source {
            Some(DependencySource::Path(relative)) => {
                self.resolve_path_dependency(dep, relative, declaring_dir, queue)
            }
            Some(DependencySource::Workspace) => {
                self.diagnostics.push(
                    Diagnostic::error(
                        RESOLUTION_FAILED,
                        format!(
                            "dependency `{}` uses a workspace source, which is not resolved yet",
                            dep.local_name
                        ),
                    )
                    .with_primary(dep.span, "workspace member resolution is deferred")
                    .with_note(Diagnostic::note(
                        "workspace discovery arrives with the workspace increment",
                    )),
                );
                None
            }
            None => {
                self.diagnostics.push(
                    Diagnostic::error(
                        RESOLUTION_FAILED,
                        format!("dependency `{}` has no source", dep.local_name),
                    )
                    .with_primary(
                        dep.span,
                        "only `path` dependencies resolve in this increment",
                    )
                    .with_note(Diagnostic::note(
                        "registry sources are not implemented; declare `path` for the dependency",
                    )),
                );
                None
            }
        }
    }

    fn resolve_path_dependency(
        &mut self,
        dep: &PackageDependency,
        relative: &Path,
        declaring_dir: &Path,
        queue: &mut VecDeque<PackageId>,
    ) -> Option<PackageId> {
        let joined = declaring_dir.join(relative);
        let Ok(dir) = self.fs.canonicalize(&joined).map(plain_path) else {
            self.diagnostics.push(source_unavailable(
                dep,
                &joined,
                "the dependency directory does not exist or cannot be accessed",
            ));
            return None;
        };
        let manifest_path = dir.join(MANIFEST_FILE);
        if !self.fs.is_file(&manifest_path) {
            self.diagnostics.push(source_unavailable(
                dep,
                &manifest_path,
                "the dependency directory has no `package.tn.json`",
            ));
            return None;
        }
        let text = match self.fs.read_to_string(&manifest_path) {
            Ok(text) => text,
            Err(error) => {
                self.diagnostics.push(
                    source_unavailable(dep, &manifest_path, "the manifest cannot be read")
                        .with_note(Diagnostic::note(error.to_string())),
                );
                return None;
            }
        };
        let src = self
            .sm
            .add(manifest_path.to_string_lossy().into_owned(), text.clone());
        let manifest_span = Span::new(src, BytePos(0), BytePos(text.len() as u32));
        let manifest = match parse_manifest(src, &text) {
            Ok(manifest) => manifest,
            Err(diagnostics) => {
                self.diagnostics.extend(diagnostics);
                return None;
            }
        };

        if manifest.metadata.name != dep.package {
            self.diagnostics.push(
                Diagnostic::error(
                    RESOLUTION_FAILED,
                    format!(
                        "dependency `{}` points to package `{}`, but `{}` was declared",
                        dep.local_name, manifest.metadata.name, dep.package
                    ),
                )
                .with_primary(
                    dep.span,
                    "the resolved package does not match the declared requirement",
                )
                .with_note(Diagnostic::note(format!(
                    "resolved from `{}`",
                    manifest_path.display()
                ))),
            );
            return None;
        }
        if let Some(requirement) = &dep.requirement {
            if !requirement.matches(&manifest.metadata.version) {
                self.diagnostics.push(
                    Diagnostic::error(
                        RESOLUTION_FAILED,
                        format!(
                            "dependency `{}` requires `{}`, but `{}` resolves to version {}",
                            dep.local_name, requirement, dep.package, manifest.metadata.version
                        ),
                    )
                    .with_primary(
                        dep.span,
                        "the resolved version does not satisfy the requirement",
                    )
                    .with_note(Diagnostic::note(format!(
                        "resolved from `{}`",
                        manifest_path.display()
                    ))),
                );
                return None;
            }
        }

        let hash = match package_hash_with_fs(&dir, self.fs) {
            Ok(hash) => hash,
            Err(reason) => {
                self.diagnostics.push(
                    source_unavailable(dep, &dir, "the dependency source cannot be read")
                        .with_note(Diagnostic::note(reason)),
                );
                return None;
            }
        };
        let key = InstanceKey {
            name: manifest.metadata.name.clone(),
            version: manifest.metadata.version.clone(),
            dir: dir.clone(),
            hash: hash.clone(),
        };
        if let Some(existing) = self.instances.get(&key).copied() {
            return Some(existing);
        }
        let id = self.alloc(
            manifest.metadata,
            dir,
            Some(manifest_path),
            Some(manifest_span),
            Some(hash),
            manifest.dependencies,
        );
        self.instances.insert(key, id);
        queue.push_back(id);
        Some(id)
    }

    fn alloc(
        &mut self,
        metadata: PackageMetadata,
        root: PathBuf,
        manifest: Option<PathBuf>,
        manifest_span: Option<Span>,
        content_hash: Option<String>,
        dependencies: Vec<PackageDependency>,
    ) -> PackageId {
        let id = PackageId(self.packages.len() as u32);
        let instance = PackageInstanceId(self.packages.len() as u32);
        self.packages.push(PackageData {
            id,
            instance,
            metadata,
            root,
            manifest,
            manifest_span,
            content_hash,
            dependencies,
        });
        id
    }

    /// Rejects package dependency cycles (design §61) with the chain that
    /// closes each cycle. Runs after the graph is fully built; edges whose
    /// source failed to resolve do not participate.
    fn detect_cycles(&mut self) {
        let count = self.packages.len();
        let mut colors = vec![Color::White; count];
        let mut stack = Vec::new();
        for start in 0..count {
            if colors[start] == Color::White {
                visit_cycles(
                    &self.packages,
                    start,
                    &mut colors,
                    &mut stack,
                    &mut self.diagnostics,
                );
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Color {
    White,
    Gray,
    Black,
}

fn visit_cycles(
    packages: &[PackageData],
    id: usize,
    colors: &mut [Color],
    stack: &mut Vec<usize>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    colors[id] = Color::Gray;
    stack.push(id);
    for dep in &packages[id].dependencies {
        let Some(target) = dep.resolved else {
            continue;
        };
        let target = target.0 as usize;
        match colors[target] {
            Color::Gray => {
                let start = stack.iter().position(|node| *node == target).unwrap_or(0);
                let mut chain: Vec<String> = stack[start..]
                    .iter()
                    .map(|node| packages[*node].display_name())
                    .collect();
                chain.push(packages[target].display_name());
                diagnostics.push(
                    Diagnostic::error(
                        DEPENDENCY_CYCLE,
                        format!("package dependency cycle detected: {}", chain.join(" -> ")),
                    )
                    .with_primary(dep.span, "this dependency closes the cycle")
                    .with_note(Diagnostic::note(
                        "package and action graphs must be acyclic (Phase 44 §61)",
                    )),
                );
            }
            Color::White => visit_cycles(packages, target, colors, stack, diagnostics),
            Color::Black => {}
        }
    }
    stack.pop();
    colors[id] = Color::Black;
}

fn source_unavailable(dep: &PackageDependency, searched: &Path, reason: &str) -> Diagnostic {
    Diagnostic::error(
        SOURCE_UNAVAILABLE,
        format!("dependency `{}` source is unavailable", dep.local_name),
    )
    .with_primary(dep.span, reason.to_string())
    .with_note(Diagnostic::note(format!(
        "searched: {}",
        searched.display()
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{
        DependencyClass, INCOMPATIBLE_COMPILER, INVALID_PACKAGE_NAME, INVALID_VERSION,
    };
    use std::fs;

    fn workspace_target() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("target")
    }

    fn make_tree(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = workspace_target()
            .join("tn_tests")
            .join("phase44")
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

    fn resolve_tree(name: &str, root: &str, files: &[(&str, &str)]) -> PackageResolution {
        let dir = make_tree(name, files);
        let mut sm = SourceMap::new();
        let root_file = dir.join(root);
        resolve(&mut sm, &root_file.to_string_lossy(), false)
    }

    fn codes(resolution: &PackageResolution) -> Vec<String> {
        resolution
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code.clone())
            .collect()
    }

    fn has(resolution: &PackageResolution, code: &str) -> bool {
        codes(resolution).iter().any(|candidate| candidate == code)
    }

    fn message(resolution: &PackageResolution, code: &str) -> String {
        resolution
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.code == code)
            .map(|diagnostic| diagnostic.message.clone())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn labels(resolution: &PackageResolution, code: &str) -> String {
        resolution
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.code == code)
            .flat_map(|diagnostic| diagnostic.labels.iter())
            .filter_map(|label| label.text.clone())
            .collect::<Vec<_>>()
            .join("\n")
    }

    const APP_MANIFEST: &str = r#"{ "name": "app", "version": "0.2.0",
        "dependencies": { "lib": { "path": "../lib", "version": "^0.1.0" } } }"#;
    const LIB_MANIFEST: &str = r#"{ "name": "lib", "version": "0.1.0" }"#;

    #[test]
    fn parses_all_metadata_fields() {
        let resolution = resolve_tree(
            "valid_fields",
            "main.tn",
            &[
                ("main.tn", ""),
                (
                    "package.tn.json",
                    r#"{
  "name": "@example/physics",
  "version": "1.4.2-beta.1+build.7",
  "description": "fixture",
  "license": "MIT",
  "repository": "https://example.invalid/physics",
  "private": true,
  "compiler": ">=0.0.0",
  "files": ["src", "README.md"],
  "workspaces": ["crates/*"]
}"#,
                ),
            ],
        );
        assert!(
            resolution.diagnostics.is_empty(),
            "{:?}",
            codes(&resolution)
        );
        let root = resolution.graph.get(resolution.graph.root());
        assert_eq!(root.metadata.name.as_ref(), "@example/physics");
        assert_eq!(root.metadata.version.to_string(), "1.4.2-beta.1+build.7");
        assert_eq!(root.metadata.description.as_deref(), Some("fixture"));
        assert_eq!(root.metadata.license.as_deref(), Some("MIT"));
        assert_eq!(
            root.metadata.repository.as_deref(),
            Some("https://example.invalid/physics")
        );
        assert!(root.metadata.compiler.is_some());
        assert!(root.metadata.private);
        assert_eq!(
            root.metadata.files,
            vec!["src".to_string(), "README.md".to_string()]
        );
        assert_eq!(root.metadata.workspaces, vec!["crates/*".to_string()]);
        assert_eq!(resolution.graph.mode(), PackageMode::Manifest);
        assert!(!resolution.graph.is_synthetic());
        assert!(resolution.graph.is_frozen());
    }

    #[test]
    fn malformed_json_reports_e4401() {
        let resolution = resolve_tree(
            "bad_json",
            "main.tn",
            &[("main.tn", ""), ("package.tn.json", "{ \"name\": \"a\", ")],
        );
        assert!(
            has(&resolution, INVALID_METADATA),
            "{:?}",
            codes(&resolution)
        );
        // The graph always keeps a valid root node.
        assert!(!resolution.graph.is_empty());
        assert_eq!(resolution.graph.root(), PackageId(0));
        let _ = resolution.graph.get(resolution.graph.root());
    }

    #[test]
    fn deeply_nested_json_is_rejected() {
        let text = format!("{}0{}", "[".repeat(512), "]".repeat(512));
        let error = crate::manifest::json::parse(&text).expect_err("deep nesting rejected");
        assert!(error.message.contains("nesting"), "{error:?}");
    }

    #[test]
    fn missing_name_and_version_report_e4401() {
        let resolution = resolve_tree(
            "missing_fields",
            "main.tn",
            &[
                ("main.tn", ""),
                ("package.tn.json", r#"{ "description": "x" }"#),
            ],
        );
        assert_eq!(codes(&resolution), vec![INVALID_METADATA, INVALID_METADATA]);
        assert!(message(&resolution, INVALID_METADATA).contains("`name`"));
    }

    #[test]
    fn wrong_field_types_report_e4401() {
        let cases = [
            r#"{ "name": 3, "version": "0.1.0" }"#,
            r#"{ "name": "app", "version": "0.1.0", "private": "yes" }"#,
            r#"{ "name": "app", "version": "0.1.0", "files": "src" }"#,
            r#"{ "name": "app", "version": "0.1.0", "dependencies": [] }"#,
            r#"{ "name": "app", "version": "0.1.0", "dependencies": { "lib": 3 } }"#,
        ];
        for (index, manifest) in cases.iter().enumerate() {
            let resolution = resolve_tree(
                &format!("wrong_type_{index}"),
                "main.tn",
                &[("main.tn", ""), ("package.tn.json", manifest)],
            );
            assert_eq!(
                codes(&resolution),
                vec![INVALID_METADATA],
                "case {index}: {manifest}"
            );
        }
    }

    #[test]
    fn unknown_fields_report_e4401() {
        let resolution = resolve_tree(
            "unknown_fields",
            "main.tn",
            &[
                ("main.tn", ""),
                (
                    "package.tn.json",
                    r#"{ "name": "app", "version": "0.1.0", "scripts": { "build": "x" } }"#,
                ),
            ],
        );
        assert!(has(&resolution, INVALID_METADATA));
        assert!(message(&resolution, INVALID_METADATA).contains("scripts"));
    }

    #[test]
    fn duplicate_fields_report_e4401() {
        let resolution = resolve_tree(
            "duplicate_fields",
            "main.tn",
            &[
                ("main.tn", ""),
                (
                    "package.tn.json",
                    r#"{ "name": "app", "name": "other", "version": "0.1.0" }"#,
                ),
            ],
        );
        assert!(has(&resolution, INVALID_METADATA));
        assert!(message(&resolution, INVALID_METADATA).contains("duplicate"));
    }

    #[test]
    fn invalid_package_names_report_e4402() {
        for name in ["Bad Name", "@scope", "@/name", "@scope/", "physics/extra"] {
            let manifest = format!(r#"{{ "name": "{name}", "version": "0.1.0" }}"#);
            let resolution = resolve_tree(
                &format!("bad_name_{}", name.replace(['@', '/', ' '], "_")),
                "main.tn",
                &[("main.tn", ""), ("package.tn.json", &manifest)],
            );
            assert_eq!(codes(&resolution), vec![INVALID_PACKAGE_NAME], "{name}");
        }
    }

    #[test]
    fn invalid_versions_report_e4403() {
        for version in ["1.2", "1.2.3.4", "x.y.z", "01.0.0", "1.0.0-", "1.0.0+"] {
            let manifest = format!(r#"{{ "name": "app", "version": "{version}" }}"#);
            let resolution = resolve_tree(
                &format!("bad_version_{}", version.replace(['.', '+'], "_")),
                "main.tn",
                &[("main.tn", ""), ("package.tn.json", &manifest)],
            );
            assert_eq!(codes(&resolution), vec![INVALID_VERSION], "{version}");
        }
    }

    #[test]
    fn incompatible_compiler_reports_e4404() {
        let resolution = resolve_tree(
            "bad_compiler",
            "main.tn",
            &[
                ("main.tn", ""),
                (
                    "package.tn.json",
                    r#"{ "name": "app", "version": "0.1.0", "compiler": ">=99.0.0" }"#,
                ),
            ],
        );
        assert!(
            has(&resolution, INCOMPATIBLE_COMPILER),
            "{:?}",
            codes(&resolution)
        );
    }

    #[test]
    fn satisfied_compiler_requirement_is_accepted() {
        let resolution = resolve_tree(
            "good_compiler",
            "main.tn",
            &[
                ("main.tn", ""),
                (
                    "package.tn.json",
                    r#"{ "name": "app", "version": "0.1.0", "compiler": ">=0.0.0, <99.0.0" }"#,
                ),
            ],
        );
        assert!(
            resolution.diagnostics.is_empty(),
            "{:?}",
            codes(&resolution)
        );
    }

    #[test]
    fn path_dependency_builds_chain() {
        let resolution = resolve_tree(
            "path_chain",
            "app/main.tn",
            &[
                ("app/main.tn", ""),
                ("app/package.tn.json", APP_MANIFEST),
                ("lib/package.tn.json", LIB_MANIFEST),
            ],
        );
        assert!(
            resolution.diagnostics.is_empty(),
            "{:?}",
            codes(&resolution)
        );
        assert_eq!(resolution.graph.len(), 2);
        let root = resolution.graph.get(resolution.graph.root());
        assert_eq!(root.dependencies.len(), 1);
        let dep = &root.dependencies[0];
        assert_eq!(dep.local_name.as_ref(), "lib");
        assert_eq!(dep.class, DependencyClass::Normal);
        let target = dep.resolved.expect("resolved dependency");
        assert_eq!(resolution.graph.get(target).metadata.name.as_ref(), "lib");
        assert_eq!(resolution.graph.get(target).instance.0, 1);
        assert!(resolution.graph.is_frozen());
    }

    #[test]
    fn missing_dependency_directory_reports_e4406() {
        let resolution = resolve_tree(
            "missing_dir",
            "app/main.tn",
            &[
                ("app/main.tn", ""),
                (
                    "app/package.tn.json",
                    r#"{ "name": "app", "version": "0.2.0",
                        "dependencies": { "lib": { "path": "../missing" } } }"#,
                ),
            ],
        );
        assert!(
            has(&resolution, SOURCE_UNAVAILABLE),
            "{:?}",
            codes(&resolution)
        );
    }

    #[test]
    fn dependency_without_manifest_reports_e4406() {
        let resolution = resolve_tree(
            "no_child_manifest",
            "app/main.tn",
            &[
                ("app/main.tn", ""),
                (
                    "app/package.tn.json",
                    r#"{ "name": "app", "version": "0.2.0",
                        "dependencies": { "lib": { "path": "../empty" } } }"#,
                ),
                ("empty/keep.txt", ""),
            ],
        );
        assert!(
            has(&resolution, SOURCE_UNAVAILABLE),
            "{:?}",
            codes(&resolution)
        );
        assert!(labels(&resolution, SOURCE_UNAVAILABLE).contains("package.tn.json"));
    }

    #[test]
    fn version_mismatch_reports_e4405() {
        let resolution = resolve_tree(
            "version_mismatch",
            "app/main.tn",
            &[
                ("app/main.tn", ""),
                (
                    "app/package.tn.json",
                    r#"{ "name": "app", "version": "0.2.0",
                        "dependencies": { "lib": { "path": "../lib", "version": "^2.0.0" } } }"#,
                ),
                ("lib/package.tn.json", LIB_MANIFEST),
            ],
        );
        assert!(
            has(&resolution, RESOLUTION_FAILED),
            "{:?}",
            codes(&resolution)
        );
        assert!(message(&resolution, RESOLUTION_FAILED).contains("^2.0.0"));
    }

    #[test]
    fn package_name_mismatch_reports_e4405() {
        let resolution = resolve_tree(
            "name_mismatch",
            "app/main.tn",
            &[
                ("app/main.tn", ""),
                ("app/package.tn.json", APP_MANIFEST),
                (
                    "lib/package.tn.json",
                    r#"{ "name": "other", "version": "0.1.0" }"#,
                ),
            ],
        );
        assert!(
            has(&resolution, RESOLUTION_FAILED),
            "{:?}",
            codes(&resolution)
        );
    }

    #[test]
    fn workspace_source_reports_e4405() {
        let resolution = resolve_tree(
            "workspace_dep",
            "app/main.tn",
            &[
                ("app/main.tn", ""),
                (
                    "app/package.tn.json",
                    r#"{ "name": "app", "version": "0.2.0",
                        "dependencies": { "lib": { "workspace": true } } }"#,
                ),
            ],
        );
        assert!(
            has(&resolution, RESOLUTION_FAILED),
            "{:?}",
            codes(&resolution)
        );
    }

    #[test]
    fn dependency_without_source_reports_e4405() {
        let resolution = resolve_tree(
            "no_source",
            "app/main.tn",
            &[
                ("app/main.tn", ""),
                (
                    "app/package.tn.json",
                    r#"{ "name": "app", "version": "0.2.0",
                        "dependencies": { "lib": "^1.0.0" } }"#,
                ),
            ],
        );
        assert!(
            has(&resolution, RESOLUTION_FAILED),
            "{:?}",
            codes(&resolution)
        );
    }

    #[test]
    fn package_cycle_reports_e4407_with_chain() {
        let resolution = resolve_tree(
            "cycle",
            "a/main.tn",
            &[
                ("a/main.tn", ""),
                (
                    "a/package.tn.json",
                    r#"{ "name": "a", "version": "0.1.0",
                        "dependencies": { "b": { "path": "../b" } } }"#,
                ),
                (
                    "b/package.tn.json",
                    r#"{ "name": "b", "version": "0.1.0",
                        "dependencies": { "a": { "path": "../a" } } }"#,
                ),
            ],
        );
        assert!(
            has(&resolution, DEPENDENCY_CYCLE),
            "{:?}",
            codes(&resolution)
        );
        let chain = message(&resolution, DEPENDENCY_CYCLE);
        assert!(chain.contains("a@0.1.0 -> b@0.1.0 -> a@0.1.0"), "{chain}");
    }

    #[test]
    fn self_dependency_reports_e4407() {
        let resolution = resolve_tree(
            "self_cycle",
            "a/main.tn",
            &[
                ("a/main.tn", ""),
                (
                    "a/package.tn.json",
                    r#"{ "name": "a", "version": "0.1.0",
                        "dependencies": { "a": { "path": "." } } }"#,
                ),
            ],
        );
        assert!(
            has(&resolution, DEPENDENCY_CYCLE),
            "{:?}",
            codes(&resolution)
        );
        assert!(message(&resolution, DEPENDENCY_CYCLE).contains("a@0.1.0 -> a@0.1.0"));
    }

    #[test]
    fn diamond_dependency_shares_one_instance() {
        let resolution = resolve_tree(
            "diamond",
            "app/main.tn",
            &[
                ("app/main.tn", ""),
                (
                    "app/package.tn.json",
                    r#"{ "name": "app", "version": "0.1.0",
                        "dependencies": {
                            "b": { "path": "../b" },
                            "c": { "path": "../c" }
                        } }"#,
                ),
                (
                    "b/package.tn.json",
                    r#"{ "name": "b", "version": "0.1.0",
                        "dependencies": { "d": { "path": "../d" } } }"#,
                ),
                (
                    "c/package.tn.json",
                    r#"{ "name": "c", "version": "0.1.0",
                        "dependencies": { "d": { "path": "../d" } } }"#,
                ),
                (
                    "d/package.tn.json",
                    r#"{ "name": "d", "version": "0.1.0" }"#,
                ),
            ],
        );
        assert!(
            resolution.diagnostics.is_empty(),
            "{:?}",
            codes(&resolution)
        );
        assert_eq!(resolution.graph.len(), 4);
        let root = resolution.graph.get(resolution.graph.root());
        let b = root.dependencies[0].resolved.expect("b");
        let c = root.dependencies[1].resolved.expect("c");
        assert_eq!(resolution.graph.get(b).metadata.name.as_ref(), "b");
        assert_eq!(resolution.graph.get(c).metadata.name.as_ref(), "c");
        let d_from_b = resolution.graph.get(b).dependencies[0].resolved.expect("d");
        let d_from_c = resolution.graph.get(c).dependencies[0].resolved.expect("d");
        assert_eq!(d_from_b, d_from_c);
        assert_eq!(resolution.graph.get(d_from_b).metadata.name.as_ref(), "d");
    }

    #[test]
    fn same_name_and_version_from_different_sources_are_distinct() {
        let resolution = resolve_tree(
            "distinct_sources",
            "app/main.tn",
            &[
                ("app/main.tn", ""),
                (
                    "app/package.tn.json",
                    r#"{ "name": "app", "version": "0.1.0",
                        "dependencies": {
                            "a": { "path": "../copy_a", "package": "lib" },
                            "b": { "path": "../copy_b", "package": "lib" }
                        } }"#,
                ),
                ("copy_a/package.tn.json", LIB_MANIFEST),
                ("copy_b/package.tn.json", LIB_MANIFEST),
            ],
        );
        assert!(
            resolution.diagnostics.is_empty(),
            "{:?}",
            codes(&resolution)
        );
        assert_eq!(resolution.graph.len(), 3);
        let root = resolution.graph.get(resolution.graph.root());
        let a = root.dependencies[0].resolved.expect("a");
        let b = root.dependencies[1].resolved.expect("b");
        assert_ne!(a, b);
        let a = resolution.graph.get(a);
        let b = resolution.graph.get(b);
        assert_eq!(a.metadata.name, b.metadata.name);
        assert_eq!(a.metadata.version, b.metadata.version);
        assert_ne!(a.instance, b.instance);
    }

    #[test]
    fn dependency_classes_are_ordered_deterministically() {
        let resolution = resolve_tree(
            "class_order",
            "app/main.tn",
            &[
                ("app/main.tn", ""),
                (
                    "app/package.tn.json",
                    r#"{ "name": "app", "version": "0.1.0",
                        "buildDependencies": { "k": { "path": "../lib", "package": "lib" } },
                        "devDependencies": { "m": { "path": "../lib", "package": "lib" } },
                        "dependencies": {
                            "z": { "path": "../lib", "package": "lib" },
                            "a": { "path": "../lib", "package": "lib" }
                        } }"#,
                ),
                ("lib/package.tn.json", LIB_MANIFEST),
            ],
        );
        assert!(
            resolution.diagnostics.is_empty(),
            "{:?}",
            codes(&resolution)
        );
        let root = resolution.graph.get(resolution.graph.root());
        let order: Vec<(DependencyClass, String)> = root
            .dependencies
            .iter()
            .map(|dep| (dep.class, dep.local_name.to_string()))
            .collect();
        assert_eq!(
            order,
            vec![
                (DependencyClass::Normal, "a".to_string()),
                (DependencyClass::Normal, "z".to_string()),
                (DependencyClass::Dev, "m".to_string()),
                (DependencyClass::Build, "k".to_string()),
            ]
        );
    }

    #[test]
    fn invalid_dependency_binding_reports_e4402() {
        let resolution = resolve_tree(
            "bad_binding",
            "app/main.tn",
            &[
                ("app/main.tn", ""),
                (
                    "app/package.tn.json",
                    r#"{ "name": "app", "version": "0.1.0",
                        "dependencies": { "bad-name": "^1.0.0" } }"#,
                ),
            ],
        );
        assert!(
            has(&resolution, INVALID_PACKAGE_NAME),
            "{:?}",
            codes(&resolution)
        );
    }

    #[test]
    fn missing_manifest_is_synthetic() {
        let resolution = resolve_tree(
            "no_manifest",
            "main.tn",
            &[("main.tn", ""), ("sibling.tn", "")],
        );
        assert!(resolution.diagnostics.is_empty());
        assert!(resolution.graph.is_synthetic());
        assert_eq!(resolution.graph.len(), 1);
        let root = resolution.graph.get(resolution.graph.root());
        assert_eq!(root.metadata.name.as_ref(), "main");
        assert!(root.manifest.is_none());
        assert!(root.dependencies.is_empty());
    }

    #[test]
    fn graph_is_deterministic() {
        let files: &[(&str, &str)] = &[
            ("app/main.tn", ""),
            (
                "app/package.tn.json",
                r#"{ "name": "app", "version": "0.1.0",
                    "dependencies": {
                        "c": { "path": "../c" },
                        "b": { "path": "../b" }
                    } }"#,
            ),
            (
                "b/package.tn.json",
                r#"{ "name": "b", "version": "0.1.0",
                    "dependencies": { "d": { "path": "../d" } } }"#,
            ),
            (
                "c/package.tn.json",
                r#"{ "name": "c", "version": "0.1.0",
                    "dependencies": { "d": { "path": "../d" } } }"#,
            ),
            (
                "d/package.tn.json",
                r#"{ "name": "d", "version": "0.1.0" }"#,
            ),
        ];
        let first = resolve_tree("determinism_a", "app/main.tn", files);
        let second = resolve_tree("determinism_b", "app/main.tn", files);
        let summarize = |resolution: &PackageResolution| {
            resolution
                .graph
                .iter()
                .map(|package| {
                    (
                        package.id.0,
                        package.instance.0,
                        package.metadata.name.to_string(),
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(summarize(&first), summarize(&second));
        assert_eq!(summarize(&first).len(), 4);
    }

    const WS_ROOT: &str = r#"{ "name": "ws", "version": "0.1.0", "private": true,
        "workspaces": ["app", "tools/*"] }"#;
    const WS_APP: &str = r#"{ "name": "app", "version": "0.1.0" }"#;
    const WS_TOOL_A: &str = r#"{ "name": "tool-a", "version": "0.1.0" }"#;
    const WS_TOOL_B: &str = r#"{ "name": "tool-b", "version": "0.1.0" }"#;

    fn workspace_files() -> Vec<(&'static str, &'static str)> {
        vec![
            ("ws/main.tn", ""),
            ("ws/package.tn.json", WS_ROOT),
            ("ws/app/main.tn", ""),
            ("ws/app/package.tn.json", WS_APP),
            ("ws/tools/a/main.tn", ""),
            ("ws/tools/a/package.tn.json", WS_TOOL_A),
            ("ws/tools/b/main.tn", ""),
            ("ws/tools/b/package.tn.json", WS_TOOL_B),
        ]
    }

    fn names(resolution: &PackageResolution) -> Vec<String> {
        resolution
            .graph
            .iter()
            .map(|package| package.metadata.name.to_string())
            .collect()
    }

    #[test]
    fn workspace_discovers_literal_and_glob_members() {
        let resolution = resolve_tree("ws_members", "ws/main.tn", &workspace_files());
        assert!(
            resolution.diagnostics.is_empty(),
            "{:?}",
            codes(&resolution)
        );
        assert_eq!(resolution.graph.len(), 4);
        assert_eq!(names(&resolution), vec!["ws", "app", "tool-a", "tool-b"]);
        let root = resolution.graph.get(resolution.graph.root());
        assert_eq!(root.metadata.name.as_ref(), "ws");
        assert!(root.dependencies.is_empty());
        let app = resolution
            .graph
            .iter()
            .find(|package| package.metadata.name.as_ref() == "app")
            .expect("app member");
        assert_eq!(
            resolution.graph.package_for_path(&app.root.join("main.tn")),
            Some(app.id)
        );
    }

    #[test]
    fn workspace_members_are_independent_packages() {
        let resolution = resolve_tree("ws_independent", "ws/main.tn", &workspace_files());
        assert!(
            resolution.diagnostics.is_empty(),
            "{:?}",
            codes(&resolution)
        );
        assert_eq!(
            resolution
                .graph
                .iter()
                .map(|package| package.id)
                .collect::<Vec<_>>(),
            vec![PackageId(0), PackageId(1), PackageId(2), PackageId(3)]
        );
        assert_eq!(
            resolution
                .graph
                .iter()
                .map(|package| package.instance)
                .collect::<Vec<_>>(),
            vec![
                PackageInstanceId(0),
                PackageInstanceId(1),
                PackageInstanceId(2),
                PackageInstanceId(3),
            ]
        );
        for package in resolution.graph.iter() {
            assert!(package.dependencies.is_empty());
        }
    }

    #[test]
    fn workspace_discovery_is_deterministic() {
        let first = resolve_tree("ws_stable_a", "ws/main.tn", &workspace_files());
        let second = resolve_tree("ws_stable_b", "ws/main.tn", &workspace_files());
        let summarize = |resolution: &PackageResolution| {
            resolution
                .graph
                .iter()
                .map(|package| {
                    (
                        package.id.0,
                        package.instance.0,
                        package.metadata.name.to_string(),
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(summarize(&first), summarize(&second));
    }

    #[test]
    fn member_invocation_builds_workspace_graph() {
        let resolution = resolve_tree("ws_member_invoke", "ws/app/main.tn", &workspace_files());
        assert!(
            resolution.diagnostics.is_empty(),
            "{:?}",
            codes(&resolution)
        );
        assert_eq!(resolution.graph.len(), 4);
        assert_eq!(
            resolution
                .graph
                .get(resolution.graph.root())
                .metadata
                .name
                .as_ref(),
            "ws"
        );
    }

    #[test]
    fn missing_workspace_member_reports_e4418() {
        let resolution = resolve_tree(
            "ws_missing",
            "ws/main.tn",
            &[
                ("ws/main.tn", ""),
                (
                    "ws/package.tn.json",
                    r#"{ "name": "ws", "version": "0.1.0", "workspaces": ["absent"] }"#,
                ),
            ],
        );
        assert_eq!(codes(&resolution), vec![INVALID_WORKSPACE_MEMBER]);
        assert!(
            message(&resolution, INVALID_WORKSPACE_MEMBER).contains("absent"),
            "{}",
            message(&resolution, INVALID_WORKSPACE_MEMBER)
        );
    }

    #[test]
    fn workspace_member_without_manifest_reports_e4418() {
        let resolution = resolve_tree(
            "ws_no_manifest",
            "ws/main.tn",
            &[
                ("ws/main.tn", ""),
                (
                    "ws/package.tn.json",
                    r#"{ "name": "ws", "version": "0.1.0", "workspaces": ["empty"] }"#,
                ),
                ("ws/empty/keep.txt", ""),
            ],
        );
        assert_eq!(codes(&resolution), vec![INVALID_WORKSPACE_MEMBER]);
        assert!(
            message(&resolution, INVALID_WORKSPACE_MEMBER).contains("package.tn.json"),
            "{}",
            message(&resolution, INVALID_WORKSPACE_MEMBER)
        );
    }

    #[test]
    fn workspace_member_that_is_a_file_reports_e4418() {
        let resolution = resolve_tree(
            "ws_file_member",
            "ws/main.tn",
            &[
                ("ws/main.tn", ""),
                (
                    "ws/package.tn.json",
                    r#"{ "name": "ws", "version": "0.1.0", "workspaces": ["app.tn"] }"#,
                ),
                ("ws/app.tn", ""),
            ],
        );
        assert_eq!(codes(&resolution), vec![INVALID_WORKSPACE_MEMBER]);
    }

    #[test]
    fn unsupported_workspace_glob_reports_e4418() {
        for pattern in ["tools/**", "**", "tools/*/nested"] {
            let manifest =
                format!(r#"{{ "name": "ws", "version": "0.1.0", "workspaces": ["{pattern}"] }}"#);
            let name = format!("ws_bad_glob_{}", pattern.replace(['*', '/'], "_"));
            let resolution = resolve_tree(
                &name,
                "ws/main.tn",
                &[("ws/main.tn", ""), ("ws/package.tn.json", &manifest)],
            );
            assert_eq!(
                codes(&resolution),
                vec![INVALID_WORKSPACE_MEMBER],
                "{pattern}"
            );
        }
    }

    #[test]
    fn duplicate_workspace_member_reports_e4419() {
        for (index, patterns) in [r#"["app", "app"]"#, r#"["app", "./app"]"#]
            .iter()
            .enumerate()
        {
            let manifest =
                format!(r#"{{ "name": "ws", "version": "0.1.0", "workspaces": {patterns} }}"#);
            let resolution = resolve_tree(
                &format!("ws_dup_{index}"),
                "ws/main.tn",
                &[
                    ("ws/main.tn", ""),
                    ("ws/package.tn.json", &manifest),
                    ("ws/app/package.tn.json", WS_APP),
                ],
            );
            assert_eq!(
                codes(&resolution),
                vec![DUPLICATE_WORKSPACE_MEMBER],
                "{patterns}"
            );
        }
    }

    #[test]
    fn glob_and_literal_overlap_reports_e4419() {
        let resolution = resolve_tree(
            "ws_overlap",
            "ws/main.tn",
            &[
                ("ws/main.tn", ""),
                (
                    "ws/package.tn.json",
                    r#"{ "name": "ws", "version": "0.1.0", "workspaces": ["tools/*", "tools/a"] }"#,
                ),
                ("ws/tools/a/package.tn.json", WS_TOOL_A),
            ],
        );
        assert_eq!(codes(&resolution), vec![DUPLICATE_WORKSPACE_MEMBER]);
    }

    #[test]
    fn empty_workspace_glob_is_accepted() {
        let resolution = resolve_tree(
            "ws_empty_glob",
            "ws/main.tn",
            &[
                ("ws/main.tn", ""),
                (
                    "ws/package.tn.json",
                    r#"{ "name": "ws", "version": "0.1.0", "workspaces": ["tools/*"] }"#,
                ),
            ],
        );
        assert!(
            resolution.diagnostics.is_empty(),
            "{:?}",
            codes(&resolution)
        );
        assert_eq!(resolution.graph.len(), 1);
    }

    #[test]
    fn same_name_members_in_different_dirs_are_allowed() {
        let resolution = resolve_tree(
            "ws_same_name",
            "ws/main.tn",
            &[
                ("ws/main.tn", ""),
                (
                    "ws/package.tn.json",
                    r#"{ "name": "ws", "version": "0.1.0", "workspaces": ["a", "b"] }"#,
                ),
                ("ws/a/package.tn.json", WS_APP),
                ("ws/b/package.tn.json", WS_APP),
            ],
        );
        assert!(
            resolution.diagnostics.is_empty(),
            "{:?}",
            codes(&resolution)
        );
        assert_eq!(resolution.graph.len(), 3);
        let a = resolution
            .graph
            .iter()
            .find(|package| package.root.ends_with("a"))
            .expect("member a");
        let b = resolution
            .graph
            .iter()
            .find(|package| package.root.ends_with("b"))
            .expect("member b");
        assert_ne!(a.id, b.id);
        assert_eq!(a.metadata.name, b.metadata.name);
        assert_eq!(a.metadata.version, b.metadata.version);
    }

    #[test]
    fn member_dependency_closure_is_included() {
        let resolution = resolve_tree(
            "ws_member_dep",
            "ws/main.tn",
            &[
                ("ws/main.tn", ""),
                (
                    "ws/package.tn.json",
                    r#"{ "name": "ws", "version": "0.1.0", "workspaces": ["app"] }"#,
                ),
                (
                    "ws/app/package.tn.json",
                    r#"{ "name": "app", "version": "0.1.0",
                        "dependencies": { "lib": { "path": "../lib" } } }"#,
                ),
                (
                    "ws/lib/package.tn.json",
                    r#"{ "name": "lib", "version": "0.1.0" }"#,
                ),
            ],
        );
        assert!(
            resolution.diagnostics.is_empty(),
            "{:?}",
            codes(&resolution)
        );
        assert_eq!(names(&resolution), vec!["ws", "app", "lib"]);
        let app = resolution
            .graph
            .iter()
            .find(|package| package.metadata.name.as_ref() == "app")
            .expect("app member");
        let lib = resolution
            .graph
            .iter()
            .find(|package| package.metadata.name.as_ref() == "lib")
            .expect("lib dependency");
        assert_eq!(app.dependencies[0].resolved, Some(lib.id));
    }

    /// The narrow index answers the same ownership question as the graph and
    /// carries each package's identity (CR-resolve-08).
    #[test]
    fn package_index_answers_the_same_ownership_question() {
        let resolution = resolve_tree(
            "package_index",
            "app/src/main.tn",
            &[
                (
                    "app/package.tn.json",
                    r#"{ "name": "app", "version": "0.1.0",
                        "dependencies": { "lib": { "path": "../lib" } } }"#,
                ),
                ("app/src/main.tn", "function main(): void {}\n"),
                (
                    "lib/package.tn.json",
                    r#"{ "name": "lib", "version": "2.3.4" }"#,
                ),
                ("lib/src/lib.tn", ""),
            ],
        );
        assert!(
            resolution.diagnostics.is_empty(),
            "{:?}",
            codes(&resolution)
        );
        let index = PackageIndex::from_graph(&resolution.graph);
        assert_eq!(index.len(), resolution.graph.len());
        let lib = resolution
            .graph
            .iter()
            .find(|package| package.metadata.name.as_ref() == "lib")
            .expect("lib");
        let lib_file = lib.root.join("src").join("lib.tn");
        assert_eq!(index.package_for_path(&lib_file), Some(lib.id));
        assert_eq!(index.name(lib.id), "lib");
        assert_eq!(index.version(lib.id), "2.3.4");
        // The graph and the index never disagree about ownership.
        assert_eq!(
            index.package_for_path(&lib_file),
            resolution.graph.package_for_path(&lib_file)
        );
        // A path outside every package has no owner.
        assert_eq!(
            index.package_for_path(&std::env::temp_dir().join("tn-pkg-index-outside.tn")),
            None
        );
    }

    /// CR-pkg-06: the memoized lookup answers the same owner on every call, for a
    /// path inside a package and for one outside every package, and a clone of the
    /// graph (which starts with an empty memo) agrees.
    #[test]
    fn repeated_ownership_lookups_agree_and_survive_a_clone() {
        let resolution = resolve_tree(
            "owner_memo",
            "app/src/main.tn",
            &[
                (
                    "app/package.tn.json",
                    r#"{ "name": "app", "version": "1.0.0" }"#,
                ),
                (
                    "app/src/main.tn",
                    "function main(): void {}
",
                ),
            ],
        );
        let app = resolution.graph.iter().next().expect("app");
        let inside = app.root.join("src").join("main.tn");
        let outside = std::env::temp_dir().join("tn-pkg-owner-memo-outside.tn");
        let cloned = resolution.graph.clone();
        for _ in 0..3 {
            assert_eq!(resolution.graph.package_for_path(&inside), Some(app.id));
            assert_eq!(resolution.graph.package_for_path(&outside), None);
            assert_eq!(cloned.package_for_path(&inside), Some(app.id));
        }
    }

    /// CR-pkg-05: a broken workspace-root manifest is E4401, never a silent
    /// one-package fallback.
    #[test]
    fn an_unparseable_workspace_root_is_e4401() {
        let resolution = resolve_tree(
            "broken_workspace_root",
            "app/src/main.tn",
            &[
                ("package.tn.json", "{ not json"),
                (
                    "app/package.tn.json",
                    r#"{ "name": "app", "version": "0.1.0" }"#,
                ),
                ("app/src/main.tn", "function main(): void {}\n"),
            ],
        );
        assert!(has(&resolution, "E4401"), "{:?}", codes(&resolution));
        assert!(
            resolution.graph.is_synthetic(),
            "a broken root must not silently build a single-package graph"
        );
    }

    /// CR-pkg-04: an out-of-range `PackageId` fails with the id, not a bare
    /// index panic.
    #[test]
    #[should_panic(expected = "is not in this graph")]
    fn an_out_of_range_package_id_is_a_clear_invariant_failure() {
        let resolution = resolve_tree(
            "package_id_bounds",
            "app/src/main.tn",
            &[
                (
                    "app/package.tn.json",
                    r#"{ "name": "app", "version": "0.1.0" }"#,
                ),
                ("app/src/main.tn", "function main(): void {}\n"),
            ],
        );
        let _ = resolution.graph.get(PackageId(99));
    }

    /// The root rule (`project_root_for`): a member that a workspace lists is rooted
    /// at that workspace; the owning package is the member itself.
    #[test]
    fn project_root_is_the_workspace_that_lists_the_member() {
        let root = make_tree(
            "root_rule_listed",
            &[
                (
                    "package.tn.json",
                    r#"{ "name": "ws", "version": "0.1.0", "workspaces": ["app"] }"#,
                ),
                (
                    "app/package.tn.json",
                    r#"{ "name": "app", "version": "0.1.0" }"#,
                ),
                ("app/src/main.tn", "function main(): void {}\n"),
            ],
        );
        let input = root.join("app/src/main.tn");
        assert_eq!(project_root_for(Some(&input)), root);
        assert_eq!(package_root_for(Some(&input)), root.join("app"));
    }

    /// A nested workspace that does not list the member cannot capture it, and an
    /// outer workspace that does not list the nested one does not either: the
    /// member is its own project.
    #[test]
    fn nested_workspace_that_does_not_list_the_member_does_not_capture_it() {
        let root = make_tree(
            "root_rule_nested",
            &[
                (
                    "package.tn.json",
                    r#"{ "name": "outer", "version": "0.1.0", "workspaces": ["other"] }"#,
                ),
                (
                    "inner/package.tn.json",
                    r#"{ "name": "inner", "version": "0.1.0", "workspaces": ["libs"] }"#,
                ),
                (
                    "inner/app/package.tn.json",
                    r#"{ "name": "app", "version": "0.1.0" }"#,
                ),
                ("inner/app/main.tn", "function main(): void {}\n"),
            ],
        );
        let input = root.join("inner/app/main.tn");
        assert_eq!(project_root_for(Some(&input)), root.join("inner/app"));
    }

    /// An isolated package is its own root.
    #[test]
    fn isolated_package_is_its_own_project_root() {
        let root = make_tree(
            "root_rule_isolated",
            &[
                (
                    "package.tn.json",
                    r#"{ "name": "iso", "version": "0.1.0" }"#,
                ),
                ("main.tn", "function main(): void {}\n"),
            ],
        );
        let input = root.join("main.tn");
        assert_eq!(project_root_for(Some(&input)), root);
    }
}
