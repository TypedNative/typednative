//! Phase 49C: the restricted pre-discovery generation stage for `import c`.
//!
//! An integrated C import (spec §7) requests a **generated namespace**. This
//! stage runs before `ModuleGraph` freeze, invokes the 49B translator
//! ([`ffi_c`]) for each request, and feeds the result through the Phase 44
//! namespace-root provider as the canonical `GeneratedSource(ProductId)`
//! (§7.3). It adds **no** new cache or dependency system: the effective action
//! inputs (target, defines, include roots, language mode, frontend/tool
//! identity, the primary header, and every observed transitive include) are
//! folded into a deterministic [`ActionKey`], and the producing action is
//! recorded in the [`GenerationState`] exactly like a declared build action.
//!
//! Generation is **transactional** (§7.7): every request is translated and
//! keyed before anything is committed, so a failed generation leaves no
//! partially visible namespace. Clean and incremental results are equivalent
//! because a changed observed include changes the key (stale products are
//! never used).
//!
//! The stage is orchestration-only over the existing Phase 44 identity: it
//! appends a synthetic action to the [`ActionGraph`], a `GeneratedSource`
//! product plus root to the [`BuildGraph`], and records the outcome. It never
//! runs a process; the bounded 49B frontend is an in-process library.

use std::path::{Path, PathBuf};

use diag::Diagnostic;
use ffi_c::{translate_header, TargetProfile, TranslateOptions};
use pkg::graph::{PackageGraph, PackageId};
use span::Span;
use symbol::Symbol;

use crate::actions::{
    ActionGraph, ActionId, ActionKey, BuildAction, ExecutionConstraint, Hermeticity, ToolRef,
};
use crate::buildgraph::{BuildGraph, LinkedHeaderRoot, ProductKind, TargetId};
use crate::state::{action_identity, action_state_key, product_state_key, GenerationState};

/// The generator identity folded into every integrated C import key. The 49B
/// frontend is an in-process bounded parser, so its identity is the compiler's
/// own versioned frontend rather than a host `clang` path (spec §7.6).
///
/// **Bump obligation:** this string participates in both the action and disk
/// cache keys. Any change to the 49B translator's observable output (supported
/// mapping, emitted source shape, diagnostics that affect acceptance) MUST bump
/// the `/1` suffix, or a stale cached namespace may be reused across the change.
pub const C_IMPORT_TOOL_IDENTITY: &str = "typenative-ffi-c/1";

/// An invalid `import c` provider clause / generated-namespace identity
/// (spec §9, 49C). The parser owns the syntax half; the stage reuses this code
/// for a header that cannot be located as a declared input.
pub const INVALID_C_IMPORT: &str = "E4923";
/// An integrated C import action failed to produce its generated output
/// (reused from the Phase 44 action executor, spec §7.7).
pub const C_IMPORT_EXECUTION_FAILED: &str = "E4433";
/// An integrated C import observed a header outside its declared capabilities
/// (Phase 42 Layer C reuse, spec §7.5): the package root and every declared
/// include root are the only ambient-free inputs. A quoted `#include` that
/// escapes them, or an absolute primary header outside them, is undeclared.
pub const UNDECLARED_C_IMPORT_INPUT: &str = "E4209";

/// One `import c "header.h" as name;` request, collected from the root module
/// before `ModuleGraph` freeze.
#[derive(Clone, Debug)]
pub struct CImportRequest {
    /// The header path as written in the provider clause.
    pub header: String,
    /// The generated namespace name (the mandatory `as` name).
    pub alias: Symbol,
    pub span: Span,
    /// The package that owns the importing target.
    pub package: PackageId,
}

/// The declared capabilities and target identity of one generation stage
/// (spec §7.5/§7.6). Only these inputs are consulted; there is no ambient
/// file/tool access.
#[derive(Clone, Debug)]
pub struct CImportOptions {
    pub target: TargetProfile,
    pub include_paths: Vec<PathBuf>,
    /// A system header root (spec §7.5/§7.6 `sysroot`). It is appended to the
    /// quoted-include search roots for the bounded 49B frontend, extends the
    /// declared capability surface, and is folded into the cache key.
    pub sysroot: Option<PathBuf>,
    /// The header roots of the C libraries linked to the importing target, in link order
    /// (Phase 49 §7.9). They are searched first, are declared capabilities of the importer
    /// (§7.5) and are folded into the generator key.
    pub library_roots: Vec<LinkedHeaderRoot>,
    pub defines: Vec<(String, Option<String>)>,
    pub std: Option<String>,
    pub lang: Option<String>,
    pub tool_identity: String,
    pub target_triple: Option<String>,
    /// Whether this run may delete superseded generated directories
    /// (CR-build-08). `build`/`run` set it; a read-only command keeps the
    /// generated output it did not create and only records the new keys.
    pub prune: bool,
}

impl CImportOptions {
    pub fn new(target: TargetProfile) -> CImportOptions {
        CImportOptions {
            target,
            include_paths: Vec::new(),
            sysroot: None,
            library_roots: Vec::new(),
            defines: Vec::new(),
            std: None,
            lang: None,
            tool_identity: C_IMPORT_TOOL_IDENTITY.to_string(),
            target_triple: None,
            prune: true,
        }
    }

    /// The declared header roots: the package root is added by the caller, and
    /// every declared include root plus the optional sysroot forms the search
    /// and capability surface.
    fn declared_roots(&self) -> Vec<PathBuf> {
        let mut roots = self.include_paths.clone();
        if let Some(sysroot) = &self.sysroot {
            roots.push(sysroot.clone());
        }
        roots
    }

    /// The roots a header name is searched in, in order (Phase 49 §7.9 item 1): the linked
    /// libraries' roots, then the `--c-include`/sysroot roots. The package root follows them.
    fn search_roots(&self) -> Vec<PathBuf> {
        let mut roots: Vec<PathBuf> = self
            .library_roots
            .iter()
            .map(|root| root.dir.clone())
            .collect();
        roots.extend(self.declared_roots());
        roots
    }

    /// Builds the stage options for a `--target-triple` value (absent means the
    /// host default). An unsupported profile is **E4909** (spec §3.8), owned by
    /// 49A/49B.
    pub fn for_target_triple(triple: Option<&str>) -> Result<CImportOptions, Diagnostic> {
        let effective = match triple {
            Some(triple) => triple.to_string(),
            None => pkg::native::TargetAbi::host()
                .map(|abi| abi.triple().to_string())
                .unwrap_or_else(|| "x86_64-pc-windows-msvc".to_string()),
        };
        let target = ffi_c::resolve_target(&effective)
            .map_err(|diagnostic| Diagnostic::error(diagnostic.code, diagnostic.message.clone()))?;
        let mut options = CImportOptions::new(target);
        options.target_triple = Some(effective);
        Ok(options)
    }

    fn translate_options(&self) -> TranslateOptions {
        TranslateOptions {
            target: self.target,
            include_paths: self.search_roots(),
            defines: self.defines.clone(),
            std: self.std.clone(),
            lang: self.lang.clone(),
            export_declarations: true,
        }
    }
}

/// One committed integrated C import.
#[derive(Clone, Debug)]
pub struct GeneratedCImport {
    pub alias: Symbol,
    pub package: PackageId,
    pub product: crate::buildgraph::ProductId,
    pub action: ActionId,
    pub key: ActionKey,
    /// The package-relative generated module path (`<alias>.tn`).
    pub output: PathBuf,
    /// Every header opened during translation, in first-open order.
    pub observed_includes: Vec<PathBuf>,
}

/// The stage outcome: the committed imports plus any diagnostics. A non-empty
/// `diagnostics` implies `imports` is empty (transactional).
#[derive(Default)]
pub struct CImportGeneration {
    pub imports: Vec<GeneratedCImport>,
    pub diagnostics: Vec<Diagnostic>,
}

impl CImportGeneration {
    pub fn is_ok(&self) -> bool {
        self.diagnostics.is_empty()
    }
}

/// A fully planned, not-yet-committed generation.
struct Planned {
    request: CImportRequest,
    output: PathBuf,
    source: String,
    key: ActionKey,
    observed_includes: Vec<PathBuf>,
    /// The cache entry name (request key hex) for a fresh translation, so the
    /// commit phase can persist it. `None` for a cache hit or when no cache is
    /// configured.
    cache_entry: Option<String>,
}

/// Runs the restricted pre-discovery generation stage for `requests` without
/// an on-disk cache (the in-process path; unit tests and callers that do not
/// want persistence).
pub fn generate(
    packages: &PackageGraph,
    graph: &mut BuildGraph,
    actions: &mut ActionGraph,
    generations: &mut GenerationState,
    target: TargetId,
    requests: &[CImportRequest],
    options: &CImportOptions,
) -> CImportGeneration {
    generate_with_cache(
        packages,
        graph,
        actions,
        generations,
        target,
        requests,
        options,
        None,
    )
}

/// As [`generate`], reusing and persisting the generated namespace through the
/// Phase 44 Layer C action cache at `cache` (spec §7.2/§7.6): there is no
/// independent C-specific cache. A request whose primary header, options, and
/// observed transitive includes are unchanged is restored from disk without
/// re-translating; any change to those inputs is a different request key and a
/// fresh generation (clean and incremental results are equivalent). Cache IO
/// is best-effort and never fails a build.
#[allow(clippy::too_many_arguments)]
pub fn generate_with_cache(
    packages: &PackageGraph,
    graph: &mut BuildGraph,
    actions: &mut ActionGraph,
    generations: &mut GenerationState,
    target: TargetId,
    requests: &[CImportRequest],
    options: &CImportOptions,
    cache: Option<&Path>,
) -> CImportGeneration {
    if requests.is_empty() {
        return CImportGeneration::default();
    }
    let requests = dedup_requests(packages, requests, options);
    let mut diagnostics = Vec::new();
    let mut planned = Vec::new();
    for request in &requests {
        if let Some(entry) = plan(packages, request, options, cache, &mut diagnostics) {
            planned.push(entry);
        }
    }
    if !diagnostics.is_empty() {
        return CImportGeneration {
            imports: Vec::new(),
            diagnostics,
        };
    }

    // Phase 1 — filesystem writes. Nothing in the graphs is mutated until every
    // write succeeds, so a write failure cannot leave a partially generated
    // namespace visible (spec §7.7). Files this run created are rolled back on
    // failure; a pre-existing file with the same content key is left in place
    // (its bytes are identical because the key is content-derived).
    let mut written: Vec<(PathBuf, bool)> = Vec::new();
    for entry in &planned {
        let package = packages.get(entry.request.package);
        let full_output = package.root.join(&entry.output);
        let existed = full_output.is_file();
        let result = full_output
            .parent()
            .map(|parent| std::fs::create_dir_all(parent).map_err(|error| error.to_string()))
            .unwrap_or(Ok(()))
            .and_then(|_| {
                std::fs::write(&full_output, &entry.source).map_err(|error| error.to_string())
            });
        if let Err(error) = result {
            rollback_writes(&written);
            diagnostics.push(execution_error(
                &entry.request,
                format!(
                    "cannot write generated module `{}`: {error}",
                    entry.output.display()
                ),
            ));
            return CImportGeneration {
                imports: Vec::new(),
                diagnostics,
            };
        }
        written.push((full_output, existed));
        if let (Some(cache), Some(entry_name)) = (cache, &entry.cache_entry) {
            store_cache(
                cache,
                entry_name,
                &entry.key,
                &entry.observed_includes,
                &entry.source,
            );
        }
    }

    // Phase 2 — commit graph/state. This is infallible, so it cannot partially
    // fail; a non-empty `diagnostics` therefore implies `imports` is empty.
    let mut imports = Vec::new();
    for entry in planned {
        let action = BuildAction {
            id: ActionId(0), // assigned by `ActionGraph::push`
            package: entry.request.package,
            tool: ToolRef::System {
                name: options.tool_identity.clone(),
            },
            inputs: entry.observed_includes.clone(),
            outputs: vec![entry.output.clone()],
            args: Vec::new(),
            env: Vec::new(),
            execution: ExecutionConstraint::Host,
            hermeticity: Hermeticity::HostDependent,
            key: entry.key.clone(),
            span: entry.request.span,
            failure: None,
            observed: None,
        };
        let identity = action_identity(packages.get(entry.request.package), &action);
        let action_id = actions.push(action);
        let product = graph.add_generated_root(target, entry.request.alias.clone(), action_id);
        generations.record(
            &product_state_key(ProductKind::GeneratedSource, &identity),
            &action_state_key(&identity),
            &entry.key.0,
        );
        imports.push(GeneratedCImport {
            alias: entry.request.alias,
            package: entry.request.package,
            product,
            action: action_id,
            key: entry.key,
            output: entry.output,
            observed_includes: entry.observed_includes,
        });
    }
    prune_stale_generated_dirs(graph, target, packages, &imports, options.prune);
    CImportGeneration {
        imports,
        diagnostics,
    }
}

/// Removes the generated files this run created (best-effort) and any per-key
/// directory left empty, so a failed commit phase leaves no artifacts behind.
fn rollback_writes(written: &[(PathBuf, bool)]) {
    for (path, existed) in written {
        if !*existed {
            let _ = std::fs::remove_file(path);
        }
        if let Some(parent) = path.parent() {
            // `remove_dir` only succeeds when the directory is empty, so a
            // shared or pre-existing key directory is never removed.
            let _ = std::fs::remove_dir(parent);
        }
    }
}

/// Removes **this target's** superseded generated `<key>` directories, recorded
/// in a per-target manifest under `.tn-generated/` (CR-build-08). The old
/// implementation deleted every directory this run did not reference, so a
/// read-only command, a concurrent build, or a second target could remove a
/// module another run still depends on.
///
/// The manifest is `<package>/.tn-generated/.keys-<target>` and holds the hex
/// keys this target generated. Pruning only ever removes a key the manifest
/// names, so a foreign directory is never touched. A run that may not prune
/// (read-only) keeps the old keys on disk and records `previous ∪ current`, so
/// a later build can still remove them (spec §7.6).
fn prune_stale_generated_dirs(
    graph: &BuildGraph,
    target: TargetId,
    packages: &PackageGraph,
    imports: &[GeneratedCImport],
    prune: bool,
) {
    let Some(target_name) = graph.target(target).map(|target| target.name.to_string()) else {
        // No stable target identity: never attribute a directory to this run.
        return;
    };
    let mut current: std::collections::HashMap<PackageId, Vec<String>> =
        std::collections::HashMap::new();
    for import in imports {
        let hex = import
            .key
            .0
            .strip_prefix("sha256:")
            .unwrap_or(&import.key.0);
        current
            .entry(import.package)
            .or_default()
            .push(hex.to_string());
    }
    for (package, keys) in current {
        let generated_root = packages.get(package).root.join(".tn-generated");
        let manifest = generated_root.join(format!(".keys-{target_name}"));
        let previous = read_key_manifest(&manifest);
        if prune {
            for key in &previous {
                if keys.contains(key) || !is_generated_key(key) {
                    continue;
                }
                let dir = generated_root.join(key);
                if dir.is_dir() {
                    let _ = std::fs::remove_dir_all(&dir);
                }
            }
        }
        let mut recorded = if prune {
            keys
        } else {
            let mut union = previous;
            for key in keys {
                if !union.contains(&key) {
                    union.push(key);
                }
            }
            union
        };
        record_keys(&manifest, &mut recorded);
    }
}

/// The hex keys a previous run of this target recorded (empty when absent).
fn read_key_manifest(path: &std::path::Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .map(|text| {
            text.lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Records the keys a later run may prune (best-effort, sorted and deduped).
fn record_keys(path: &std::path::Path, keys: &mut Vec<String>) {
    keys.sort();
    keys.dedup();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut text = keys.join("\n");
    text.push('\n');
    let _ = std::fs::write(path, text);
}

/// A generated content-keyed directory name (`sha256:` hex without the prefix).
fn is_generated_key(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Deduplicates requests by `(package, resolved header, alias)` so two
/// spellings of one header under one alias (e.g. `include/x.h` and
/// `./include/x.h`) generate exactly once instead of colliding (spurious
/// E4429). A primary whose header cannot be resolved keeps its raw spelling as
/// the key, so a genuinely different missing header still reports its own
/// E4923. Declaration order is preserved (first occurrence wins).
fn dedup_requests<'a>(
    packages: &PackageGraph,
    requests: &'a [CImportRequest],
    options: &CImportOptions,
) -> Vec<&'a CImportRequest> {
    let roots = options.search_roots();
    let mut seen: Vec<(PackageId, String, String)> = Vec::new();
    let mut out = Vec::new();
    for request in requests {
        let package = packages.get(request.package);
        let resolved = resolve_header(&package.root, &request.header, &roots)
            .map(|path| span::hash::portable(&canonicalize(&path)))
            .unwrap_or_else(|| format!("<unresolved:{}>", request.header));
        let key = (
            request.package,
            resolved,
            request.alias.as_ref().to_string(),
        );
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        out.push(request);
    }
    out
}

/// Translates and keys one request without committing anything, reusing the
/// on-disk Layer C cache when `cache` is configured and the cached entry's
/// observed includes are unchanged.
fn plan(
    packages: &PackageGraph,
    request: &CImportRequest,
    options: &CImportOptions,
    cache: Option<&Path>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Planned> {
    let package = packages.get(request.package);
    let declared_roots = options.search_roots();
    let Some(header_path) = resolve_header(&package.root, &request.header, &declared_roots) else {
        diagnostics.push(
            Diagnostic::error(
                INVALID_C_IMPORT,
                format!(
                    "integrated C import `{}` does not name a readable header",
                    request.header
                ),
            )
            .with_primary(
                request.span,
                "header not found in the package root or declared header roots",
            )
            .with_note(Diagnostic::note(
                "declare the header as a build input under the package root or an include/sysroot root",
            ))
            .with_note(Diagnostic::note(searched_roots_note(options, &package.root))),
        );
        return None;
    };

    // The request key folds in every input known before translation: the
    // options, the primary header path and content, the owning package root,
    // and the alias. A cache hit restores the generated source and its
    // recorded action key without re-running the translator; the observed
    // includes are re-hashed, so a transitive change is a miss (spec §7.6). A
    // primary-read failure yields no key (and no cache), so translation runs
    // and reports the precise diagnostic.
    let request_hex = compute_request_key(options, &header_path, &package.root, request);
    if let (Some(cache), Some(request_hex)) = (cache, request_hex.as_deref()) {
        if let Some((key, observed_includes, source)) = try_cache_hit(cache, request_hex) {
            let output = generated_output(&key, request.alias.as_ref());
            return Some(Planned {
                request: request.clone(),
                output,
                source,
                key,
                observed_includes,
                cache_entry: None,
            });
        }
    }

    let translation = translate_header(&header_path, &options.translate_options());
    if !translation.is_ok() {
        for diagnostic in &translation.diagnostics {
            diagnostics.push(
                Diagnostic::error(diagnostic.code, diagnostic.message.clone()).with_primary(
                    request.span,
                    format!("required by `import c` ({})", diagnostic.origin.describe()),
                ),
            );
        }
        return None;
    }
    // Phase 49C §7.5: the importer receives declared capabilities only. The
    // package root and the declared include/sysroot roots are the entire
    // capability surface; a primary header or quoted include that escapes them
    // is **E4209** (Phase 42 Layer C), and nothing is committed.
    if !declared_capabilities(
        &package.root,
        &declared_roots,
        &translation.observed_includes,
        request,
        diagnostics,
    ) {
        return None;
    }
    let key = compute_key(
        options,
        &header_path,
        &translation.observed_includes,
        diagnostics,
    )?;
    let output = generated_output(&key, request.alias.as_ref());
    Some(Planned {
        request: request.clone(),
        output,
        source: translation.source,
        key,
        observed_includes: translation.observed_includes,
        cache_entry: request_hex,
    })
}

/// The package-relative generated module path for an action key and alias,
/// under the per-key `.tn-generated/<hex>/` tree (spec §7.6).
fn generated_output(key: &ActionKey, alias: &str) -> PathBuf {
    let hex = key.0.strip_prefix("sha256:").unwrap_or(&key.0);
    PathBuf::from(".tn-generated")
        .join(hex)
        .join(format!("{alias}.tn"))
}

/// Resolves the header in each search root in order (the linked libraries' roots, then the
/// declared include/sysroot roots) and finally relative to the package root (Phase 49 §7.9
/// item 1). A name with a directory component is searched relative to each root. An absolute path
/// is used as written.
fn resolve_header(root: &Path, header: &str, search_roots: &[PathBuf]) -> Option<PathBuf> {
    let as_written = Path::new(header);
    if as_written.is_absolute() && as_written.is_file() {
        return Some(as_written.to_path_buf());
    }
    for include in search_roots {
        let candidate = include.join(as_written);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let candidate = root.join(as_written);
    if candidate.is_file() {
        return Some(candidate);
    }
    None
}

/// The note of an unresolved header: every root that was searched, in order, naming the C library
/// each linked root belongs to (Phase 49 §7.9 item 2).
fn searched_roots_note(options: &CImportOptions, package_root: &Path) -> String {
    let mut parts: Vec<String> = options
        .library_roots
        .iter()
        .map(|root| {
            format!(
                "library `{}`: {}",
                root.library,
                span::hash::portable(&root.dir)
            )
        })
        .collect();
    parts.extend(
        options
            .declared_roots()
            .iter()
            .map(|root| format!("include root: {}", span::hash::portable(root))),
    );
    parts.push(format!(
        "package root: {}",
        span::hash::portable(package_root)
    ));
    format!("searched, in order: {}", parts.join("; "))
}

/// Verifies every header opened during translation lies under a declared
/// capability: the package root or one of the declared include roots
/// (spec §7.5, Phase 42 Layer C). Returns false and pushes **E4209** for each
/// escapee. Paths are canonicalized so a `..` escape is detected.
fn declared_capabilities(
    package_root: &Path,
    include_paths: &[PathBuf],
    observed_includes: &[PathBuf],
    request: &CImportRequest,
    diagnostics: &mut Vec<Diagnostic>,
) -> bool {
    let mut allowed: Vec<PathBuf> = Vec::with_capacity(include_paths.len() + 1);
    allowed.push(canonicalize(package_root));
    allowed.extend(include_paths.iter().map(|path| canonicalize(path)));
    let mut ok = true;
    for include in observed_includes {
        let path = canonicalize(include);
        if allowed.iter().any(|root| path.starts_with(root)) {
            continue;
        }
        ok = false;
        diagnostics.push(
            Diagnostic::error(
                UNDECLARED_C_IMPORT_INPUT,
                format!(
                    "integrated C import `{}` observed undeclared header `{}`",
                    request.header,
                    span::hash::portable(include)
                ),
            )
            .with_primary(
                request.span,
                "header is outside the package root and every declared include root",
            )
            .with_note(Diagnostic::note(
                "declare the header under the package root, or pass its directory with `--c-include` or its system root with `--c-sysroot`",
            )),
        );
    }
    ok
}

fn canonicalize(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The deterministic generator cache key (spec §7.6): target, frontend/tool
/// identity, language mode, defines, include roots, and the content hash of
/// every observed header. A change to any observed include changes the key, so
/// a stale generated namespace is never visible.
fn compute_key(
    options: &CImportOptions,
    header_path: &Path,
    observed_includes: &[PathBuf],
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<ActionKey> {
    let mut hasher = pkg::manifest::Sha256::new();
    hasher.update(b"typenative-c-import-v1\0");
    hash_options(&mut hasher, options);
    hasher.update(b"primary\0");
    hasher.update(span::hash::portable(header_path).as_bytes());
    hasher.update(b"\0");

    // Observed dependencies: sorted by portable path so the key is order-free.
    let mut observed: Vec<(String, PathBuf)> = observed_includes
        .iter()
        .map(|path| (span::hash::portable(path), path.clone()))
        .collect();
    observed.sort();
    observed.dedup();
    for (portable, path) in observed {
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) => {
                diagnostics.push(Diagnostic::error(
                    C_IMPORT_EXECUTION_FAILED,
                    format!("cannot read observed include `{portable}`: {error}"),
                ));
                return None;
            }
        };
        hasher.update(b"observed\0");
        hasher.update(portable.as_bytes());
        hasher.update(b"\0");
        hasher.update(span::hash::file_hash(&bytes).as_bytes());
        hasher.update(b"\0");
    }
    Some(ActionKey(format!(
        "sha256:{}",
        pkg::manifest::hex(&hasher.finish())
    )))
}

/// Folds the declared generator inputs shared by the request and action keys
/// (spec §7.6): tool identity, target, language mode, defines, and header roots.
///
/// Include roots, the sysroot, and defines are hashed in their **declared
/// order**, not sorted. Order is semantically significant for all three: a
/// reordered include-root list can resolve a quoted include to a different
/// header, and a later duplicate define wins over an earlier one. The trade-off
/// is that a semantically-equivalent reordering over-invalidates (a spurious
/// miss) rather than under-invalidating (reusing a stale namespace), which is
/// the safe direction.
fn hash_options(hasher: &mut pkg::manifest::Sha256, options: &CImportOptions) {
    hasher.update(options.tool_identity.as_bytes());
    hasher.update(b"\0");
    hasher.update(options.target.triple().as_bytes());
    hasher.update(b"\0");
    hasher.update(options.target_triple.as_deref().unwrap_or("").as_bytes());
    hasher.update(b"\0");
    hasher.update(options.std.as_deref().unwrap_or("c11").as_bytes());
    hasher.update(b"\0");
    hasher.update(options.lang.as_deref().unwrap_or("c").as_bytes());
    hasher.update(b"\0");
    for (name, value) in &options.defines {
        hasher.update(b"define\0");
        hasher.update(name.as_bytes());
        hasher.update(b"=");
        hasher.update(value.as_deref().unwrap_or("").as_bytes());
        hasher.update(b"\0");
    }
    for root in &options.library_roots {
        hasher.update(b"library-root\0");
        hasher.update(root.library.as_bytes());
        hasher.update(b"\0");
        hasher.update(span::hash::portable(&root.dir).as_bytes());
        hasher.update(b"\0");
    }
    for root in &options.include_paths {
        hasher.update(b"include-root\0");
        hasher.update(span::hash::portable(root).as_bytes());
        hasher.update(b"\0");
    }
    if let Some(sysroot) = &options.sysroot {
        hasher.update(b"sysroot\0");
        hasher.update(span::hash::portable(sysroot).as_bytes());
        hasher.update(b"\0");
    }
}

/// The pre-translation cache key: every input known before translation, so a
/// hit needs no parsing. It includes the primary header path *and* content (two
/// identical-content headers in different directories can observe different
/// sibling includes), the owning package root, and the alias. Returns `None`
/// when the primary header cannot be read, so the caller falls through to
/// translation (which reports the precise diagnostic) rather than keying on an
/// empty read.
fn compute_request_key(
    options: &CImportOptions,
    header_path: &Path,
    package_root: &Path,
    request: &CImportRequest,
) -> Option<String> {
    let bytes = std::fs::read(header_path).ok()?;
    let mut hasher = pkg::manifest::Sha256::new();
    hasher.update(b"typenative-c-import-request-v1\0");
    hash_options(&mut hasher, options);
    hasher.update(b"primary\0");
    hasher.update(span::hash::portable(header_path).as_bytes());
    hasher.update(b"\0");
    hasher.update(span::hash::file_hash(&bytes).as_bytes());
    hasher.update(b"\0");
    hasher.update(b"package\0");
    hasher.update(span::hash::portable(package_root).as_bytes());
    hasher.update(b"\0");
    hasher.update(b"alias\0");
    hasher.update(request.alias.as_ref().as_bytes());
    hasher.update(b"\0");
    Some(pkg::manifest::hex(&hasher.finish()))
}

/// Attempts an on-disk Layer C cache hit for `request_hex`. On success the
/// stored action key, observed-include paths, and generated source are
/// returned; a missing entry, a missing output, or any observed include whose
/// content changed is a miss.
fn try_cache_hit(cache: &Path, request_hex: &str) -> Option<(ActionKey, Vec<PathBuf>, String)> {
    let dir = cache_root(cache).join(request_hex);
    let manifest = std::fs::read_to_string(dir.join("manifest")).ok()?;
    let mut lines = manifest.lines();
    let key = ActionKey(lines.next()?.strip_prefix("key ")?.to_string());
    let mut observed = Vec::new();
    for line in lines {
        let (raw, hash) = line.split_once('\t')?;
        let path = PathBuf::from(raw);
        let bytes = std::fs::read(&path).ok()?;
        if span::hash::file_hash(&bytes) != hash {
            return None;
        }
        observed.push(path);
    }
    let source = std::fs::read_to_string(dir.join("out.tn")).ok()?;
    Some((key, observed, source))
}

/// Persists one fresh translation into the on-disk Layer C cache. Best-effort:
/// a failed write is ignored and the build proceeds.
fn store_cache(
    cache: &Path,
    request_hex: &str,
    key: &ActionKey,
    observed_includes: &[PathBuf],
    source: &str,
) {
    let dir = cache_root(cache).join(request_hex);
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let mut manifest = format!("key {}\n", key.0);
    for path in observed_includes {
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        // Store the original path spelling so a cache hit yields the exact
        // observed-include paths a fresh translation would (host-local cache).
        manifest.push_str(&path.to_string_lossy());
        manifest.push('\t');
        manifest.push_str(&span::hash::file_hash(&bytes));
        manifest.push('\n');
    }
    let _ = std::fs::write(dir.join("manifest"), manifest);
    let _ = std::fs::write(dir.join("out.tn"), source);
}

/// The Phase 49C Layer C cache area inside the Phase 44 action cache.
fn cache_root(cache: &Path) -> PathBuf {
    cache.join("cimport")
}

fn execution_error(request: &CImportRequest, message: impl Into<String>) -> Diagnostic {
    Diagnostic::error(
        C_IMPORT_EXECUTION_FAILED,
        format!(
            "integrated C import `{}` failed: {}",
            request.header,
            message.into()
        ),
    )
    .with_primary(request.span, "generation failed")
    .with_note(Diagnostic::note(
        "no partially generated namespace is committed (spec §7.7)",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::ActionConfig;
    use crate::buildgraph;
    use span::{SourceId, SourceMap};
    use std::collections::HashMap;
    use std::fs;

    const MANIFEST: &str = r#"{ "name": "app", "version": "0.1.0" }"#;

    fn tree(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("target")
            .join("tn_tests")
            .join("phase49_cimport")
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

    struct Fixture {
        packages: PackageGraph,
        graph: BuildGraph,
        actions: ActionGraph,
        generations: GenerationState,
        target: TargetId,
    }

    fn fixture(name: &str, files: &[(&str, &str)]) -> Fixture {
        let dir = tree(name, files);
        let root_file = dir.join("app").join("src").join("main.tn");
        let mut sm = SourceMap::new();
        let packages = pkg::resolve(&mut sm, &root_file.to_string_lossy(), false).graph;
        let graph = buildgraph::lower(&packages);
        let actions =
            crate::actions::build(&packages, &HashMap::new(), &ActionConfig::default(), false)
                .graph;
        let target = graph.targets()[0].id;
        Fixture {
            packages,
            graph,
            actions,
            generations: GenerationState::new(),
            target,
        }
    }

    fn request(header: &str, alias: &str) -> CImportRequest {
        CImportRequest {
            header: header.to_string(),
            alias: symbol::sym(alias),
            span: Span::new(SourceId(0), span::BytePos(0), span::BytePos(0)),
            package: PackageId(0),
        }
    }

    #[test]
    fn translates_a_header_into_a_visible_generated_root() {
        let mut fixture = fixture(
            "ok",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                (
                    "app/include/mathx.h",
                    "int add(int a, int b);\n#define MATHX_ONE 1\n",
                ),
            ],
        );
        let options = CImportOptions::new(TargetProfile::LinuxGnu);
        let result = generate(
            &fixture.packages,
            &mut fixture.graph,
            &mut fixture.actions,
            &mut fixture.generations,
            fixture.target,
            &[request("include/mathx.h", "mathx")],
            &options,
        );
        assert!(result.is_ok(), "{:?}", result.diagnostics);
        assert_eq!(result.imports.len(), 1);
        let generated = &result.imports[0];
        assert_eq!(generated.alias.as_ref(), "mathx");
        let full = fixture
            .packages
            .get(PackageId(0))
            .root
            .join(&generated.output);
        let text = fs::read_to_string(&full).unwrap();
        assert!(text.contains("export extern(C) function add"), "{text}");
        assert!(text.contains("export const MATHX_ONE"), "{text}");
        // The generation state validates the generated root.
        let build = crate::roots::build(
            &fixture.packages,
            &fixture.graph,
            &fixture.actions,
            &fixture.generations,
        );
        assert!(build.diagnostics.is_empty(), "{:?}", build.diagnostics);
        assert!(build
            .table
            .table_for(fixture.target)
            .expect("table")
            .get("mathx")
            .is_some());
    }

    #[test]
    fn a_failed_translation_commits_nothing() {
        let mut fixture = fixture(
            "failure",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                ("app/include/union.h", "union U { int a; float b; };\n"),
            ],
        );
        let options = CImportOptions::new(TargetProfile::LinuxGnu);
        let result = generate(
            &fixture.packages,
            &mut fixture.graph,
            &mut fixture.actions,
            &mut fixture.generations,
            fixture.target,
            &[request("include/union.h", "bad")],
            &options,
        );
        assert!(!result.is_ok());
        assert!(
            result.imports.is_empty(),
            "transactional: no partial commit"
        );
        assert!(
            result.diagnostics.iter().any(|d| d.code == "E4916"),
            "{:?}",
            result.diagnostics
        );
        // Nothing was added to the graph or the generation state.
        let build = crate::roots::build(
            &fixture.packages,
            &fixture.graph,
            &fixture.actions,
            &fixture.generations,
        );
        assert!(build
            .table
            .table_for(fixture.target)
            .expect("table")
            .get("bad")
            .is_none());
    }

    /// Issue 1: an I/O failure in the commit phase must roll back an already
    /// written file, leave no partial namespace, and mutate no frozen graph.
    #[test]
    fn commit_phase_io_failure_rolls_back_and_commits_nothing() {
        let mut fixture = fixture(
            "io_failure",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                ("app/include/a.h", "int a(void);\n"),
                ("app/include/b.h", "int b(void);\n"),
            ],
        );
        let options = CImportOptions::new(TargetProfile::LinuxGnu);
        // Learn the deterministic output of both requests, then block the
        // second request's key directory with a regular file so its
        // `create_dir_all` fails after the first request has written its file.
        let mut plan_diags = Vec::new();
        let first = plan(
            &fixture.packages,
            &request("include/a.h", "aye"),
            &options,
            None,
            &mut plan_diags,
        )
        .expect("a.h plans");
        let second = plan(
            &fixture.packages,
            &request("include/b.h", "bee"),
            &options,
            None,
            &mut plan_diags,
        )
        .expect("b.h plans");
        assert!(plan_diags.is_empty());
        let root = fixture.packages.get(PackageId(0)).root.clone();
        let first_full = root.join(&first.output);
        std::fs::create_dir_all(root.join(".tn-generated")).unwrap();
        std::fs::write(root.join(second.output.parent().unwrap()), "block\n").unwrap();

        let actions_before = fixture.actions.actions().len();
        let products_before = fixture.graph.products().len();
        let result = generate(
            &fixture.packages,
            &mut fixture.graph,
            &mut fixture.actions,
            &mut fixture.generations,
            fixture.target,
            &[request("include/a.h", "aye"), request("include/b.h", "bee")],
            &options,
        );
        assert!(!result.is_ok());
        assert!(
            result.imports.is_empty(),
            "transactional: no partial commit"
        );
        assert!(
            result
                .diagnostics
                .iter()
                .any(|d| d.code == C_IMPORT_EXECUTION_FAILED),
            "{:?}",
            result.diagnostics
        );
        assert!(
            !first_full.exists(),
            "the already-written file is rolled back: {}",
            first_full.display()
        );
        assert_eq!(
            fixture.actions.actions().len(),
            actions_before,
            "no action may be committed"
        );
        assert_eq!(
            fixture.graph.products().len(),
            products_before,
            "no product may be committed"
        );
        let build = crate::roots::build(
            &fixture.packages,
            &fixture.graph,
            &fixture.actions,
            &fixture.generations,
        );
        assert!(build
            .table
            .table_for(fixture.target)
            .expect("table")
            .get("aye")
            .is_none());
        assert!(build
            .table
            .table_for(fixture.target)
            .expect("table")
            .get("bee")
            .is_none());
    }

    /// Issue 4: a changed header prunes the previous content-keyed directory.
    #[test]
    fn stale_generated_dirs_are_pruned() {
        let mut fixture = fixture(
            "prune",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                ("app/include/api.h", "int a(void);\n"),
            ],
        );
        let options = CImportOptions::new(TargetProfile::LinuxGnu);
        let first = generate(
            &fixture.packages,
            &mut fixture.graph,
            &mut fixture.actions,
            &mut fixture.generations,
            fixture.target,
            &[request("include/api.h", "api")],
            &options,
        );
        assert!(first.is_ok(), "{:?}", first.diagnostics);
        let root = fixture.packages.get(PackageId(0)).root.clone();
        let first_dir = root.join(first.imports[0].output.parent().unwrap());
        assert!(first_dir.is_dir());

        std::fs::write(root.join("include/api.h"), "int a(int x);\n").unwrap();
        let second = generate(
            &fixture.packages,
            &mut fixture.graph,
            &mut fixture.actions,
            &mut fixture.generations,
            fixture.target,
            &[request("include/api.h", "api")],
            &options,
        );
        assert!(second.is_ok(), "{:?}", second.diagnostics);
        let second_dir = root.join(second.imports[0].output.parent().unwrap());
        assert_ne!(first_dir, second_dir);
        assert!(second_dir.is_dir());
        assert!(
            !first_dir.exists(),
            "the stale generated directory is pruned"
        );
    }

    #[test]
    fn missing_header_reports_e4923() {
        let mut fixture = fixture(
            "missing",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
            ],
        );
        let options = CImportOptions::new(TargetProfile::LinuxGnu);
        let result = generate(
            &fixture.packages,
            &mut fixture.graph,
            &mut fixture.actions,
            &mut fixture.generations,
            fixture.target,
            &[request("nope.h", "nope")],
            &options,
        );
        assert!(
            result
                .diagnostics
                .iter()
                .any(|d| d.code == INVALID_C_IMPORT),
            "{:?}",
            result.diagnostics
        );
    }

    /// Scope 4: a quoted include that escapes the package root and every
    /// declared include root is an undeclared capability (**E4209**), and the
    /// generation commits nothing.
    #[test]
    fn undeclared_transitive_include_reports_e4209() {
        let mut fixture = fixture(
            "capability",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                (
                    "app/include/escape.h",
                    "#include \"../../secret.h\"\nint a(void);\n",
                ),
                ("secret.h", "int secret(void);\n"),
            ],
        );
        let options = CImportOptions::new(TargetProfile::LinuxGnu);
        let result = generate(
            &fixture.packages,
            &mut fixture.graph,
            &mut fixture.actions,
            &mut fixture.generations,
            fixture.target,
            &[request("include/escape.h", "escape")],
            &options,
        );
        assert!(!result.is_ok(), "{:?}", result.diagnostics);
        assert!(result.imports.is_empty(), "no partial commit");
        assert!(
            result
                .diagnostics
                .iter()
                .any(|d| d.code == UNDECLARED_C_IMPORT_INPUT),
            "{:?}",
            result.diagnostics
        );
    }

    /// Scope 4: a header outside the package is a declared input only through
    /// its include root, so the same tree succeeds once `--c-include` names it.
    #[test]
    fn declared_include_root_permits_the_same_header() {
        let mut fixture = fixture(
            "capability_ok",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                ("headers/external.h", "int ping(void);\n"),
            ],
        );
        let mut options = CImportOptions::new(TargetProfile::LinuxGnu);
        options.include_paths = vec![Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("target")
            .join("tn_tests")
            .join("phase49_cimport")
            .join("capability_ok")
            .join("headers")];
        let result = generate(
            &fixture.packages,
            &mut fixture.graph,
            &mut fixture.actions,
            &mut fixture.generations,
            fixture.target,
            &[request("external.h", "ext")],
            &options,
        );
        assert!(result.is_ok(), "{:?}", result.diagnostics);
    }

    #[test]
    fn observed_include_change_invalidates_the_key() {
        let mut first = fixture(
            "cache_a",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                ("app/include/config.h", "#define K 1\n"),
                (
                    "app/include/api.h",
                    "#include \"config.h\"\nint call(int x);\n",
                ),
            ],
        );
        let mut second = fixture(
            "cache_b",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                ("app/include/config.h", "#define K 2\n"),
                (
                    "app/include/api.h",
                    "#include \"config.h\"\nint call(int x);\n",
                ),
            ],
        );
        let options = CImportOptions::new(TargetProfile::LinuxGnu);
        let a = generate(
            &first.packages,
            &mut first.graph,
            &mut first.actions,
            &mut first.generations,
            first.target,
            &[request("include/api.h", "api")],
            &options,
        );
        let b = generate(
            &second.packages,
            &mut second.graph,
            &mut second.actions,
            &mut second.generations,
            second.target,
            &[request("include/api.h", "api")],
            &options,
        );
        assert!(a.is_ok() && b.is_ok());
        assert_ne!(
            a.imports[0].key, b.imports[0].key,
            "a transitive include change must invalidate the key"
        );
        assert!(
            a.imports[0].observed_includes.len() >= 2,
            "the primary header and its include are observed"
        );
    }

    #[test]
    fn two_roots_with_one_name_collide_deterministically() {
        let mut fixture = fixture(
            "collision",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                ("app/include/a.h", "int a(void);\n"),
                ("app/include/b.h", "int b(void);\n"),
            ],
        );
        let options = CImportOptions::new(TargetProfile::LinuxGnu);
        let result = generate(
            &fixture.packages,
            &mut fixture.graph,
            &mut fixture.actions,
            &mut fixture.generations,
            fixture.target,
            &[request("include/a.h", "dup"), request("include/b.h", "dup")],
            &options,
        );
        assert!(result.is_ok(), "{:?}", result.diagnostics);
        let build = crate::roots::build(
            &fixture.packages,
            &fixture.graph,
            &fixture.actions,
            &fixture.generations,
        );
        assert!(
            build
                .diagnostics
                .iter()
                .any(|d| d.code == crate::roots::GENERATED_NAMESPACE_COLLISION),
            "{:?}",
            build.diagnostics
        );
    }

    /// Scope 3: a pre-seeded on-disk cache entry is reused **without**
    /// translation. The header is a union (which strict 49B rejects), so a hit
    /// can only succeed if the translator never ran.
    #[test]
    fn pre_seeded_disk_cache_is_reused_without_translation() {
        let mut fixture = fixture(
            "disk_hit",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                ("app/include/api.h", "union U { int a; };\n"),
            ],
        );
        let package_root = fixture.packages.get(PackageId(0)).root.clone();
        let cache = package_root.join("cache");
        let options = CImportOptions::new(TargetProfile::LinuxGnu);
        let header_path = package_root.join("include").join("api.h");
        let request = request("include/api.h", "api");
        let request_key = compute_request_key(&options, &header_path, &package_root, &request)
            .expect("primary header is readable");
        let entry = cache.join("cimport").join(&request_key);
        std::fs::create_dir_all(&entry).unwrap();
        let bytes = std::fs::read(&header_path).unwrap();
        std::fs::write(
            entry.join("manifest"),
            format!(
                "key sha256:deadbeef\n{}\t{}\n",
                header_path.display(),
                span::hash::file_hash(&bytes)
            ),
        )
        .unwrap();
        std::fs::write(entry.join("out.tn"), "export const FAKE = 1;\n").unwrap();

        let result = generate_with_cache(
            &fixture.packages,
            &mut fixture.graph,
            &mut fixture.actions,
            &mut fixture.generations,
            fixture.target,
            &[request],
            &options,
            Some(&cache),
        );
        assert!(result.is_ok(), "{:?}", result.diagnostics);
        assert_eq!(result.imports[0].key.0, "sha256:deadbeef");
        let written = package_root.join(&result.imports[0].output);
        assert_eq!(
            std::fs::read_to_string(&written).unwrap(),
            "export const FAKE = 1;\n",
            "the cached source is restored verbatim"
        );
    }

    /// Scope 3: a fresh generation persists its result; a later run restores a
    /// deleted output from the cache with a stable key.
    #[test]
    fn disk_cache_restores_a_deleted_output() {
        let mut fixture = fixture(
            "disk_restore",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                ("app/include/api.h", "int a(void);\n"),
            ],
        );
        let package_root = fixture.packages.get(PackageId(0)).root.clone();
        let cache = package_root.join("cache");
        let options = CImportOptions::new(TargetProfile::LinuxGnu);
        let first = generate_with_cache(
            &fixture.packages,
            &mut fixture.graph,
            &mut fixture.actions,
            &mut fixture.generations,
            fixture.target,
            &[request("include/api.h", "api")],
            &options,
            Some(&cache),
        );
        assert!(first.is_ok(), "{:?}", first.diagnostics);
        let output = package_root.join(&first.imports[0].output);
        let source = std::fs::read_to_string(&output).unwrap();
        std::fs::remove_file(&output).unwrap();

        let second = generate_with_cache(
            &fixture.packages,
            &mut fixture.graph,
            &mut fixture.actions,
            &mut fixture.generations,
            fixture.target,
            &[request("include/api.h", "api")],
            &options,
            Some(&cache),
        );
        assert!(second.is_ok(), "{:?}", second.diagnostics);
        assert_eq!(second.imports[0].key, first.imports[0].key);
        assert_eq!(std::fs::read_to_string(&output).unwrap(), source);
    }

    /// Scope 3: a changed transitive include invalidates the disk cache, so a
    /// stale generated namespace is never reused.
    #[test]
    fn transitive_include_change_misses_the_disk_cache() {
        let mut fixture = fixture(
            "disk_invalidate",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                ("app/include/config.h", "#define K 1\n"),
                (
                    "app/include/api.h",
                    "#include \"config.h\"\nint call(int x);\n",
                ),
            ],
        );
        let package_root = fixture.packages.get(PackageId(0)).root.clone();
        let cache = package_root.join("cache");
        let options = CImportOptions::new(TargetProfile::LinuxGnu);
        let first = generate_with_cache(
            &fixture.packages,
            &mut fixture.graph,
            &mut fixture.actions,
            &mut fixture.generations,
            fixture.target,
            &[request("include/api.h", "api")],
            &options,
            Some(&cache),
        );
        assert!(first.is_ok(), "{:?}", first.diagnostics);

        std::fs::write(package_root.join("include/config.h"), "#define K 2\n").unwrap();
        let second = generate_with_cache(
            &fixture.packages,
            &mut fixture.graph,
            &mut fixture.actions,
            &mut fixture.generations,
            fixture.target,
            &[request("include/api.h", "api")],
            &options,
            Some(&cache),
        );
        assert!(second.is_ok(), "{:?}", second.diagnostics);
        assert_ne!(
            first.imports[0].key, second.imports[0].key,
            "a changed observed include must miss the disk cache"
        );
    }

    /// Minor: two spellings of one header under one alias must generate once,
    /// not collide (spurious E4429). Dedup resolves before it compares.
    #[test]
    fn alternate_header_spellings_deduplicate_to_one_generation() {
        let mut fixture = fixture(
            "dedup_spelling",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                ("app/include/api.h", "int a(void);\n"),
            ],
        );
        let options = CImportOptions::new(TargetProfile::LinuxGnu);
        let result = generate(
            &fixture.packages,
            &mut fixture.graph,
            &mut fixture.actions,
            &mut fixture.generations,
            fixture.target,
            &[
                request("include/api.h", "api"),
                request("./include/api.h", "api"),
                request("include//api.h", "api"),
            ],
            &options,
        );
        assert!(result.is_ok(), "{:?}", result.diagnostics);
        assert_eq!(
            result.imports.len(),
            1,
            "three spellings of one header must generate exactly once"
        );
    }

    /// Important 3: a declared sysroot is a header search root and a
    /// capability, so a header under it is importable and permitted.
    #[test]
    fn sysroot_extends_the_header_search_and_capability() {
        let mut fixture = fixture(
            "sysroot",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                ("sysroot/api.h", "int ping(void);\n"),
            ],
        );
        let mut options = CImportOptions::new(TargetProfile::LinuxGnu);
        options.sysroot = Some(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("..")
                .join("target")
                .join("tn_tests")
                .join("phase49_cimport")
                .join("sysroot")
                .join("sysroot"),
        );
        let result = generate(
            &fixture.packages,
            &mut fixture.graph,
            &mut fixture.actions,
            &mut fixture.generations,
            fixture.target,
            &[request("api.h", "api")],
            &options,
        );
        assert!(result.is_ok(), "{:?}", result.diagnostics);
        assert_eq!(result.imports.len(), 1);
    }

    /// Minor: include-root order is a declared input (it selects which header a
    /// quoted include resolves to), so it is hashed in declaration order.
    /// Reordering invalidates even when this particular reorder resolves the
    /// same header, over-invalidating rather than reusing a stale namespace.
    #[test]
    fn reordered_include_roots_change_the_key() {
        let mut fixture = fixture(
            "dedup_order",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                ("a/api.h", "int a(void);\n"),
            ],
        );
        let base = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("target")
            .join("tn_tests")
            .join("phase49_cimport")
            .join("dedup_order");
        // `zzz` has no `api.h`, so both orders resolve the same `a/api.h`; the
        // keys must still differ because order is a declared input.
        let mut forward = CImportOptions::new(TargetProfile::LinuxGnu);
        forward.include_paths = vec![base.join("a"), base.join("zzz")];
        let mut reverse = CImportOptions::new(TargetProfile::LinuxGnu);
        reverse.include_paths = vec![base.join("zzz"), base.join("a")];
        let one = generate(
            &fixture.packages,
            &mut fixture.graph,
            &mut fixture.actions,
            &mut fixture.generations,
            fixture.target,
            &[request("api.h", "api")],
            &forward,
        );
        let two = generate(
            &fixture.packages,
            &mut fixture.graph,
            &mut fixture.actions,
            &mut fixture.generations,
            fixture.target,
            &[request("api.h", "api")],
            &reverse,
        );
        assert!(one.is_ok() && two.is_ok());
        assert_ne!(
            one.imports[0].key, two.imports[0].key,
            "reordering include roots is a declared input change, so the key must change"
        );
    }

    /// Phase 49 §7.9 item 4: the header roots of the linked C libraries are declared
    /// capabilities of the importer and part of the generator key, so a header found through a
    /// different library root, or through the same roots in another library, never reuses a
    /// stale namespace.
    #[test]
    fn linked_library_roots_are_part_of_the_key() {
        let mut fixture = fixture(
            "library_roots_key",
            &[
                ("app/package.tn.json", MANIFEST),
                (
                    "app/src/main.tn",
                    "function main(): void {}
",
                ),
                (
                    "lib_a/api.h",
                    "int a(void);
",
                ),
                (
                    "lib_b/api.h",
                    "int a(void);
",
                ),
            ],
        );
        let base = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("target")
            .join("tn_tests")
            .join("phase49_cimport")
            .join("library_roots_key");
        let key_for = |fixture: &mut Fixture, dir: &str, library: &str| {
            let mut options = CImportOptions::new(TargetProfile::LinuxGnu);
            options.library_roots = vec![LinkedHeaderRoot {
                library: library.to_string(),
                dir: base.join(dir),
            }];
            let generation = generate(
                &fixture.packages,
                &mut fixture.graph,
                &mut fixture.actions,
                &mut fixture.generations,
                fixture.target,
                &[request("api.h", "api")],
                &options,
            );
            assert!(generation.is_ok(), "{:?}", generation.diagnostics);
            generation.imports[0].key.clone()
        };
        let in_a = key_for(&mut fixture, "lib_a", "one");
        let in_b = key_for(&mut fixture, "lib_b", "one");
        let renamed = key_for(&mut fixture, "lib_a", "two");
        assert_ne!(in_a, in_b, "a different library root is a different input");
        assert_ne!(
            in_a, renamed,
            "the library the root belongs to is part of the key"
        );
    }
    /// CR-build-08: a read-only run keeps the keys a previous build recorded and
    /// only records the new one; the next build may still collect the old key.
    #[test]
    fn a_read_only_generation_keeps_the_previous_key() {
        let mut fixture = fixture(
            "prune_readonly",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                ("app/include/api.h", "int a(void);\n"),
            ],
        );
        let root = fixture.packages.get(PackageId(0)).root.clone();
        let mut options = CImportOptions::new(TargetProfile::LinuxGnu);
        let first = generate(
            &fixture.packages,
            &mut fixture.graph,
            &mut fixture.actions,
            &mut fixture.generations,
            fixture.target,
            &[request("include/api.h", "api")],
            &options,
        );
        assert!(first.is_ok(), "{:?}", first.diagnostics);
        let first_dir = root.join(first.imports[0].output.parent().unwrap());
        assert!(first_dir.is_dir());

        std::fs::write(root.join("include/api.h"), "int a(int x);\n").unwrap();
        options.prune = false;
        let second = generate_with_cache(
            &fixture.packages,
            &mut fixture.graph,
            &mut fixture.actions,
            &mut fixture.generations,
            fixture.target,
            &[request("include/api.h", "api")],
            &options,
            None,
        );
        assert!(second.is_ok(), "{:?}", second.diagnostics);
        assert!(
            first_dir.is_dir(),
            "a read-only generation must not prune a previous key"
        );

        // A later build (same key set) collects the superseded directory.
        options.prune = true;
        let third = generate_with_cache(
            &fixture.packages,
            &mut fixture.graph,
            &mut fixture.actions,
            &mut fixture.generations,
            fixture.target,
            &[request("include/api.h", "api")],
            &options,
            None,
        );
        assert!(third.is_ok(), "{:?}", third.diagnostics);
        assert!(!first_dir.exists(), "the recorded stale key is pruned");
        let second_dir = root.join(third.imports[0].output.parent().unwrap());
        assert!(second_dir.is_dir());
    }

    /// CR-build-08: pruning is attributed to this target's manifest, so a
    /// foreign key directory and a non-key directory survive.
    #[test]
    fn another_targets_key_and_an_unowned_directory_are_never_pruned() {
        let mut fixture = fixture(
            "prune_foreign",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                ("app/include/api.h", "int a(void);\n"),
            ],
        );
        let root = fixture.packages.get(PackageId(0)).root.clone();
        let options = CImportOptions::new(TargetProfile::LinuxGnu);
        let first = generate(
            &fixture.packages,
            &mut fixture.graph,
            &mut fixture.actions,
            &mut fixture.generations,
            fixture.target,
            &[request("include/api.h", "api")],
            &options,
        );
        assert!(first.is_ok(), "{:?}", first.diagnostics);
        let first_dir = root.join(first.imports[0].output.parent().unwrap());
        assert!(first_dir.is_dir());

        let generated = root.join(".tn-generated");
        let foreign = generated.join("a".repeat(64));
        std::fs::create_dir_all(&foreign).unwrap();
        let unowned = generated.join("notes");
        std::fs::create_dir_all(&unowned).unwrap();

        std::fs::write(root.join("include/api.h"), "int a(int x);\n").unwrap();
        let second = generate(
            &fixture.packages,
            &mut fixture.graph,
            &mut fixture.actions,
            &mut fixture.generations,
            fixture.target,
            &[request("include/api.h", "api")],
            &options,
        );
        assert!(second.is_ok(), "{:?}", second.diagnostics);
        assert!(!first_dir.exists(), "this target's own stale key is pruned");
        assert!(
            foreign.is_dir(),
            "a key this target never recorded must survive"
        );
        assert!(unowned.is_dir(), "a non-key directory must survive");
    }
}
