//! Phase 43 increment 2: recursive module discovery.
//!
//! Starting from the root `.tn` file, discovery maps each `import a.b.c;` to a
//! source file under the logical source root, loads it into the [`SourceMap`],
//! parses it, and recurses until the import graph closes. The result is a
//! frozen [`ModuleGraph`] plus diagnostics.
//!
//! This increment does **not** resolve import targets (module vs. declaration)
//! or make imported names usable; imports remain inert for name lookup.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::layers::Layer;
use crate::modules::{ModuleGraph, ModuleId, ModulePath};
use crate::stdlib;
use crate::ImportBinding;
use ast::{
    Block, ClassMember, Crate, ElseResidual, Expr, ExprKind, GenericParam, ImportDecl, Item,
    MatchArm, MethodDecl, Pat, PatKind, PredicateExpr, Stmt, StmtKind, TemplatePart, TypeRef,
    TypeRefKind,
};
use diag::Diagnostic;
use span::{BytePos, SourceId, SourceMap, Span};
use symbol::{sym, Symbol};

const DUPLICATE_IMPORT: &str = "W4301";
/// **W4302** (phase-43 rev 10, A43-05): an import binding that shadows a
/// built-in type name. The import stays bound (the module wins only in
/// expression position), so this is a warning, not an error.
const SHADOWING_IMPORT: &str = "W4302";
const MODULE_NOT_FOUND: &str = "E4301";
const IMPORT_CYCLE: &str = "E4303";
const CONFLICTING_IMPORT: &str = "E4304";
const ALIAS_COLLISION: &str = "E4309";
const PATH_COLLISION: &str = "E4308";
const INVALID_FILENAME: &str = "E4312";
/// **E4313**: a user source file occupies a reserved standard-library root
/// (`core`/`alloc`/`std`, Phase 50 §2.1). Phase 43 registers this code for the
/// reserved `std` root; Phase 50 extends the same condition to the `core` and
/// `alloc` roots (recorded as a spec gap — the condition generalization — in
/// the Phase 50 I1 delivery report).
const RESERVED_ROOTS: &str = "E4313";

/// Source text loaded for a module path.
#[derive(Clone, Debug)]
pub struct LoadedSource {
    pub name: String,
    pub text: String,
}

/// A persistent parse cache keyed by source name, content hash and the
/// `partial_moves` parse switch (Phase 56 rev 60, the Phase 29 optimization).
///
/// It stores the **pristine** parser output, before any post-parse rewrite, so
/// every analysis gets a clone and can mutate it freely. A cached AST keeps its
/// node ids; [`ParseCache::next_node`] is a high-water mark, so ids allocated
/// later never collide with a cached entry. `SourceId`s stay valid because the
/// analysis starts from [`ParseCache::source_map`] and interns each file with
/// [`SourceMap::intern`]: an unchanged file keeps its id and a changed file
/// keeps its id with new text (and is reparsed).
pub struct ParseCache {
    entries: HashMap<ParseKey, CachedModule>,
    order: VecDeque<ParseKey>,
    sources: SourceMap,
    next_node: u32,
    hits: u64,
    misses: u64,
    /// The identity of this cache instance (Phase 56 rev 70). The per-module
    /// type reuse compares it before trusting cached `NodeId`s: a different
    /// parse cache may have minted the same ids for different nodes.
    id: u64,
}

static NEXT_PARSE_CACHE_ID: AtomicU64 = AtomicU64::new(1);

impl Default for ParseCache {
    fn default() -> Self {
        ParseCache {
            entries: HashMap::new(),
            order: VecDeque::new(),
            sources: SourceMap::default(),
            next_node: 0,
            hits: 0,
            misses: 0,
            id: NEXT_PARSE_CACHE_ID.fetch_add(1, Ordering::Relaxed),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct ParseKey {
    name: String,
    hash: u64,
    partial_moves: bool,
}

struct CachedModule {
    source: SourceId,
    ast: Crate,
    errors: Vec<Diagnostic>,
}

/// The observable cache counters (Phase 56 rev 60 test evidence).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ParseCacheStats {
    pub hits: u64,
    pub misses: u64,
    pub entries: usize,
    pub sources: usize,
}

const MAX_PARSE_CACHE_ENTRIES: usize = 512;

impl fmt::Debug for ParseCache {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ParseCache")
            .field("stats", &self.stats())
            .field("next_node", &self.next_node)
            .finish()
    }
}

impl ParseCache {
    pub fn new() -> ParseCache {
        ParseCache::default()
    }

    pub fn stats(&self) -> ParseCacheStats {
        ParseCacheStats {
            hits: self.hits,
            misses: self.misses,
            entries: self.entries.len(),
            sources: self.sources.files().count(),
        }
    }

    /// The identity of this cache instance (Phase 56 rev 70).
    pub fn id(&self) -> u64 {
        self.id
    }

    /// A clone of the persistent source table. The analysis starts from this
    /// and interns the files it reads, so cached `SourceId`s remain valid.
    pub fn source_map(&self) -> SourceMap {
        self.sources.clone()
    }

    /// Stores the sources (and their replaced texts) read by an analysis.
    pub fn set_source_map(&mut self, sources: SourceMap) {
        self.sources = sources;
    }

    pub fn next_node(&self) -> u32 {
        self.next_node
    }

    /// Returns the parsed module for `source`, from the cache or by parsing it.
    /// The returned AST is a clone: the cached copy stays pristine for the next
    /// analysis, which may run post-parse rewrites on its clone.
    pub fn parse(
        &mut self,
        sm: &mut SourceMap,
        source: SourceId,
        features: parser::ParseFeatures,
    ) -> (Crate, Vec<Diagnostic>) {
        let name = sm.file(source).name().to_string();
        let hash = content_hash(sm.file(source).text());
        let key = ParseKey {
            name,
            hash,
            partial_moves: features.partial_moves,
        };
        if let Some(entry) = self.entries.get(&key) {
            if entry.source == source {
                self.hits += 1;
                return (entry.ast.clone(), entry.errors.clone());
            }
        }
        self.misses += 1;
        let parsed = parser::parse_at_with(sm, source, self.next_node, features);
        self.next_node = parsed.next_node;
        if diag::cancel::is_cancelled() {
            return (parsed.ast, parsed.errors);
        }
        let cached = CachedModule {
            source,
            ast: parsed.ast.clone(),
            errors: parsed.errors.clone(),
        };
        if self.entries.insert(key.clone(), cached).is_none() {
            self.order.push_back(key);
        }
        while self.order.len() > MAX_PARSE_CACHE_ENTRIES {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            }
        }
        (parsed.ast, parsed.errors)
    }
}

fn content_hash(text: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

/// Maps a logical module path to source text. `Err(expected)` reports the
/// root-relative file path that was searched when the module is missing.
pub trait ModuleLoader {
    fn load(&mut self, path: &ModulePath) -> Result<LoadedSource, String>;

    /// An equivalence guarantee supplied by the root/provider owner. Unknown
    /// loaders retain logical-path identity rather than merging by filename.
    fn source_identity(
        &self,
        _path: Option<&ModulePath>,
        _name: &str,
    ) -> Option<ModuleSourceIdentity> {
        None
    }

    /// Actual mapping for a logical binding, when the loader knows its root.
    fn source_root(&self, _path: Option<&ModulePath>) -> Option<crate::modules::ModuleSourceRoot> {
        None
    }

    /// Positive generated-provider provenance; never inferred from filenames.
    fn is_generated(&self, _path: Option<&ModulePath>) -> bool {
        false
    }
}

/// Provider scope within one discovery. Product ids come from the finalized
/// build graph; matching backing filenames do not erase these boundaries.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SourceOwner {
    Package(pkg::graph::PackageInstanceId),
    Product {
        package: pkg::graph::PackageInstanceId,
        product: u32,
    },
}

/// A lookup key for reusing a provider's source, not a new nominal language id.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ModuleSourceIdentity {
    pub owner: SourceOwner,
    pub path: PathBuf,
}

/// Loads module files from a real source-root directory, optionally
/// redirecting a first import segment through a visible logical-root alias
/// (Phase 43 rev 7 / Phase 44 §18). An alias maps a root name to an absolute
/// source directory; imports whose first segment is not a declared root keep
/// the ordinary root-file-relative search, so behavior is unchanged when no
/// alias is registered.
#[derive(Clone, Debug)]
pub struct FsModuleLoader {
    root: PathBuf,
    roots: HashMap<String, PathBuf>,
    source_owner: Option<SourceOwner>,
    root_owners: HashMap<String, SourceOwner>,
    /// Root names that name a **generated** namespace (Phase 49 §7.1/§7.8).
    /// Only these resolve a bare alias to `<alias>.tn`; ordinary Phase 43 roots
    /// keep the unchanged "a bare alias names a directory" behavior.
    generated_roots: HashSet<String>,
    /// Applied to the text of every module this loader reads (native tests: the `@test`
    /// functions of an imported module are not part of a normal build).
    text_filter: Option<fn(&str) -> String>,
}

impl FsModuleLoader {
    pub fn new(root: impl Into<PathBuf>) -> FsModuleLoader {
        FsModuleLoader {
            root: root.into(),
            roots: HashMap::new(),
            source_owner: None,
            root_owners: HashMap::new(),
            generated_roots: HashSet::new(),
            text_filter: None,
        }
    }

    /// Identifies the package/provider of the root input and ordinary search.
    pub fn with_source_owner(mut self, owner: SourceOwner) -> Self {
        self.source_owner = Some(owner);
        self
    }

    /// Associates an already registered root with its canonical provider.
    pub fn with_root_owner(mut self, name: impl Into<String>, owner: SourceOwner) -> Self {
        self.root_owners.insert(name.into(), owner);
        self
    }

    /// Installs a filter applied to the text of every module the loader reads.
    pub fn with_text_filter(mut self, filter: fn(&str) -> String) -> FsModuleLoader {
        self.text_filter = Some(filter);
        self
    }

    fn filtered(&self, text: String) -> String {
        match self.text_filter {
            Some(filter) => filter(&text),
            None => text,
        }
    }

    /// Uses the directory containing `root_file` as the logical source root.
    ///
    /// A bare filename (`tn run main.tn`) has an empty parent path; the empty
    /// path cannot be read as a directory, so normalize it to `.` (A43-02).
    pub fn from_root_file(root_file: &str) -> FsModuleLoader {
        let parent = Path::new(root_file)
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| Path::new(".").to_path_buf());
        FsModuleLoader::new(parent)
    }

    /// Registers a visible logical-root alias: the first import segment `name`
    /// resolves inside the absolute source `dir`. Callers pass the finalized
    /// `NamespaceRootTable`'s visible bindings (already collision-checked), so
    /// a repeated name simply keeps the last registration.
    pub fn with_root(mut self, name: impl Into<String>, dir: impl Into<PathBuf>) -> FsModuleLoader {
        let name = name.into();
        self.generated_roots.remove(&name);
        self.root_owners.remove(&name);
        self.roots.insert(name, dir.into());
        self
    }

    /// Registers a **generated** namespace root (Phase 49 §7.1/§7.8). Unlike
    /// [`FsModuleLoader::with_root`], a bare alias resolves to `<alias>.tn`
    /// inside the directory, so `import c "h" as name` can resolve
    /// `name.member` through the generated module.
    pub fn with_generated_root(
        mut self,
        name: impl Into<String>,
        dir: impl Into<PathBuf>,
    ) -> FsModuleLoader {
        let name = name.into();
        self.root_owners.remove(&name);
        self.roots.insert(name.clone(), dir.into());
        self.generated_roots.insert(name);
        self
    }

    /// The `(source directory, root-relative file)` an import resolves to when
    /// its first segment names a visible alias, or `None` for the ordinary
    /// root-file-relative search.
    fn alias_target(&self, path: &ModulePath) -> Option<(PathBuf, PathBuf)> {
        let segments = path.segments();
        let first = segments.first()?;
        let dir = self.roots.get(first.as_ref())?;
        // Strip the alias segment: `render.camera` -> `camera.tn`. A bare alias
        // of a **generated** root (`render`) names the generated-namespace
        // module `render.tn` inside the aliased directory (Phase 49 §7.1 /
        // Phase 44 §18); a bare ordinary root stays a directory.
        let rest = ModulePath::new(segments[1..].iter().cloned());
        let relative = if rest.segments().is_empty() {
            if self.generated_roots.contains(first.as_ref()) {
                PathBuf::from(format!("{first}.tn"))
            } else {
                PathBuf::new()
            }
        } else {
            rest.relative_file()
        };
        Some((dir.clone(), relative))
    }

    /// The canonical namespace-root mapping, before checking disk existence.
    /// Editor overlays use the same mapping for sources that have no disk file.
    pub fn source_location(&self, path: &ModulePath) -> (PathBuf, PathBuf) {
        self.alias_target(path)
            .unwrap_or_else(|| (self.root.clone(), path.relative_file()))
    }
}

impl ModuleLoader for FsModuleLoader {
    fn source_root(&self, path: Option<&ModulePath>) -> Option<crate::modules::ModuleSourceRoot> {
        let alias = path
            .and_then(|path| path.segments().first())
            .filter(|first| self.roots.contains_key(first.as_ref()));
        let (directory, logical_prefix) = match alias {
            Some(first) => (
                self.roots.get(first.as_ref())?,
                ModulePath::new([first.clone()]),
            ),
            None => (&self.root, ModulePath::new([])),
        };
        Some(crate::modules::ModuleSourceRoot {
            directory: pkg::fs::lexical_path(directory),
            logical_prefix,
        })
    }

    fn is_generated(&self, path: Option<&ModulePath>) -> bool {
        path.and_then(|path| path.segments().first())
            .is_some_and(|first| self.generated_roots.contains(first.as_ref()))
    }

    fn source_identity(
        &self,
        path: Option<&ModulePath>,
        name: &str,
    ) -> Option<ModuleSourceIdentity> {
        let owner = match path.and_then(|path| path.segments().first()) {
            Some(first) if self.roots.contains_key(first.as_ref()) => {
                self.root_owners.get(first.as_ref())
            }
            _ => self.source_owner.as_ref(),
        }?;
        Some(ModuleSourceIdentity {
            owner: owner.clone(),
            path: pkg::fs::lexical_path(Path::new(name)),
        })
    }

    fn load(&mut self, path: &ModulePath) -> Result<LoadedSource, String> {
        if let Some((dir, relative)) = self.alias_target(path) {
            let expected = relative.to_string_lossy().replace('\\', "/");
            // A bare alias resolves to `<alias>.tn` inside the aliased
            // directory (`alias_target`), so `relative` is never empty here.
            if relative.as_os_str().is_empty() || !exact_case_matches(&dir, &relative) {
                return Err(expected);
            }
            let full = dir.join(&relative);
            return match std::fs::read_to_string(&full) {
                Ok(text) => Ok(LoadedSource {
                    name: full.to_string_lossy().into_owned(),
                    text: self.filtered(text),
                }),
                Err(_) => Err(expected),
            };
        }
        let relative = path.relative_file();
        let expected = relative.to_string_lossy().replace('\\', "/");
        let full = self.root.join(&relative);
        // Require an exact-case on-disk match so that a case-insensitive host
        // (Windows) does not resolve `engine.World` to `engine/world.tn`; the
        // former is a declaration import, the latter a module.
        if !exact_case_matches(&self.root, &relative) {
            return Err(expected);
        }
        match std::fs::read_to_string(&full) {
            Ok(text) => Ok(LoadedSource {
                name: full.to_string_lossy().into_owned(),
                text: self.filtered(text),
            }),
            Err(_) => Err(expected),
        }
    }
}

/// Verifies that every segment of `relative` exists under `root` with the exact
/// requested case, so resolution is host-independent.
fn exact_case_matches(root: &Path, relative: &Path) -> bool {
    let mut dir = root.to_path_buf();
    for comp in relative.components() {
        let std::path::Component::Normal(name) = comp else {
            return false;
        };
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return false;
        };
        let mut found = false;
        for entry in entries.flatten() {
            if entry.file_name().as_os_str() == name {
                found = true;
                break;
            }
        }
        if !found {
            return false;
        }
        dir.push(name);
    }
    true
}

/// The synthetic source of `std.build`, the typed build-configuration surface
/// (design §28–§37). Phase 44 increment 4: `std.*` is a reserved logical root
/// (Phase 43 **E4313**); `std.build` is the first standard-library module and
/// is loaded by module discovery instead of a `.tn` file on disk.
pub const STD_BUILD_SOURCE: &str = "\
export struct Source {
    path: string,
}

export struct Namespace {
    name: string,
}

export struct Dependency {
    name: string,
}

export struct Target {
    name: string,
}

export struct Tool {
    name: string,
}

export struct Input {
    path: string,
}

export class Context {
    function source(read self, path: string): Source {
        return Source(path);
    }

    function dependency(read self, name: string): Dependency {
        return Dependency(name);
    }

    function executable(read self, name: string, root: Source): Target {
        return Target(name);
    }

    function library(read self, name: string, root: Source): Target {
        return Target(name);
    }

    function env(read self, name: string): Input {
        return Input(name);
    }

    function input_file(read self, relative: string): Input {
        return Input(relative);
    }

    function system_tool(read self, name: string): Tool {
        return Tool(name);
    }

    function build_dependency(read self, name: string): Dependency {
        return Dependency(name);
    }

    function action(
        read self,
        tool: Tool,
        inputs: [Input],
        outputs: [string],
        args: [string],
    ): void {
        print(tool.name);
    }
}

extension Dependency {
    function namespace(read self): Namespace {
        return Namespace(self.name);
    }

    function tool(read self, name: string): Tool {
        return Tool(name);
    }
}

extension Target {
    function namespace(read self, name: string, provider: Namespace): void {
        print(name);
    }

    function namespace_path(read self, name: string, relative: string): void {
        print(name);
    }
}
";

/// Whether `path` names the built-in `std.build` module.
pub fn is_std_build(path: &ModulePath) -> bool {
    let segments = path.segments();
    matches!(segments, [root, name] if root.as_ref() == "std" && name.as_ref() == "build")
}

/// The discovered graph and every diagnostic produced while building it.
pub struct Discovery {
    pub graph: ModuleGraph,
    /// Parsed ASTs indexed by `ModuleId` (node ids are globally unique across
    /// the compilation; Phase 43 increment 3).
    pub asts: Vec<Crate>,
    /// True when resolution must be module-aware (more than one module, an
    /// `import`, or a fully-qualified path reference).
    pub needs_modules: bool,
    /// The next free [`ast::NodeId`] after parsing every discovered module, so
    /// a caller can append synthetic items without colliding node ids.
    pub next_node: u32,
    pub diagnostics: Vec<Diagnostic>,
}

/// Discovers the module graph reachable from `root`, which must already be
/// registered in `sm`. Imported files are added to `sm` as they are loaded.
pub fn discover(loader: &mut dyn ModuleLoader, sm: &mut SourceMap, root: SourceId) -> Discovery {
    discover_with(loader, sm, root, parser::ParseFeatures::default())
}

/// As [`discover`], with explicit compiler feature switches threaded to every
/// parsed module (Phase 28 §13.2).
pub fn discover_with(
    loader: &mut dyn ModuleLoader,
    sm: &mut SourceMap,
    root: SourceId,
    features: parser::ParseFeatures,
) -> Discovery {
    discover_with_semantics(loader, sm, root, features, &|_| None)
}

/// S25 (Phase 44 rev 21): as [`discover_with`], but a module may override the
/// build-wide switches by its own **package's** declared semantics. The resolver
/// stays package-agnostic: the callback receives the module's file path and the
/// driver answers with the owning package's [`parser::ParseFeatures`].
pub fn discover_with_semantics(
    loader: &mut dyn ModuleLoader,
    sm: &mut SourceMap,
    root: SourceId,
    features: parser::ParseFeatures,
    per_file: &dyn Fn(&Path) -> Option<parser::ParseFeatures>,
) -> Discovery {
    discover_with_semantics_and_cache(loader, sm, root, features, per_file, None)
}

/// [`discover_with_semantics`] with an optional persistent [`ParseCache`]
/// (Phase 56 rev 60). The cache's [`SourceId`]s must belong to `sm`, which the
/// caller obtains from [`ParseCache::source_map`] and extends with
/// [`SourceMap::intern`].
pub fn discover_with_semantics_and_cache(
    loader: &mut dyn ModuleLoader,
    sm: &mut SourceMap,
    root: SourceId,
    features: parser::ParseFeatures,
    per_file: &dyn Fn(&Path) -> Option<parser::ParseFeatures>,
    cache: Option<&mut ParseCache>,
) -> Discovery {
    let next_node = cache.as_ref().map_or(0, |cache| cache.next_node());
    let mut builder = Builder {
        loader,
        sm,
        graph: ModuleGraph::new(),
        source_modules: HashMap::new(),
        asts: Vec::new(),
        next_node,
        diagnostics: Vec::new(),
        visit_state: Vec::new(),
        stack: Vec::new(),
        lower_paths: HashMap::new(),
        root_dir: String::new(),
        reserved_collisions: HashSet::new(),
        needs_modules: false,
        current_build_tn: false,
        features,
        per_file,
        cache,
    };
    builder.run(root);
    let needs_modules = builder.needs_modules || builder.graph.len() > 1;
    Discovery {
        graph: builder.graph,
        asts: builder.asts,
        needs_modules,
        next_node: builder.next_node,
        diagnostics: builder.diagnostics,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum VisitState {
    Unvisited,
    InProgress,
    Done,
}

struct Builder<'a> {
    loader: &'a mut dyn ModuleLoader,
    sm: &'a mut SourceMap,
    graph: ModuleGraph,
    source_modules: HashMap<ModuleSourceIdentity, ModuleId>,
    asts: Vec<Crate>,
    next_node: u32,
    diagnostics: Vec<Diagnostic>,
    visit_state: Vec<VisitState>,
    stack: Vec<ModuleId>,
    lower_paths: HashMap<String, ModulePath>,
    root_dir: String,
    /// Reserved-root paths (`core`/`alloc`/`std`) already diagnosed as occupied
    /// by a user file (E4313), so the collision is reported once even when the
    /// path is requested again by the on-demand prelude load (Phase 50 I2).
    reserved_collisions: HashSet<String>,
    /// Set when any module has an `import` or a qualified path reference.
    needs_modules: bool,
    /// True while visiting a `build.tn` source, where `std.build` is available.
    current_build_tn: bool,
    /// Compiler feature switches threaded to every parsed module.
    features: parser::ParseFeatures,
    /// S25: a module's own package semantics, when it declares any.
    per_file: &'a dyn Fn(&Path) -> Option<parser::ParseFeatures>,
    /// The persistent parse cache, when the caller provides one.
    cache: Option<&'a mut ParseCache>,
}

impl Builder<'_> {
    fn run(&mut self, root: SourceId) {
        let root_name = self.sm.file(root).name().to_string();
        self.root_dir = Path::new(&root_name)
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| ".".to_string());
        let span = Span::new(root, BytePos(0), BytePos(0));

        let stem = module_stem(&root_name);
        if !valid_segment(&stem) {
            self.diagnostics.push(
                Diagnostic::error(
                    INVALID_FILENAME,
                    format!("invalid source file name `{root_name}`"),
                )
                .with_primary(span, "not a valid module segment"),
            );
        }
        let root_path = ModulePath::new(vec![sym(&stem)]);
        self.register_path(&root_path, span);
        if let Some(root) = reserved_root(&root_path) {
            self.diagnostics
                .push(reserved_root_collision(root, &root_path, span));
        }
        let id = self.graph.alloc_module(root_path, root);
        if let Some(identity) = self.loader.source_identity(None, &root_name) {
            self.source_modules.insert(identity, id);
        }
        self.record_source_provenance(id, None);
        self.visit_state.push(VisitState::Unvisited);
        self.visit(id, root);
        // Phase 50 I2 §2.5: load the library modules that own the fixed prelude
        // members that are library declarations (`Ordering`/`Iterator`) when a
        // discovered module mentions a member by name, so the prelude resolves
        // without an `import`. They are allocation-free `core` modules and cause
        // no runtime initialization (§2.4). Loading is demand-driven and skips
        // compiler-provided members (`Result`), so an ordinary program is not
        // switched onto the multi-module path or polluted with unused prelude
        // declarations.
        // Async signatures need Task even without an explicit import.
        if self.graph.modules.iter().any(|module| {
            mentions_identifier(self.sm.file(module.source).text(), "async")
                || mentions_identifier(self.sm.file(module.source).text(), "await")
                || mentions_identifier(self.sm.file(module.source).text(), "concurrent")
        }) {
            let path = ModulePath::new([sym("core"), sym("task")]);
            if self.graph.module_for(&path).is_none() {
                self.visit_reserved_root(
                    Layer::Core,
                    path,
                    Span::new(root, BytePos(0), BytePos(0)),
                );
            }
        }
        self.load_referenced_prelude_modules(root);
        self.graph.freeze();
    }

    /// Loads a fixed prelude member's owning library module when any discovered
    /// module mentions the member by name (Phase 50 §2.5). A user file occupying
    /// a reserved path is still a reserved-root collision (E4313).
    fn load_referenced_prelude_modules(&mut self, root: SourceId) {
        for member in crate::prelude::PRELUDE_MEMBERS {
            // A compiler-provided member (`Result`) is already seeded as a
            // builtin and its owning module declares nothing; loading it would
            // needlessly switch the program onto the multi-module path.
            if crate::prelude::is_compiler_provided_member(member.name) {
                continue;
            }
            let segments: Vec<Symbol> = member.module.split('.').map(sym).collect();
            let module = ModulePath::new(segments);
            if self.graph.module_for(&module).is_some() {
                continue;
            }
            let mentioned =
                self.graph.modules.iter().any(|module| {
                    mentions_identifier(self.sm.file(module.source).text(), member.name)
                });
            if !mentioned {
                continue;
            }
            let layer = Layer::of_path(&module).unwrap_or(Layer::Core);
            let span = Span::new(root, BytePos(0), BytePos(0));
            self.visit_reserved_root(layer, module, span);
        }
    }

    fn visit(&mut self, id: ModuleId, source: SourceId) {
        self.visit_state[id.0 as usize] = VisitState::InProgress;
        self.stack.push(id);
        let previous_build_tn = self.current_build_tn;
        self.current_build_tn = self
            .sm
            .file(source)
            .name()
            .replace('\\', "/")
            .ends_with("build.tn");

        // S25: a module in a package that declares `semantics` overrides the
        // build-wide switches; otherwise the caller's value applies.
        let file_name = self.sm.file(source).name().to_string();
        let features = (self.per_file)(Path::new(&file_name)).unwrap_or(self.features);
        let (ast, errors) = match self.cache.as_deref_mut() {
            Some(cache) => {
                let parsed = cache.parse(self.sm, source, features);
                self.next_node = self.next_node.max(cache.next_node());
                parsed
            }
            None => {
                let parsed = parser::parse_at_with(self.sm, source, self.next_node, features);
                self.next_node = parsed.next_node;
                (parsed.ast, parsed.errors)
            }
        };
        self.diagnostics.extend(errors);
        let imports = collect_imports(&ast);
        let (bindings, mut import_diags) = record_imports(&imports);
        self.diagnostics.append(&mut import_diags);
        self.graph.get_mut(id).imports = bindings.clone();
        let qualified = collect_qualified_module_refs(&ast);
        if !imports.is_empty() || !qualified.is_empty() {
            self.needs_modules = true;
        }
        // Fully-qualified module references are not name bindings, but they are
        // module-graph dependencies (Phase 50 §2.2), so retain them for the
        // layer check even though resolution does not use them as imports.
        let qualified_refs: Vec<(ModulePath, Span)> = qualified
            .iter()
            .map(|(segments, span)| (ModulePath::new(segments.iter().cloned()), *span))
            .collect();
        self.graph.get_mut(id).qualified_refs = qualified_refs;
        self.asts.push(ast);

        for binding in &bindings {
            let requested = ModulePath::new(binding.path.iter().cloned());
            self.visit_import(requested, binding.span);
        }
        // Fully-qualified paths name their module directly, so they may pull in
        // modules no `import` declaration mentions (Phase 43 §51).
        for (segments, span) in qualified {
            self.visit_qualified_module(ModulePath::new(segments), span);
        }

        // Expand only on this discovery's AST, never in the persistent
        // parse cache. Changing a dependency can change the flattened keys.
        let index = id.0 as usize;
        if self.diagnostics.is_empty() && parser::deferred_serde(&self.asts[index]) {
            let mut ast = Crate {
                items: std::mem::take(&mut self.asts[index].items),
            };
            let modules = self
                .graph
                .by_path
                .iter()
                .filter_map(|(path, id)| {
                    self.asts
                        .get(id.0 as usize)
                        .map(|tree| (path.segments().to_vec(), tree.items.as_slice()))
                })
                .collect();
            let (next, errors) =
                parser::expand_serde(self.sm, &mut ast, self.next_node, features, &modules);
            self.asts[index] = ast;
            self.next_node = next;
            if let Some(cache) = self.cache.as_deref_mut() {
                cache.next_node = next;
            }
            self.diagnostics.extend(errors);
        }

        self.stack.pop();
        self.visit_state[id.0 as usize] = VisitState::Done;
        self.current_build_tn = previous_build_tn;
    }

    fn visit_import(&mut self, requested: ModulePath, span: Span) {
        if self.current_build_tn && is_std_build(&requested) {
            self.visit_std_build(requested, span);
            return;
        }

        if let Some(root) = reserved_root(&requested) {
            self.visit_reserved_root(root, requested, span);
            return;
        }

        if let Some(existing) = self.graph.module_for(&requested) {
            self.register_path(&requested, span);
            self.check_cycle(existing, span);
            return;
        }

        if let Some(loaded) = self.try_load(&requested) {
            self.register_path(&requested, span);
            self.visit_loaded(requested, loaded, Some(span));
            return;
        }

        // `import engine.world.World;` names a declaration; the module is the
        // parent path. Discovery only needs the defining file (target
        // resolution is increment 3). Register only the module path, not the
        // declaration-ambiguous final segment (which could falsely collide with
        // a sibling module that differs only by case).
        if let Some(parent) = requested.parent() {
            self.register_path(&parent, span);
            if let Some(existing) = self.graph.module_for(&parent) {
                self.check_cycle(existing, span);
                return;
            }
            if let Some(loaded) = self.try_load(&parent) {
                self.visit_loaded(parent, loaded, Some(span));
                return;
            }
        }

        let expected = requested
            .relative_file()
            .to_string_lossy()
            .replace('\\', "/");
        self.diagnostics
            .push(not_found(&requested, span, &self.root_dir, &expected));
    }

    /// Loads the module named by a fully-qualified path prefix, if such a file
    /// exists. A missing module is not diagnosed here: the resolver reports the
    /// unresolved path against the known graph instead.
    fn visit_qualified_module(&mut self, requested: ModulePath, span: Span) {
        if self.current_build_tn && is_std_build(&requested) {
            self.visit_std_build(requested, span);
            return;
        }
        if let Some(root) = reserved_root(&requested) {
            if self.loader.load(&requested).is_ok() {
                self.diagnostics
                    .push(reserved_root_collision(root, &requested, span));
                return;
            }
            if let Some(source) = stdlib::source(&requested) {
                self.visit_embedded(requested, source, span);
            }
            return;
        }
        if self.graph.module_for(&requested).is_some() {
            // A fully-qualified reference is not an import edge, so it cannot
            // form a cycle (a module may name its own logical path).
            return;
        }
        if let Some(loaded) = self.try_load(&requested) {
            self.register_path(&requested, span);
            self.visit_loaded(requested, loaded, None);
        }
    }

    fn visit_loaded(&mut self, path: ModulePath, loaded: LoadedSource, import_span: Option<Span>) {
        let identity = self.loader.source_identity(Some(&path), &loaded.name);
        if let Some(existing) = identity
            .as_ref()
            .and_then(|key| self.source_modules.get(key))
            .copied()
        {
            self.graph.by_path.insert(path.clone(), existing);
            self.record_source_provenance(existing, Some(&path));
            if let Some(span) = import_span {
                self.check_cycle(existing, span);
            }
            return;
        }
        // A different provider can reuse a display filename, but not its spans
        // or cached NodeIds. ParseCache already rejects a mismatched SourceId.
        let occupied = self
            .graph
            .modules
            .iter()
            .any(|module| self.sm.file(module.source).name() == loaded.name);
        let source = if self.cache.is_some() && !occupied {
            self.sm.intern(loaded.name, loaded.text).0
        } else {
            self.sm.add(loaded.name, loaded.text)
        };
        let id = self.graph.alloc_module(path.clone(), source);
        if let Some(identity) = identity {
            self.source_modules.insert(identity, id);
        }
        self.record_source_provenance(id, Some(&path));
        self.visit_state.push(VisitState::Unvisited);
        self.visit(id, source);
    }

    fn record_source_provenance(&mut self, id: ModuleId, path: Option<&ModulePath>) {
        let module = self.graph.get(id);
        let binding = path.unwrap_or(&module.path).clone();
        let name = self.sm.file(module.source).name();
        let owner = self
            .loader
            .source_identity(path, name)
            .map(|identity| identity.owner);
        let root = self.loader.source_root(path);
        let generated = self.loader.is_generated(path);
        self.graph
            .record_source_provenance(id, binding, owner, root, generated);
    }

    /// Loads the synthetic `std.build` module (Phase 44 increment 4). It has no
    /// on-disk source, so it is allocated directly; a repeated import reuses the
    /// already-registered module.
    fn visit_std_build(&mut self, requested: ModulePath, span: Span) {
        self.register_path(&requested, span);
        if let Some(existing) = self.graph.module_for(&requested) {
            self.check_cycle(existing, span);
            return;
        }
        let source = self
            .sm
            .add("<std.build>".to_string(), STD_BUILD_SOURCE.to_string());
        let id = self.graph.alloc_module(requested, source);
        self.visit_state.push(VisitState::Unvisited);
        self.visit(id, source);
    }

    /// Resolves an import of a reserved standard-library root (`core`/`alloc`/
    /// `std`, Phase 50 §2.1). A user source file that would shadow the root is
    /// rejected (Phase 43 **E4313**); otherwise the embedded Phase 50 skeleton
    /// supplies the module, and a module the skeleton does not define is an
    /// ordinary not-found (**E4301**). Importing a library module performs no
    /// runtime initialization (Phase 50 §2.4 / Phase 43/45).
    fn visit_reserved_root(&mut self, root: Layer, requested: ModulePath, span: Span) {
        if self.loader.load(&requested).is_ok() {
            // Report a reserved-root collision once per path: the path may be
            // requested again by the on-demand prelude load (Phase 50 I2).
            if self.reserved_collisions.insert(requested.to_string()) {
                self.diagnostics
                    .push(reserved_root_collision(root, &requested, span));
            }
            return;
        }
        match stdlib::source(&requested) {
            Some(source) => self.visit_embedded(requested, source, span),
            None => {
                // `import core.iter_adapters.IteratorMethods;` names a *declaration* whose
                // module is the parent path, the same shape as an ordinary
                // `import module.Decl` (Phase 48 §5.6 named extension imports).
                // The parent is an embedded standard-library module, so load it
                // and let resolution bind the declaration; treating the whole
                // path as an unknown module would make every standard-library
                // extension pack unreachable (Phase 50 §3.4).
                if let Some(parent) = requested.parent() {
                    if let Some(parent_source) = stdlib::source(&parent) {
                        self.visit_embedded(parent, parent_source, span);
                        return;
                    }
                }
                let expected = requested
                    .relative_file()
                    .to_string_lossy()
                    .replace('\\', "/");
                self.diagnostics
                    .push(not_found(&requested, span, &self.root_dir, &expected));
            }
        }
    }

    /// Loads an embedded standard-library module. It has no on-disk source, so
    /// it is allocated directly (like `std.build`); a repeated import reuses the
    /// already-registered module.
    fn visit_embedded(&mut self, path: ModulePath, text: &str, span: Span) {
        self.register_path(&path, span);
        // Keep the compatibility import and canonical HTTP namespace on the
        // same module so types and native declarations have one identity.
        let canonical = if path.segments() == [sym("std"), sym("http")] {
            ModulePath::new([sym("std"), sym("net"), sym("http")])
        } else {
            path.clone()
        };
        if let Some(existing) = self.graph.module_for(&canonical) {
            if path != canonical {
                self.graph.by_path.insert(path, existing);
            }
            self.check_cycle(existing, span);
            return;
        }
        // A persistent parse cache keys spans by SourceId. Canonical and
        // compatibility imports share a single embedded source across requests.
        let name = format!("<stdlib:{canonical}>");
        let source = if self.cache.is_some()
            && !self
                .graph
                .modules
                .iter()
                .any(|m| self.sm.file(m.source).name() == name)
        {
            self.sm.intern(name, text).0
        } else {
            self.sm.add(name, text)
        };
        let aliased = path != canonical;
        let id = self.graph.alloc_module(canonical, source);
        if aliased {
            self.graph.by_path.insert(path, id);
        }
        self.visit_state.push(VisitState::Unvisited);
        self.visit(id, source);
    }

    fn try_load(&mut self, path: &ModulePath) -> Option<LoadedSource> {
        self.loader.load(path).ok()
    }

    fn check_cycle(&mut self, existing: ModuleId, span: Span) {
        if self.visit_state[existing.0 as usize] != VisitState::InProgress {
            return;
        }
        let start = self
            .stack
            .iter()
            .position(|module| *module == existing)
            .unwrap_or(0);
        let mut chain: Vec<String> = self.stack[start..]
            .iter()
            .map(|module| self.graph.get(*module).path.to_string())
            .collect();
        chain.push(self.graph.get(existing).path.to_string());
        self.diagnostics.push(
            Diagnostic::error(
                IMPORT_CYCLE,
                format!("import cycle detected: {}", chain.join(" -> ")),
            )
            .with_primary(span, "cycle detected here"),
        );
    }

    /// Records a logical path for host-independent case-collision detection.
    fn register_path(&mut self, path: &ModulePath, span: Span) {
        let key = path.case_key();
        match self.lower_paths.get(&key) {
            Some(previous) if previous != path => {
                let previous = previous.clone();
                self.diagnostics.push(
                    Diagnostic::error(
                        PATH_COLLISION,
                        format!(
                            "module path collision: `{previous}` and `{path}` differ only by case"
                        ),
                    )
                    .with_primary(span, format!("collides with `{previous}`")),
                );
            }
            Some(_) => {}
            None => {
                self.lower_paths.insert(key, path.clone());
            }
        }
    }
}

/// The reserved standard-library layer whose root namespace `path` begins with,
/// if any (Phase 50 §2.1). The exact packaging is implementation-defined; this
/// implementation reserves `core`/`alloc`/`std` as logical roots, so a user
/// source file under one of them would shadow the library root.
fn reserved_root(path: &ModulePath) -> Option<Layer> {
    path.segments()
        .first()
        .and_then(|segment| Layer::of_root(segment.as_ref()))
}

/// Whether `text` mentions `name` as a whole identifier (Phase 50 I2 §2.5). Used
/// to decide, at discovery time, whether an on-demand prelude library module
/// (`core.cmp`/`core.iter`) is needed. A match inside a comment or string is a
/// false positive that only loads an unused declaration; it never changes name
/// resolution.
fn mentions_identifier(text: &str, name: &str) -> bool {
    if name.is_empty() {
        return false;
    }
    let bytes = text.as_bytes();
    let needle = name.as_bytes();
    let is_ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut from = 0;
    while let Some(offset) = text[from..].find(name) {
        let start = from + offset;
        let end = start + needle.len();
        let before_ok = start == 0 || !is_ident(bytes[start - 1]);
        let after_ok = end >= bytes.len() || !is_ident(bytes[end]);
        if before_ok && after_ok {
            return true;
        }
        from = start + 1;
        if from >= text.len() {
            break;
        }
    }
    false
}

fn collect_imports(krate: &Crate) -> Vec<ImportDecl> {
    krate
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Import(decl) => Some(decl.clone()),
            // Phase 49 §7.1: an integrated C import is discovered as a module
            // import of its generated namespace name, so the generated module
            // is loaded and `name.member` resolves.
            Item::CImport(decl) => Some(ImportDecl {
                id: decl.id,
                span: decl.span,
                path: vec![decl.alias.clone()],
                segment_spans: vec![decl.alias_span],
                alias: None,
                alias_span: None,
                // A generated C namespace is a module, not a declaration, so it
                // is never a re-export (S22 refuses the form at parsing).
                exported: false,
            }),
            _ => None,
        })
        .collect()
}

/// Records deduplicated import bindings, warning on exact duplicates and
/// rejecting two different targets bound to one local name. Two explicit
/// aliases that collide are **E4309**; any other collision is **E4304**.
fn record_imports(imports: &[ImportDecl]) -> (Vec<ImportBinding>, Vec<Diagnostic>) {
    let mut bindings: Vec<ImportBinding> = Vec::new();
    let mut diagnostics = Vec::new();
    let mut seen: HashMap<Symbol, (Vec<Symbol>, Span, bool)> = HashMap::new();

    for decl in imports {
        if decl.path.is_empty() {
            continue;
        }
        let local_name = decl
            .alias
            .clone()
            .or_else(|| decl.path.last().cloned())
            .unwrap_or_else(|| sym("<error>"));
        let key = format_path(&decl.path);

        // Phase 43 rev 10 (A43-05): a binding named after a built-in type is
        // legal but ambiguous - the module wins in expression position
        // (`i32.typeid()` resolves `i32` to the module), while the type name
        // keeps working in type position. Warn once per binding and keep it.
        if crate::table::PRELUDE_TYPES.contains(&local_name.as_ref()) {
            diagnostics.push(
                Diagnostic::warning(
                    SHADOWING_IMPORT,
                    format!(
                        "the import binding `{local_name}` shadows the built-in type `{local_name}`"
                    ),
                )
                .with_primary(decl.span, "this binding shadows a built-in type")
                .with_note(Diagnostic::note(
                    "in expression position the module wins (`i32.typeid()` resolves `i32` to the module); the built-in type still works in type position - rename the alias to avoid the ambiguity",
                )),
            );
        }

        if let Some((previous_path, previous_span, previous_alias)) = seen.get(&local_name) {
            if *previous_path == decl.path {
                diagnostics.push(
                    Diagnostic::warning(DUPLICATE_IMPORT, format!("duplicate import of `{key}`"))
                        .with_primary(decl.span, "duplicate import ignored"),
                );
                // S22: `import a.b.Name;` followed by `export import a.b.Name;`
                // is one binding - the second is a duplicate - but the
                // re-export intent must not be lost to the dedupe.
                if decl.exported {
                    if let Some(existing) = bindings
                        .iter_mut()
                        .find(|binding| binding.local_name == local_name)
                    {
                        existing.exported = true;
                    }
                }
            } else {
                let alias_collision = *previous_alias && decl.alias.is_some();
                let (code, message) = if alias_collision {
                    (
                        ALIAS_COLLISION,
                        format!("import alias `{local_name}` is already bound"),
                    )
                } else {
                    (
                        CONFLICTING_IMPORT,
                        format!("the import binding `{local_name}` is already bound"),
                    )
                };
                diagnostics.push(
                    Diagnostic::error(code, message)
                        .with_primary(decl.span, "conflicting binding")
                        .with_note(Diagnostic::note("first binding").with_primary(
                            *previous_span,
                            format!("`{}`", format_path(previous_path)),
                        )),
                );
            }
            continue;
        }

        seen.insert(
            local_name.clone(),
            (decl.path.clone(), decl.span, decl.alias.is_some()),
        );
        let local_name_span = decl
            .alias_span
            .or_else(|| decl.segment_spans.last().copied())
            .unwrap_or(decl.span);
        bindings.push(ImportBinding {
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

    (bindings, diagnostics)
}

fn not_found(path: &ModulePath, span: Span, root_dir: &str, expected: &str) -> Diagnostic {
    Diagnostic::error(MODULE_NOT_FOUND, format!("module `{path}` was not found"))
        .with_primary(span, "not found")
        .with_note(Diagnostic::note(format!(
            "searched logical root: {root_dir}"
        )))
        .with_note(Diagnostic::note(format!("expected: {expected}")))
}

/// **E4313** for the reserved root `root` (the `core`/`alloc`/`std` layer
/// root whose namespace `path` begins with). The condition is the Phase 50
/// generalization of Phase 43's reserved-`std` rule; the wording names the
/// specific colliding root.
fn reserved_root_collision(root: Layer, path: &ModulePath, span: Span) -> Diagnostic {
    let name = root.name();
    Diagnostic::error(
        RESERVED_ROOTS,
        format!("`{name}` is a reserved standard-library layer root"),
    )
    .with_primary(
        span,
        format!("user source may not define `{path}` under the reserved `{name}` root"),
    )
    .with_note(Diagnostic::note(format!(
        "`{name}` names the TypedNative `{name}` library layer and cannot be shadowed",
    )))
}

fn format_path(path: &[Symbol]) -> String {
    path.iter()
        .map(|segment| segment.to_string())
        .collect::<Vec<_>>()
        .join(".")
}

/// The final path component without its `.tn` extension.
fn module_stem(name: &str) -> String {
    Path::new(name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(name)
        .to_string()
}

/// A segment must be a valid TypedNative identifier; names are diagnosed, never
/// normalized (`my-file` is not rewritten to `my_file`).
pub(crate) fn valid_segment(segment: &str) -> bool {
    let mut chars = segment.chars();
    match chars.next() {
        Some(first) if first.is_alphabetic() || first == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_alphanumeric() || c == '_')
}

/// Collects, in source order, the module prefixes named by fully-qualified
/// paths (`engine.world.World` names the module `engine.world`). The final
/// segment is always the item, so it is never part of the prefix.
fn collect_qualified_module_refs(krate: &Crate) -> Vec<(Vec<Symbol>, Span)> {
    let mut refs = QualifiedRefs::default();
    for item in &krate.items {
        walk_item(item, &mut refs);
    }
    refs.refs
}

#[derive(Default)]
struct QualifiedRefs {
    seen: HashSet<String>,
    refs: Vec<(Vec<Symbol>, Span)>,
    /// In-scope local names (function/block scopes): a field access on a local
    /// must not be mistaken for a module-qualified path.
    locals: Vec<HashSet<Symbol>>,
}

impl QualifiedRefs {
    fn push_scope(&mut self) {
        self.locals.push(HashSet::new());
    }

    fn pop_scope(&mut self) {
        self.locals.pop();
    }

    fn bind(&mut self, name: &Symbol) {
        if let Some(scope) = self.locals.last_mut() {
            scope.insert(name.clone());
        }
    }

    fn is_local(&self, name: &Symbol) -> bool {
        self.locals.iter().any(|scope| scope.contains(name))
    }

    fn add(&mut self, segments: &[Symbol], span: Span) {
        if segments.len() < 2 {
            return;
        }
        let prefix = &segments[..segments.len() - 1];
        let key = prefix
            .iter()
            .map(|segment| segment.as_ref())
            .collect::<Vec<_>>()
            .join(".");
        if self.seen.insert(key) {
            self.refs.push((prefix.to_vec(), span));
        }
    }
}

fn walk_item(item: &Item, refs: &mut QualifiedRefs) {
    match item {
        // Phase 55 §2.2: the selected arm is expanded before resolution; every
        // arm is visited here so a qualified path inside it is rewritten.
        Item::ItemWhen(decl) => {
            for (_, items, _) in &decl.arms {
                for item in items {
                    walk_item(item, refs);
                }
            }
            if let Some((items, _)) = &decl.else_items {
                for item in items {
                    walk_item(item, refs);
                }
            }
        }
        // Phase 55 §2.2: the body is spliced before the final resolution; the
        // probe still walks it so a qualified path inside is rewritten once.
        Item::ForType(decl) => {
            for item in &decl.body {
                walk_item(item, refs);
            }
        }
        Item::Export(decl) => walk_item(&decl.item, refs),
        Item::Internal(decl) => walk_item(&decl.item, refs),
        Item::Struct(decl) => {
            for generic in &decl.generics {
                walk_generic(generic, refs);
            }
            for field in &decl.fields {
                walk_type(&field.ty, refs);
            }
            // S21: the body's methods are part of the declaration (their
            // signatures and bodies reference this module's names too).
            for method in &decl.methods {
                walk_method(method, refs);
            }
        }
        Item::Enum(decl) => {
            for generic in &decl.generics {
                walk_generic(generic, refs);
            }
            for variant in &decl.variants {
                for payload in &variant.payload {
                    walk_type(payload, refs);
                }
            }
        }
        Item::Fn(decl) => {
            for generic in &decl.generics {
                walk_generic(generic, refs);
            }
            for param in &decl.params {
                walk_type(&param.ty, refs);
            }
            if let Some(ret) = &decl.ret {
                walk_type(ret, refs);
            }
            if let Some(clause) = &decl.where_clause {
                walk_predicate(clause, refs);
            }
            refs.push_scope();
            for param in &decl.params {
                refs.bind(&param.name);
            }
            walk_block(&decl.body, refs);
            refs.pop_scope();
        }
        Item::Class(decl) => {
            for generic in &decl.generics {
                walk_generic(generic, refs);
            }
            if let Some(base) = &decl.base {
                walk_type(base, refs);
            }
            for iface in &decl.interfaces {
                walk_type(iface, refs);
            }
            for member in &decl.members {
                match member {
                    ClassMember::Field(field) => walk_type(&field.ty, refs),
                    ClassMember::Method(method) => walk_method(method, refs),
                }
            }
        }
        Item::Interface(decl) => {
            for generic in &decl.generics {
                walk_generic(generic, refs);
            }
            for sup in &decl.supers {
                walk_type(sup, refs);
            }
            for method in &decl.methods {
                walk_method(method, refs);
            }
        }
        Item::Distinct(decl) => walk_type(&decl.base, refs),
        Item::Extend(decl) => {
            walk_type(&decl.target, refs);
            for method in &decl.methods {
                walk_method(method, refs);
            }
        }
        Item::Implements(decl) => {
            walk_type(&decl.ty, refs);
            for iface in &decl.interfaces {
                walk_type(iface, refs);
            }
            for method in &decl.methods {
                walk_method(method, refs);
            }
        }
        Item::TypeAlias(decl) => walk_type(&decl.ty, refs),
        Item::TypePredicate(decl) => {
            for generic in &decl.generics {
                walk_generic(generic, refs);
            }
            walk_predicate(&decl.formula, refs);
        }
        Item::Const(decl) => {
            if let Some(ty) = &decl.ty {
                walk_type(ty, refs);
            }
            if let Some(init) = &decl.init {
                walk_expr(init, refs);
            }
        }
        Item::Global(decl) => {
            if let Some(ty) = &decl.ty {
                walk_type(ty, refs);
            }
            if let Some(init) = &decl.init {
                walk_expr(init, refs);
            }
        }
        Item::Import(_)
        | Item::CImport(_)
        | Item::Overload(_)
        | Item::BuildInput(_)
        // `build generator` is retired (phase 55 §2.4); its body is never walked.
        | Item::BuildGenerator(_) => {}
    }
}

fn walk_generic(generic: &GenericParam, refs: &mut QualifiedRefs) {
    for bound in &generic.bounds {
        walk_type(bound, refs);
    }
}

fn walk_method(method: &MethodDecl, refs: &mut QualifiedRefs) {
    for param in &method.params {
        walk_type(&param.ty, refs);
    }
    if let Some(ret) = &method.ret {
        walk_type(ret, refs);
    }
    if let Some(body) = &method.body {
        refs.push_scope();
        for param in &method.params {
            refs.bind(&param.name);
        }
        walk_block(body, refs);
        refs.pop_scope();
    }
}

fn walk_type(ty: &TypeRef, refs: &mut QualifiedRefs) {
    match &ty.kind {
        TypeRefKind::Path { segments } => {
            let names: Vec<Symbol> = segments
                .iter()
                .map(|segment| segment.name.clone())
                .collect();
            refs.add(&names, ty.span);
            for segment in segments {
                for arg in &segment.args {
                    walk_type(arg, refs);
                }
            }
        }
        TypeRefKind::Tuple(elems) => {
            for elem in elems {
                walk_type(elem, refs);
            }
        }
        TypeRefKind::Array { elem, .. } => walk_type(elem, refs),
        TypeRefKind::Slice(elem)
        | TypeRefKind::Optional(elem)
        | TypeRefKind::PackExpansion(elem)
        | TypeRefKind::Access { ty: elem, .. } => walk_type(elem, refs),
        TypeRefKind::Func { params, ret, .. } => {
            for param in params {
                walk_type(param, refs);
            }
            walk_type(ret, refs);
        }
        TypeRefKind::Const(_) | TypeRefKind::Error => {}
    }
}

fn walk_predicate(expr: &PredicateExpr, refs: &mut QualifiedRefs) {
    match expr {
        PredicateExpr::Target { .. } => {}
        PredicateExpr::Property { ty, .. } | PredicateExpr::Compare { ty, .. } => {
            walk_type(ty, refs)
        }
        PredicateExpr::ConstCompare { left, right, .. } => {
            for operand in [left, right] {
                match operand.index_base() {
                    Some(base) => walk_type(&base, refs),
                    None => walk_type(operand, refs),
                }
            }
        }
        PredicateExpr::Satisfies { ty, iface, .. } => {
            walk_type(ty, refs);
            walk_type(iface, refs);
        }
        PredicateExpr::Apply { args, .. } => {
            for arg in args {
                walk_type(arg, refs);
            }
        }
        PredicateExpr::Not(inner, _) | PredicateExpr::Paren(inner, _) => {
            walk_predicate(inner, refs)
        }
        PredicateExpr::And(a, b, _) | PredicateExpr::Or(a, b, _) => {
            walk_predicate(a, refs);
            walk_predicate(b, refs);
        }
        PredicateExpr::Literal { .. } => {}
    }
}

fn walk_pattern(pat: &Pat, refs: &mut QualifiedRefs) {
    match &pat.kind {
        PatKind::Wild | PatKind::None | PatKind::Literal(_) | PatKind::Range { .. } => {}
        PatKind::Binding { name, .. } => refs.bind(name),
        PatKind::Result { sub, .. } => walk_pattern(sub, refs),
        PatKind::Tuple(elems) => {
            for elem in elems {
                walk_pattern(elem, refs);
            }
        }
        PatKind::Struct { fields, .. } => {
            for (_, sub) in fields {
                if let Some(sub) = sub {
                    walk_pattern(sub, refs);
                }
            }
        }
        PatKind::Enum { args, .. } => {
            for arg in args {
                walk_pattern(arg, refs);
            }
        }
        PatKind::Or(alts) => {
            for alt in alts {
                walk_pattern(alt, refs);
            }
        }
    }
}

fn walk_block(block: &Block, refs: &mut QualifiedRefs) {
    refs.push_scope();
    for stmt in &block.stmts {
        walk_stmt(stmt, refs);
    }
    refs.pop_scope();
}

fn walk_match(scrutinee: &Expr, arms: &[MatchArm], refs: &mut QualifiedRefs) {
    walk_expr(scrutinee, refs);
    for arm in arms {
        refs.push_scope();
        walk_pattern(&arm.pat, refs);
        if let Some(guard) = &arm.guard {
            walk_expr(guard, refs);
        }
        walk_block(&arm.body, refs);
        refs.pop_scope();
    }
}

fn walk_stmt(stmt: &Stmt, refs: &mut QualifiedRefs) {
    match &stmt.kind {
        StmtKind::Let {
            placeholder_name,
            ty,
            init,
            pat,
            ..
        } => {
            if let Some(ty) = ty {
                walk_type(ty, refs);
            }
            if let Some(init) = init {
                walk_expr(init, refs);
            }
            // A destructuring `let` binds through `pat`; the placeholder name
            // is the `<tuple>` sentinel and must not enter the scope
            // (CR-ast-03).
            if pat.is_none() {
                refs.bind(placeholder_name);
            }
            if let Some(pat) = pat {
                walk_pattern(pat, refs);
            }
        }
        StmtKind::Expr(expr) => walk_expr(expr, refs),
        StmtKind::Item(item) => walk_item(item, refs),
        StmtKind::If { cond, then, els } => {
            walk_expr(cond, refs);
            walk_block(then, refs);
            if let Some(els) = els {
                walk_stmt(els, refs);
            }
        }
        StmtKind::IfLet {
            scrutinee,
            then,
            els,
            ..
        } => {
            walk_expr(scrutinee, refs);
            walk_block(then, refs);
            if let Some(els) = els {
                walk_stmt(els, refs);
            }
        }
        StmtKind::Match { scrutinee, arms } => walk_match(scrutinee, arms, refs),
        StmtKind::While { cond, body } => {
            walk_expr(cond, refs);
            walk_block(body, refs);
        }
        StmtKind::WhileLet {
            scrutinee, body, ..
        } => {
            walk_expr(scrutinee, refs);
            walk_block(body, refs);
        }
        StmtKind::Region { body }
        | StmtKind::Parallel { body, .. }
        // Phase 47 §4: a `concurrent`/`spawn` body names references like any block.
        | StmtKind::Concurrent { body }
        | StmtKind::Spawn { body } => {
            walk_block(body, refs)
        }
        // Phase 47 §24: the region's phase boundary names nothing to resolve.
        StmtKind::Join => {}
        StmtKind::When { arms, else_block } => {
            for (predicate, body) in arms {
                walk_predicate(predicate, refs);
                walk_block(body, refs);
            }
            if let Some(block) = else_block {
                walk_block(block, refs);
            }
        }
        StmtKind::For { iter, body, .. } => {
            walk_expr(iter, refs);
            walk_block(body, refs);
        }
        StmtKind::ForType { types, body, .. } => {
            for ty in types {
                walk_type(ty, refs);
            }
            walk_block(body, refs);
        }
        StmtKind::ForField { of, body, .. } => {
            walk_type(of, refs);
            walk_block(body, refs);
        }
        StmtKind::ForItem { of, body, .. } => {
            walk_expr(of, refs);
            walk_block(body, refs);
        }
        StmtKind::Break | StmtKind::Continue => {}
        StmtKind::Return(value) => {
            if let Some(value) = value {
                walk_expr(value, refs);
            }
        }
    }
}

fn walk_expr(expr: &Expr, refs: &mut QualifiedRefs) {
    match &expr.kind {
        ExprKind::Literal(_) | ExprKind::Path(_) | ExprKind::Error => {}
        ExprKind::Binary { lhs, rhs, .. } => {
            walk_expr(lhs, refs);
            walk_expr(rhs, refs);
        }
        ExprKind::Unary { operand, .. } => walk_expr(operand, refs),
        ExprKind::Call { callee, args } => {
            walk_expr(callee, refs);
            for arg in args {
                walk_expr(arg, refs);
            }
        }
        ExprKind::Arg { value, .. } => walk_expr(value, refs),
        ExprKind::TypeRef(ty) => walk_type(ty, refs),
        ExprKind::Field { base, .. } => {
            // Flatten a path-rooted chain into a qualified-path candidate.
            let mut segments = Vec::new();
            let mut cursor = expr;
            loop {
                match &cursor.kind {
                    ExprKind::Field { base, name, .. } => {
                        segments.push(name.clone());
                        cursor = base.as_ref();
                    }
                    ExprKind::Path(name) => {
                        segments.push(name.clone());
                        break;
                    }
                    _ => break,
                }
            }
            if matches!(cursor.kind, ExprKind::Path(_)) {
                segments.reverse();
                // A field access on an in-scope local (`b.c`) is not a module
                // reference, even if a file named `b.tn` exists.
                if segments
                    .first()
                    .map(|root| !refs.is_local(root))
                    .unwrap_or(false)
                {
                    refs.add(&segments, expr.span);
                }
            } else {
                walk_expr(base, refs);
            }
        }
        ExprKind::Index { base, index } => {
            walk_expr(base, refs);
            walk_expr(index, refs);
        }
        ExprKind::Projection { base, handle } => {
            walk_expr(base, refs);
            walk_expr(handle, refs);
        }
        ExprKind::StructLit { fields, .. } => {
            for field in fields {
                if let Some(value) = &field.value {
                    walk_expr(value, refs);
                }
            }
        }
        ExprKind::VariantStructLit { base, fields, .. } => {
            walk_expr(base, refs);
            for field in fields {
                if let Some(value) = &field.value {
                    walk_expr(value, refs);
                }
            }
        }
        ExprKind::ContextualVariant { .. } => {}
        ExprKind::Template { parts } => {
            for part in parts {
                if let TemplatePart::Interp(inner) = part {
                    walk_expr(inner, refs);
                }
            }
        }
        ExprKind::Is { scrutinee, ty } => {
            walk_expr(scrutinee, refs);
            walk_type(ty, refs);
        }
        ExprKind::TryElse { operand, residual } => {
            walk_expr(operand, refs);
            match residual {
                ElseResidual::Return => {}
                ElseResidual::Bind { body, .. } => walk_block(body, refs),
                ElseResidual::Fallback(expr) => walk_expr(expr, refs),
            }
        }
        ExprKind::Move(operand) => walk_expr(operand, refs),
        // Phase 47 §3: the awaited operand's references are its own.
        ExprKind::Await(operand) => walk_expr(operand, refs),
        ExprKind::ParallelFor { lowered, .. } => walk_expr(lowered, refs),
        ExprKind::Closure { params, ret, body } => {
            for param in params {
                walk_type(&param.ty, refs);
            }
            if let Some(ret) = ret {
                walk_type(ret, refs);
            }
            refs.push_scope();
            for param in params {
                refs.bind(&param.name);
            }
            walk_block(body, refs);
            refs.pop_scope();
        }
        ExprKind::Tuple(elems) | ExprKind::Array(elems) => {
            for elem in elems {
                walk_expr(elem, refs);
            }
        }
        // Phase 54 §2.6 item 3: `[value; N]` walks both operands.
        ExprKind::ArrayRepeat { value, count } => {
            walk_expr(value, refs);
            walk_expr(count, refs);
        }
        ExprKind::Block(block) => walk_block(block, refs),
        ExprKind::If { cond, then, els } => {
            walk_expr(cond, refs);
            walk_block(then, refs);
            if let Some(els) = els {
                walk_expr(els, refs);
            }
        }
        // Phase 46 §2 (P46.2.u7): a match expression walks its scrutinee, arm
        // guards and arm bodies like the statement form.
        ExprKind::Match { scrutinee, arms } => walk_match(scrutinee, arms, refs),
        ExprKind::ResultCtor { value, .. } => walk_expr(value, refs),
        ExprKind::Range { start, end, .. } => {
            if let Some(start) = start {
                walk_expr(start, refs);
            }
            if let Some(end) = end {
                walk_expr(end, refs);
            }
        }
        ExprKind::Assign { target, value, .. } => {
            walk_expr(target, refs);
            walk_expr(value, refs);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn async_without_import_loads_the_canonical_task_and_drop_protocol() {
        let mut sm = SourceMap::new();
        let src = sm.add("main.tn", "async function answer(): i32 { return 42; }");
        let mut loader = MapLoader::new(&[]);
        let mut found = discover(&mut loader, &mut sm, src);
        assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
        assert!(found
            .graph
            .module_for(&ModulePath::new([sym("core"), sym("task")]))
            .is_some());
        let resolved = crate::resolve_modules(&found.graph, &mut found.asts);
        assert!(resolved.errors.is_empty(), "{:?}", resolved.errors);
        assert!(resolved.res.task_def.is_some());
        assert!(resolved.res.destructor_iface.is_some());
    }

    #[test]
    fn a_cancelled_parse_does_not_poison_the_next_analysis() {
        let mut sources = SourceMap::new();
        let source = sources.add(
            "cancelled.tn",
            "function first(): void {}\nfunction second(): void {}\n",
        );
        let mut cache = ParseCache::new();
        diag::cancel::cancel();
        let (cancelled, _) = cache.parse(&mut sources, source, parser::ParseFeatures::default());
        diag::cancel::reset();
        assert!(cancelled.items.is_empty());
        let (complete, errors) =
            cache.parse(&mut sources, source, parser::ParseFeatures::default());
        assert!(errors.is_empty());
        assert_eq!(
            complete.items.len(),
            2,
            "a cancelled prefix is never a reusable syntax tree"
        );
    }
    use std::fs;
    /// In-memory loader: maps exact root-relative file names to text, so case
    /// collisions can be exercised on any host.
    struct MapLoader {
        files: HashMap<String, String>,
    }

    impl MapLoader {
        fn new(files: &[(&str, &str)]) -> MapLoader {
            MapLoader {
                files: files
                    .iter()
                    .map(|(name, text)| ((*name).to_string(), (*text).to_string()))
                    .collect(),
            }
        }
    }

    impl ModuleLoader for MapLoader {
        fn load(&mut self, path: &ModulePath) -> Result<LoadedSource, String> {
            let relative = path.relative_file().to_string_lossy().replace('\\', "/");
            match self.files.get(&relative) {
                Some(text) => Ok(LoadedSource {
                    name: relative.clone(),
                    text: text.clone(),
                }),
                None => Err(relative),
            }
        }
    }

    #[test]
    fn flatten_rechecks_imported_keys_even_when_the_root_is_cached() {
        let mut cache = ParseCache::new();
        let mut sm = SourceMap::new();
        let src = sm.add(
            "main.tn",
            r#"
            import std.json as j;
            import model.Part as Piece;
            @derive(FromJson) struct Whole {
                id: i32, @serde(flatten) part: Piece<i32>?,
            }
        "#,
        );
        for conflict in [false, true, false] {
            let alias = if conflict { "id" } else { "old" };
            let child = format!(
                r#"
                import std.json;
                @derive(FromJson) export struct Part<T> {{
                    @serde(alias="{alias}") data:T,
                }}
            "#
            );
            let mut loader = MapLoader::new(&[("model.tn", &child)]);
            let result = discover_with_semantics_and_cache(
                &mut loader,
                &mut sm,
                src,
                parser::ParseFeatures::default(),
                &|_| None,
                Some(&mut cache),
            );
            if conflict {
                assert!(
                    result.diagnostics.iter().any(|d| d
                        .message
                        .contains("duplicate serialized field name or alias")),
                    "{:?}",
                    result.diagnostics
                );
            } else {
                assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
                assert_eq!(
                    result.asts[0]
                        .items
                        .iter()
                        .filter(|i| matches!(i, Item::Implements(_)))
                        .count(),
                    1
                );
            }
        }
        assert!(cache.stats().hits >= 2);
    }

    fn discover_map(root: &str, files: &[(&str, &str)]) -> Discovery {
        let mut sm = SourceMap::new();
        let text = files
            .iter()
            .find(|entry| entry.0 == root)
            .map(|entry| entry.1)
            .unwrap_or("");
        let src = sm.add(root.to_string(), text);
        let mut loader = MapLoader::new(files);
        discover(&mut loader, &mut sm, src)
    }

    fn workspace_target() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("target")
    }

    fn make_tree(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = workspace_target()
            .join("tn_tests")
            .join("phase43")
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

    fn discover_fs(dir: &Path, root: &str) -> Discovery {
        let mut sm = SourceMap::new();
        let text = fs::read_to_string(dir.join(root)).unwrap();
        let src = sm.add(root.to_string(), text);
        let mut loader = FsModuleLoader::new(dir);
        discover(&mut loader, &mut sm, src)
    }

    fn codes(discovery: &Discovery) -> Vec<String> {
        discovery
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code.clone())
            .collect()
    }

    fn has(discovery: &Discovery, code: &str) -> bool {
        codes(discovery).iter().any(|candidate| candidate == code)
    }

    fn paths(discovery: &Discovery) -> Vec<String> {
        // Phase 50 I2 §2.5: an on-demand prelude library module
        // (`core.result`/`core.cmp`/`core.iter`) is excluded from the
        // user-module listing.
        let prelude = crate::prelude::prelude_library_modules();
        discovery
            .graph
            .modules
            .iter()
            .map(|module| module.path.to_string())
            .filter(|path| !prelude.contains(&path.as_str()))
            .collect()
    }

    fn module(path: &[&str]) -> ModulePath {
        ModulePath::new(path.iter().map(|segment| sym(segment)))
    }

    /// Namespace mapping with in-memory source reads; no host tree is created.
    struct AliasLoader {
        mapper: FsModuleLoader,
        files: HashMap<PathBuf, String>,
    }

    impl ModuleLoader for AliasLoader {
        fn load(&mut self, path: &ModulePath) -> Result<LoadedSource, String> {
            let (root, relative) = self.mapper.source_location(path);
            let file = pkg::fs::lexical_path(&root.join(relative));
            self.files
                .get(&file)
                .map(|text| LoadedSource {
                    name: file.to_string_lossy().into_owned(),
                    text: text.clone(),
                })
                .ok_or_else(|| file.display().to_string())
        }

        fn source_identity(
            &self,
            path: Option<&ModulePath>,
            name: &str,
        ) -> Option<ModuleSourceIdentity> {
            self.mapper.source_identity(path, name)
        }

        fn source_root(
            &self,
            path: Option<&ModulePath>,
        ) -> Option<crate::modules::ModuleSourceRoot> {
            self.mapper.source_root(path)
        }

        fn is_generated(&self, path: Option<&ModulePath>) -> bool {
            self.mapper.is_generated(path)
        }
    }

    fn discover_aliases(
        root: &str,
        files: &[(&str, &str)],
        mapper: FsModuleLoader,
        cached: bool,
    ) -> (Discovery, SourceMap) {
        let root = pkg::fs::lexical_path(Path::new(root));
        let mut loader = AliasLoader {
            mapper,
            files: files
                .iter()
                .map(|(name, text)| (pkg::fs::lexical_path(Path::new(name)), text.to_string()))
                .collect(),
        };
        let mut sm = SourceMap::new();
        let src = sm.add(
            root.to_string_lossy().into_owned(),
            loader.files[&root].clone(),
        );
        let mut cache = ParseCache::new();
        let discovery = discover_with_semantics_and_cache(
            &mut loader,
            &mut sm,
            src,
            parser::ParseFeatures::default(),
            &|_| None,
            cached.then_some(&mut cache),
        );
        (discovery, sm)
    }

    fn alias_mapper() -> FsModuleLoader {
        FsModuleLoader::new("alias-test/app")
            .with_root("a", "alias-test/lib")
            .with_root_owner("a", SourceOwner::Package(pkg::graph::PackageInstanceId(0)))
            .with_root("b", "alias-test/lib")
            .with_root_owner("b", SourceOwner::Package(pkg::graph::PackageInstanceId(0)))
    }

    #[test]
    fn namespace_aliases_share_one_module_in_cached_and_uncached_discovery() {
        for cached in [false, true] {
            let (d, _) = discover_aliases(
                "alias-test/app/main.tn",
                &[
                    (
                        "alias-test/app/main.tn",
                        "import a.value as left; import b.value as right;",
                    ),
                    (
                        "alias-test/lib/value.tn",
                        "export function answer(): i32 { return 42; }",
                    ),
                ],
                alias_mapper(),
                cached,
            );
            assert!(d.diagnostics.is_empty(), "{:?}", d.diagnostics);
            assert_eq!(
                d.graph.module_for(&module(&["a", "value"])),
                d.graph.module_for(&module(&["b", "value"]))
            );
            assert_eq!(d.graph.len(), 2);
            assert_eq!(d.asts.len(), 2);
        }
    }

    #[test]
    fn unknown_provider_roots_do_not_merge_by_backing_filename() {
        for cached in [false, true] {
            let (d, _) = discover_aliases(
                "alias-test/app/main.tn",
                &[
                    (
                        "alias-test/app/main.tn",
                        "import a.value as left; import b.value as right;",
                    ),
                    ("alias-test/lib/value.tn", "export struct Value {}"),
                ],
                FsModuleLoader::new("alias-test/app")
                    .with_root("a", "alias-test/lib")
                    .with_root("b", "alias-test/lib"),
                cached,
            );
            assert!(d.diagnostics.is_empty(), "{:?}", d.diagnostics);
            let a = d.graph.module_for(&module(&["a", "value"])).unwrap();
            let b = d.graph.module_for(&module(&["b", "value"])).unwrap();
            assert_ne!(a, b);
            assert_ne!(d.graph.get(a).source, d.graph.get(b).source);
        }
    }

    #[test]
    fn finalized_graph_retains_generated_provenance_independent_of_alias_and_filename() {
        for cached in [false, true] {
            let owner = SourceOwner::Product {
                package: pkg::graph::PackageInstanceId(0),
                product: 7,
            };
            let mapper = FsModuleLoader::new("alias-test/app")
                .with_root("a", "alias-test/plain-products")
                .with_root_owner("a", owner.clone())
                .with_generated_root("b", "alias-test/plain-products")
                .with_root_owner("b", owner.clone());
            let (d, _) = discover_aliases(
                "alias-test/app/main.tn",
                &[
                    (
                        "alias-test/app/main.tn",
                        "import a.value as left; import b.value as right;",
                    ),
                    (
                        "alias-test/plain-products/value.tn",
                        "export struct Value {}",
                    ),
                ],
                mapper,
                cached,
            );
            assert!(d.diagnostics.is_empty(), "{:?}", d.diagnostics);
            let graph = d.graph.clone();
            assert!(graph.is_frozen());
            let a = module(&["a", "value"]);
            let b = module(&["b", "value"]);
            let id = graph.module_for(&a).unwrap();
            assert_eq!(graph.module_for(&b), Some(id));
            let source = graph.get(id).source;
            assert_eq!(graph.source_owner(source), Some(&owner));
            assert!(graph.is_generated_source(source));
            assert!(graph
                .relocated_module_path(&a, Path::new("alias-test/plain-products/renamed.tn"))
                .is_none());

            for (path, alias) in [(a, "a"), (b, "b")] {
                let binding = graph.source_root(&path).unwrap();
                assert_eq!(
                    binding.directory,
                    pkg::fs::lexical_path(Path::new("alias-test/plain-products"))
                );
                assert_eq!(binding.logical_prefix, module(&[alias]));
            }
        }
    }

    #[test]
    fn finalized_graph_retains_each_alias_actual_root_instead_of_inferred_depth() {
        let owner = SourceOwner::Package(pkg::graph::PackageInstanceId(0));
        let mapper = FsModuleLoader::new("alias-test/app")
            .with_root("a", "alias-test/lib")
            .with_root_owner("a", owner.clone())
            .with_root("b", "alias-test/lib/nested")
            .with_root_owner("b", owner.clone());
        let (d, _) = discover_aliases(
            "alias-test/app/main.tn",
            &[
                (
                    "alias-test/app/main.tn",
                    "import a.nested.value as left; import b.value as right;",
                ),
                ("alias-test/lib/nested/value.tn", "export struct Value {}"),
            ],
            mapper,
            true,
        );
        assert!(d.diagnostics.is_empty(), "{:?}", d.diagnostics);
        let a = module(&["a", "nested", "value"]);
        let b = module(&["b", "value"]);
        assert_eq!(d.graph.module_for(&a), d.graph.module_for(&b));
        assert_eq!(
            d.graph.source_root(&a).unwrap().directory,
            pkg::fs::lexical_path(Path::new("alias-test/lib"))
        );
        assert_eq!(
            d.graph.source_root(&b).unwrap().directory,
            pkg::fs::lexical_path(Path::new("alias-test/lib/nested"))
        );
        assert_eq!(
            d.graph.source_root(&a).unwrap().logical_prefix,
            module(&["a"])
        );
        assert_eq!(
            d.graph.source_root(&b).unwrap().logical_prefix,
            module(&["b"])
        );
        let input = d.graph.source_root(&module(&["main"])).unwrap();
        assert_eq!(
            input.directory,
            pkg::fs::lexical_path(Path::new("alias-test/app"))
        );
        assert!(input.logical_prefix.is_empty());
        let destination = pkg::fs::lexical_path(Path::new("alias-test/lib/nested/renamed.tn"));
        assert_eq!(
            d.graph.relocated_module_path(&a, &destination),
            Some(module(&["a", "nested", "renamed"]))
        );
        assert_eq!(
            d.graph.relocated_module_path(&b, &destination),
            Some(module(&["b", "renamed"]))
        );
        assert!(d
            .graph
            .relocated_module_path(&b, Path::new("alias-test/lib/outside.tn"))
            .is_none());
        assert!(d
            .graph
            .relocated_module_path(&b, Path::new("alias-test/lib/nested/invalid-name.tn"))
            .is_none());
        assert!(d
            .graph
            .relocated_module_path(&b, Path::new("alias-test/lib/nested/not_source.txt"))
            .is_none());

        assert!(!d
            .graph
            .is_generated_source(d.graph.get(d.graph.main()).source));
    }

    #[test]
    fn namespace_alias_diamond_reuses_one_leaf() {
        for cached in [false, true] {
            let (d, _) = discover_aliases(
                "alias-test/app/main.tn",
                &[
                    ("alias-test/app/main.tn", "import left; import right;"),
                    ("alias-test/app/left.tn", "import a.value;"),
                    ("alias-test/app/right.tn", "import b.value;"),
                    ("alias-test/lib/value.tn", "export struct Value {}"),
                ],
                alias_mapper(),
                cached,
            );
            assert!(d.diagnostics.is_empty(), "{:?}", d.diagnostics);
            assert_eq!(d.graph.len(), 4);
            assert_eq!(
                d.graph.module_for(&module(&["a", "value"])),
                d.graph.module_for(&module(&["b", "value"]))
            );
        }
    }

    #[test]
    fn namespace_alias_cycles_are_import_edges_but_qualified_self_references_are_not() {
        for cached in [false, true] {
            let (cycle, _) = discover_aliases(
                "alias-test/app/main.tn",
                &[
                    ("alias-test/app/main.tn", "import a.value;"),
                    (
                        "alias-test/lib/value.tn",
                        "import b.value; export struct Value {}",
                    ),
                ],
                alias_mapper(),
                cached,
            );
            assert!(has(&cycle, IMPORT_CYCLE), "{:?}", cycle.diagnostics);
            assert_eq!(cycle.graph.len(), 2);
            let (qualified, _) = discover_aliases(
                "alias-test/app/main.tn",
                &[
                    ("alias-test/app/main.tn", "import a.value;"),
                    (
                        "alias-test/lib/value.tn",
                        "export struct Value {} function f(x: b.value.Value): void {}",
                    ),
                ],
                alias_mapper(),
                cached,
            );
            assert!(
                !has(&qualified, IMPORT_CYCLE),
                "{:?}",
                qualified.diagnostics
            );
            assert_eq!(qualified.graph.len(), 2);
        }
    }

    #[test]
    fn root_input_imported_through_a_namespace_alias_is_still_a_cycle() {
        for cached in [false, true] {
            let (d, _) = discover_aliases(
                "alias-test/app/main.tn",
                &[("alias-test/app/main.tn", "import own.main;")],
                FsModuleLoader::new("alias-test/app")
                    .with_source_owner(SourceOwner::Package(pkg::graph::PackageInstanceId(0)))
                    .with_root("own", "alias-test/app")
                    .with_root_owner(
                        "own",
                        SourceOwner::Package(pkg::graph::PackageInstanceId(0)),
                    ),
                cached,
            );
            assert!(has(&d, IMPORT_CYCLE), "{:?}", d.diagnostics);
            assert_eq!(d.graph.len(), 1);
        }
    }

    #[test]
    fn equal_filenames_in_distinct_package_or_product_providers_do_not_merge() {
        for cached in [false, true] {
            for owners in [
                [
                    SourceOwner::Package(pkg::graph::PackageInstanceId(0)),
                    SourceOwner::Package(pkg::graph::PackageInstanceId(1)),
                ],
                [
                    SourceOwner::Product {
                        package: pkg::graph::PackageInstanceId(0),
                        product: 0,
                    },
                    SourceOwner::Product {
                        package: pkg::graph::PackageInstanceId(0),
                        product: 1,
                    },
                ],
                [
                    SourceOwner::Package(pkg::graph::PackageInstanceId(0)),
                    SourceOwner::Product {
                        package: pkg::graph::PackageInstanceId(0),
                        product: 0,
                    },
                ],
            ] {
                let mapper = alias_mapper()
                    .with_root_owner("a", owners[0].clone())
                    .with_root_owner("b", owners[1].clone());
                let (d, _) = discover_aliases(
                    "alias-test/app/main.tn",
                    &[
                        (
                            "alias-test/app/main.tn",
                            "import a.value as left; import b.value as right;",
                        ),
                        ("alias-test/lib/value.tn", "export struct Value {}"),
                    ],
                    mapper,
                    cached,
                );
                assert!(d.diagnostics.is_empty(), "{:?}", d.diagnostics);
                let a = d.graph.module_for(&module(&["a", "value"])).unwrap();
                let b = d.graph.module_for(&module(&["b", "value"])).unwrap();
                assert_ne!(a, b);
                assert_ne!(d.graph.get(a).source, d.graph.get(b).source);
                let ids: Vec<_> = d
                    .asts
                    .iter()
                    .filter_map(|ast| match ast.items.first() {
                        Some(Item::Export(export)) => match export.item.as_ref() {
                            Item::Struct(item) => Some(item.id),
                            _ => None,
                        },
                        _ => None,
                    })
                    .collect();
                assert_eq!(ids.len(), 2);
                assert_ne!(ids[0], ids[1]);
            }
        }
    }

    #[test]
    fn discovers_root_and_relative_module() {
        let d = discover_map(
            "main.tn",
            &[
                ("main.tn", "import render.camera;\n"),
                ("render/camera.tn", "export struct Camera { fov: f32, }\n"),
            ],
        );
        assert!(d.diagnostics.is_empty(), "{:?}", d.diagnostics);
        assert_eq!(paths(&d), vec!["main", "render.camera"]);
        assert!(d.graph.is_frozen());
        assert_eq!(d.graph.get(d.graph.main()).path.to_string(), "main");
        assert_eq!(
            d.graph.module_for(&module(&["render", "camera"])),
            Some(ModuleId(1))
        );
        assert_eq!(
            d.graph
                .get(ModuleId(1))
                .path
                .relative_file()
                .to_string_lossy()
                .replace('\\', "/"),
            "render/camera.tn"
        );
    }

    #[test]
    fn result_only_program_stays_single_file() {
        // Phase 50 I2 fix: `Result` is compiler-provided, so naming it must not
        // load `core.result` nor switch the program onto the multi-module path.
        let d = discover_map(
            "main.tn",
            &[(
                "main.tn",
                "function f(x: i32): Result<i32, i32> { return Ok(x); }\n\
                 function main(): void { }\n",
            )],
        );
        assert!(d.diagnostics.is_empty(), "{:?}", d.diagnostics);
        assert_eq!(paths(&d), vec!["main"]);
        assert!(!d.needs_modules);
    }

    #[test]
    fn iterator_mention_loads_core_iter_and_switches_to_modules() {
        // Conversely, naming a library prelude member loads its module, so the
        // program is module-aware and can resolve the member.
        let d = discover_map(
            "main.tn",
            &[(
                "main.tn",
                "function consume(read it: Iterator<i32>): void { }\n\
                 function main(): void { }\n",
            )],
        );
        assert!(d.diagnostics.is_empty(), "{:?}", d.diagnostics);
        assert!(d.graph.module_for(&module(&["core", "iter"])).is_some());
        assert!(d.needs_modules);
    }

    #[test]
    fn discovers_nested_imports_deterministically() {
        let files = [
            ("main.tn", "import a;\n"),
            ("a.tn", "import a.b;\n"),
            ("a/b.tn", "import a.b.c;\n"),
            ("a/b/c.tn", "export function f() {}\n"),
        ];
        let first = discover_map("main.tn", &files);
        let second = discover_map("main.tn", &files);
        assert!(first.diagnostics.is_empty(), "{:?}", first.diagnostics);
        assert_eq!(paths(&first), vec!["main", "a", "a.b", "a.b.c"]);
        assert_eq!(paths(&first), paths(&second));
        for module in &first.graph.modules {
            assert_eq!(first.graph.module_for(&module.path), Some(module.id));
        }
    }

    #[test]
    fn item_import_discovers_defining_module() {
        let d = discover_map(
            "main.tn",
            &[
                ("main.tn", "import engine.world.World;\n"),
                ("engine/world.tn", "export struct World {}\n"),
            ],
        );
        assert!(d.diagnostics.is_empty(), "{:?}", d.diagnostics);
        assert!(d.graph.module_for(&module(&["engine", "world"])).is_some());
    }

    #[test]
    fn duplicate_import_dedupes_and_warns() {
        let d = discover_map(
            "main.tn",
            &[
                ("main.tn", "import a;\nimport a;\n"),
                ("a.tn", "export function f() {}\n"),
            ],
        );
        assert!(has(&d, DUPLICATE_IMPORT), "{:?}", d.diagnostics);
        assert!(!d.diagnostics.iter().any(|x| x.level == diag::Level::Error));
        let main = d.graph.get(d.graph.main());
        assert_eq!(main.imports.len(), 1);
    }

    #[test]
    fn conflicting_import_binding_is_rejected() {
        let d = discover_map(
            "main.tn",
            &[
                ("main.tn", "import a.b;\nimport c.b;\n"),
                ("a/b.tn", "export function f() {}\n"),
                ("c/b.tn", "export function g() {}\n"),
            ],
        );
        assert!(has(&d, CONFLICTING_IMPORT), "{:?}", d.diagnostics);
    }

    #[test]
    fn colliding_import_aliases_report_e4309() {
        let d = discover_map(
            "main.tn",
            &[
                ("main.tn", "import a.f as util;\nimport b.g as util;\n"),
                ("a.tn", "export function f() {}\n"),
                ("b.tn", "export function g() {}\n"),
            ],
        );
        assert!(has(&d, ALIAS_COLLISION), "{:?}", d.diagnostics);
        assert!(!has(&d, CONFLICTING_IMPORT), "{:?}", d.diagnostics);
    }

    #[test]
    fn detects_import_cycle_with_chain() {
        let d = discover_map("a.tn", &[("a.tn", "import b;\n"), ("b.tn", "import a;\n")]);
        let cycle = d
            .diagnostics
            .iter()
            .find(|x| x.code == IMPORT_CYCLE)
            .expect("E4303");
        assert!(cycle.message.contains("a -> b -> a"), "{}", cycle.message);
    }

    #[test]
    fn missing_module_reports_searched_root_and_path() {
        let d = discover_map("main.tn", &[("main.tn", "import a.b.c;\n")]);
        let not_found = d
            .diagnostics
            .iter()
            .find(|x| x.code == MODULE_NOT_FOUND)
            .expect("E4301");
        assert!(not_found.message.contains("a.b.c"), "{}", not_found.message);
        assert!(
            not_found
                .children
                .iter()
                .any(|note| note.message.contains("a/b/c.tn")),
            "{:?}",
            not_found.children
        );
    }

    #[test]
    fn case_collision_is_diagnosed_host_independently() {
        let d = discover_map(
            "main.tn",
            &[
                ("main.tn", "import Math;\nimport math;\n"),
                ("Math.tn", "export function f() {}\n"),
                ("math.tn", "export function g() {}\n"),
            ],
        );
        assert!(has(&d, PATH_COLLISION), "{:?}", d.diagnostics);
    }

    #[test]
    fn declaration_import_does_not_collide_with_sibling_module() {
        // `engine.World` is a declaration in `engine.tn`; `engine.world` is the
        // module `engine/world.tn`. They must not be treated as a case
        // collision, even on a case-insensitive filesystem.
        let dir = make_tree(
            "item_vs_module_case",
            &[
                ("main.tn", "import engine.world;\nimport engine.World;\n"),
                ("engine.tn", "export struct World { v: i32 }\n"),
                (
                    "engine/world.tn",
                    "export function w(): i32 { return 1; }\n",
                ),
            ],
        );
        let d = discover_fs(&dir, "main.tn");
        assert!(!has(&d, PATH_COLLISION), "{:?}", d.diagnostics);
        assert!(
            paths(&d).iter().any(|p| p == "engine.world"),
            "{:?}",
            paths(&d)
        );
        assert!(paths(&d).iter().any(|p| p == "engine"), "{:?}", paths(&d));
    }

    #[test]
    fn local_field_base_is_not_a_module_ref() {
        // `b.c` on a local `b` must not load an unrelated `b.tn` (which imports
        // `main`, fabricating a cycle).
        let dir = make_tree(
            "local_shadow",
            &[
                (
                    "main.tn",
                    "struct P { c: i32 }\nfunction main(): void { let b = P(3); print(b.c); }\n",
                ),
                ("b.tn", "import main;\nfunction f(): void { }\n"),
            ],
        );
        let d = discover_fs(&dir, "main.tn");
        assert!(!has(&d, IMPORT_CYCLE), "{:?}", d.diagnostics);
    }

    #[test]
    fn invalid_root_filename_is_rejected() {
        let d = discover_map("bad-name.tn", &[("bad-name.tn", "")]);
        assert!(has(&d, INVALID_FILENAME), "{:?}", d.diagnostics);
    }

    #[test]
    fn reserved_std_root_collision_is_rejected() {
        let d = discover_map(
            "main.tn",
            &[
                ("main.tn", "import std.math;\n"),
                (
                    "std/math.tn",
                    "export function sqrt(x: f32): f32 { return x; }\n",
                ),
            ],
        );
        assert!(has(&d, RESERVED_ROOTS), "{:?}", d.diagnostics);
    }

    /// Phase 50 I1 extends the E4313 reserved-root condition from `std` to the
    /// `core` and `alloc` layer roots; each colliding root is named.
    #[test]
    fn reserved_core_and_alloc_root_collisions_are_rejected() {
        for (root, import, module) in [
            ("core", "import core.mem;\n", "core/mem.tn"),
            ("alloc", "import alloc.unique;\n", "alloc/unique.tn"),
        ] {
            let d = discover_map(
                "main.tn",
                &[
                    ("main.tn", import),
                    (module, "export function f(): i32 { return 1; }\n"),
                ],
            );
            let e4313 = d
                .diagnostics
                .iter()
                .find(|diag| diag.code == RESERVED_ROOTS)
                .unwrap_or_else(|| panic!("{root}: expected E4313, got {:?}", d.diagnostics));
            assert!(
                e4313.message.contains(&format!("`{root}`")),
                "{}",
                e4313.message
            );
        }
    }

    #[test]
    fn std_import_without_library_is_not_found() {
        let d = discover_map("main.tn", &[("main.tn", "import std.missing_module;\n")]);
        assert!(has(&d, MODULE_NOT_FOUND), "{:?}", d.diagnostics);
        assert!(!has(&d, RESERVED_ROOTS), "{:?}", d.diagnostics);
    }

    #[test]
    fn std_build_is_a_builtin_module() {
        // Phase 44 increment 4: `std.build` is synthetic and resolves without a
        // file on disk — but ONLY while visiting a `build.tn`.
        let build = discover_map("build.tn", &[("build.tn", "import std.build;\n")]);
        assert!(build.diagnostics.is_empty(), "{:?}", build.diagnostics);
        assert!(!has(&build, MODULE_NOT_FOUND), "{:?}", build.diagnostics);
        assert!(!has(&build, RESERVED_ROOTS), "{:?}", build.diagnostics);
        assert!(
            paths(&build).iter().any(|path| path == "std.build"),
            "{:?}",
            paths(&build)
        );

        // In an ordinary source, `std.build` remains an unavailable `std` path.
        let plain = discover_map("main.tn", &[("main.tn", "import std.build;\n")]);
        assert!(has(&plain, MODULE_NOT_FOUND), "{:?}", plain.diagnostics);
        assert!(
            !paths(&plain).iter().any(|path| path == "std.build"),
            "{:?}",
            paths(&plain)
        );
    }

    /// Discovery with visible logical-root aliases (Phase 43 rev 7): the same
    /// as [`discover_fs`] plus `(name, source directory)` bindings. Returns the
    /// `SourceMap` so a test can inspect loaded text.
    fn discover_fs_with_roots(
        dir: &Path,
        root: &str,
        roots: &[(&str, &str)],
    ) -> (Discovery, SourceMap) {
        let mut sm = SourceMap::new();
        let text = fs::read_to_string(dir.join(root)).unwrap();
        let src = sm.add(root.to_string(), text);
        let mut loader = FsModuleLoader::new(dir);
        for (name, sub) in roots {
            loader = loader.with_root(*name, dir.join(sub));
        }
        let discovery = discover(&mut loader, &mut sm, src);
        (discovery, sm)
    }

    /// Like [`discover_fs_with_roots`], but registers each root as a **generated**
    /// namespace (Phase 49 §7.1), so a bare alias resolves `<alias>.tn`.
    fn discover_fs_with_generated_roots(
        dir: &Path,
        root: &str,
        roots: &[(&str, &str)],
    ) -> (Discovery, SourceMap) {
        let mut sm = SourceMap::new();
        let text = fs::read_to_string(dir.join(root)).unwrap();
        let src = sm.add(root.to_string(), text);
        let mut loader = FsModuleLoader::new(dir);
        for (name, sub) in roots {
            loader = loader.with_generated_root(*name, dir.join(sub));
        }
        let discovery = discover(&mut loader, &mut sm, src);
        (discovery, sm)
    }

    #[test]
    fn root_alias_redirects_the_first_segment() {
        let dir = make_tree(
            "root_alias",
            &[
                ("main.tn", "import render.camera;\n"),
                (
                    "render/camera.tn",
                    "export function legacy(): i32 { return 1; }\n",
                ),
                (
                    "src/runtime/render/camera.tn",
                    "export function aliased(): i32 { return 2; }\n",
                ),
            ],
        );
        // Without the alias the legacy search finds `render/camera.tn`.
        let plain = discover_fs(&dir, "main.tn");
        assert!(plain.diagnostics.is_empty(), "{:?}", plain.diagnostics);
        assert!(plain
            .graph
            .module_for(&module(&["render", "camera"]))
            .is_some());

        // With `render` aliased to `src/runtime/render`, the alias wins.
        let (aliased, sm) =
            discover_fs_with_roots(&dir, "main.tn", &[("render", "src/runtime/render")]);
        assert!(aliased.diagnostics.is_empty(), "{:?}", aliased.diagnostics);
        let id = aliased
            .graph
            .module_for(&module(&["render", "camera"]))
            .expect("aliased module");
        // The logical path is unchanged; identity is still root + relative path.
        assert_eq!(
            aliased
                .graph
                .get(id)
                .path
                .relative_file()
                .to_string_lossy()
                .replace('\\', "/"),
            "render/camera.tn"
        );
        assert!(
            sm.file(aliased.graph.get(id).source)
                .text()
                .contains("return 2"),
            "the aliased directory's file must be loaded"
        );
    }

    /// A bare **generated** root alias resolves to `<alias>.tn` inside the
    /// aliased directory (Phase 49 §7.1 / Phase 44 §18), so a generated
    /// namespace module can be imported directly.
    #[test]
    fn generated_bare_root_alias_loads_its_namespace_module() {
        let dir = make_tree(
            "bare_alias",
            &[
                ("main.tn", "import sqlite;\n"),
                (
                    "gen/sqlite.tn",
                    "export function open(): i32 { return 0; }\n",
                ),
            ],
        );
        let (d, sm) = discover_fs_with_generated_roots(&dir, "main.tn", &[("sqlite", "gen")]);
        assert!(d.diagnostics.is_empty(), "{:?}", d.diagnostics);
        let id = d
            .graph
            .module_for(&module(&["sqlite"]))
            .expect("generated namespace module");
        assert!(sm.file(d.graph.get(id).source).text().contains("open"));
    }

    /// An ordinary (non-generated) bare root alias keeps the unchanged Phase 43
    /// behavior: it names a directory, never `<alias>.tn` (issue 3).
    #[test]
    fn ordinary_bare_root_alias_does_not_load_a_module_file() {
        let dir = make_tree(
            "bare_alias_plain",
            &[
                ("main.tn", "import render;\n"),
                ("gen/render.tn", "export function f(): i32 { return 0; }\n"),
            ],
        );
        let (d, _sm) = discover_fs_with_roots(&dir, "main.tn", &[("render", "gen")]);
        assert!(
            d.graph.module_for(&module(&["render"])).is_none(),
            "a non-generated bare alias must not resolve `<alias>.tn`"
        );
    }

    /// Phase 49 §7.1: an integrated C import is discovered as a module import
    /// of its generated namespace name.
    #[test]
    fn integrated_c_import_discovers_the_generated_namespace() {
        let dir = make_tree(
            "c_import",
            &[
                ("main.tn", "import c \"sqlite3.h\" as sqlite;\n"),
                (
                    "gen/sqlite.tn",
                    "export function open(): i32 { return 0; }\n",
                ),
            ],
        );
        let (d, _sm) = discover_fs_with_generated_roots(&dir, "main.tn", &[("sqlite", "gen")]);
        assert!(d.diagnostics.is_empty(), "{:?}", d.diagnostics);
        assert!(d.graph.module_for(&module(&["sqlite"])).is_some());
        let main = d.graph.get(d.graph.main());
        assert_eq!(main.imports.len(), 1);
        assert_eq!(main.imports[0].local_name.as_ref(), "sqlite");
        assert_eq!(main.imports[0].path, vec![sym("sqlite")]);
    }

    #[test]
    fn undeclared_first_segment_keeps_the_root_search() {
        let dir = make_tree(
            "root_alias_fallback",
            &[
                ("main.tn", "import sibling;\n"),
                ("sibling.tn", "export function f(): i32 { return 1; }\n"),
            ],
        );
        let (d, _sm) = discover_fs_with_roots(&dir, "main.tn", &[("render", "src/runtime/render")]);
        assert!(d.diagnostics.is_empty(), "{:?}", d.diagnostics);
        assert!(d.graph.module_for(&module(&["sibling"])).is_some());
    }

    #[test]
    fn std_alias_is_not_supplied_as_a_directory() {
        // The Phase 44 table always carries a synthetic `std` root; discovery
        // still treats `std.build` as builtin and other `std.*` as unavailable.
        let dir = make_tree("root_alias_std", &[("build.tn", "import std.build;\n")]);
        let (d, _sm) = discover_fs_with_roots(
            &dir,
            "build.tn",
            &[("std", "std"), ("render", "src/runtime/render")],
        );
        assert!(d.diagnostics.is_empty(), "{:?}", d.diagnostics);
        assert!(paths(&d).iter().any(|path| path == "std.build"));
    }

    #[test]
    fn qualified_path_loads_module_without_import() {
        let d = discover_map(
            "main.tn",
            &[
                (
                    "main.tn",
                    "function main(): void { let w: engine.world.World = engine.world.spawn(1); }\n",
                ),
                (
                    "engine/world.tn",
                    "export struct World { id: i32 }\n\
                     export function spawn(id: i32): World { return World(id); }\n",
                ),
            ],
        );
        assert!(d.diagnostics.is_empty(), "{:?}", d.diagnostics);
        assert_eq!(paths(&d), vec!["main", "engine.world"]);
        assert!(d.graph.is_frozen());
    }

    #[test]
    fn match_pattern_fields_do_not_load_same_named_modules() {
        let d = discover_map(
            "main.tn",
            &[
                (
                    "main.tn",
                    r#"
struct Endpoint { port: i32 }
function main(addr: Endpoint?): i32 {
    match (addr) {
        some(server) if server.port > 0 => { let port = server.port; },
        else => {},
    }
    let port = match (addr) {
        some(client) => { client.port },
        none => 0,
    };
    return port + config.default_port();
}
"#,
                ),
                ("server.tn", "import main;"),
                ("client.tn", "import main;"),
                (
                    "config.tn",
                    "export function default_port(): i32 { return 53; }",
                ),
            ],
        );
        assert!(d.diagnostics.is_empty(), "{:?}", d.diagnostics);
        assert_eq!(paths(&d), vec!["main", "config"]);
    }

    #[test]
    fn qualified_path_loads_deep_module_prefix() {
        let d = discover_map(
            "main.tn",
            &[
                (
                    "main.tn",
                    "function main(): void { let v = app.engine.world.spawn(1); }\n",
                ),
                (
                    "app/engine/world.tn",
                    "export function spawn(id: i32): i32 { return id; }\n",
                ),
            ],
        );
        assert!(d.diagnostics.is_empty(), "{:?}", d.diagnostics);
        assert!(
            paths(&d).iter().any(|path| path == "app.engine.world"),
            "{:?}",
            paths(&d)
        );
    }

    #[test]
    fn missing_qualified_module_is_not_diagnosed_at_discovery() {
        // A fully-qualified path that names no known module is reported by
        // resolution, not as **E4301** during discovery.
        let d = discover_map(
            "main.tn",
            &[(
                "main.tn",
                "function main(): void { let v = nope.mod.f(); }\n",
            )],
        );
        assert!(!has(&d, MODULE_NOT_FOUND), "{:?}", d.diagnostics);
        assert_eq!(paths(&d), vec!["main"]);
    }

    #[test]
    fn fs_discovers_root_and_nested_modules() {
        let dir = make_tree(
            "fs_nested",
            &[
                ("main.tn", "import render.camera;\n"),
                ("render/camera.tn", "import render.mesh;\n"),
                ("render/mesh.tn", "export struct Mesh {}\n"),
            ],
        );
        let d = discover_fs(&dir, "main.tn");
        assert!(d.diagnostics.is_empty(), "{:?}", d.diagnostics);
        assert_eq!(paths(&d), vec!["main", "render.camera", "render.mesh"]);
        assert!(d.graph.is_frozen());
    }

    #[test]
    fn fs_missing_module_and_bad_filename() {
        let dir = make_tree(
            "fs_missing",
            &[("main.tn", "import nope;\n"), ("bad-name.tn", "")],
        );
        let missing = discover_fs(&dir, "main.tn");
        assert!(has(&missing, MODULE_NOT_FOUND), "{:?}", missing.diagnostics);
        let bad = discover_fs(&dir, "bad-name.tn");
        assert!(has(&bad, INVALID_FILENAME), "{:?}", bad.diagnostics);
    }
}
