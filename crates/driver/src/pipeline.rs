//! Compilation pipeline.
//!
//! Phases 0–7: lexing, parsing, name resolution, type checking, HIR, MIR,
//! and the C backend. `--emit-tokens|ast|hir|mir|c` are functional, and
//! `tn build`/`tn run` compile via `clang`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::build_analysis;
use crate::cli::{Backend, Command, Options};
use crate::session::Session;
use build::{actions, buildgraph, buildtn, cbuild, execute, roots};
use diag::Handler;
use lexer::lex;
use parser::{parse, parse_with, ParseFeatures};
use resolve::loader::FsModuleLoader;
use resolve::ResolveResult;
use span::SourceId;

pub fn run(session: &mut Session, src: SourceId, opts: &Options) {
    let target_dir = pkg::target_dir_for(opts.input.as_deref().map(Path::new));
    link::cache::anchor_to_target(&target_dir);
    run_inner(session, src, opts);
    // Incremental snapshot (product-aware `GenerationState` keys) for the next
    // process. The file-fingerprint table is process-local and is not persisted
    // (CR-driver-03). Best-effort: cache IO never fails a build.
    session.save_to_disk();
}

/// The child environment a `tn run` request implies (A47-03):
/// `--parallel=deterministic` asks for the canonical single-slot schedule, so it
/// must override any ambient `TN_PARALLEL_WORKERS` the host set — otherwise the
/// flag is inert.
pub(crate) fn run_environment(opts: &Options) -> &'static [(&'static str, &'static str)] {
    if opts.parallel_deterministic {
        &[("TN_PARALLEL_WORKERS", "1")]
    } else {
        &[]
    }
}

/// Renders the discovery diagnostics without repeating a **note** that the root
/// source's primary parse already produced. Module discovery re-parses the root
/// (an imported module is parsed only there), and notes - unlike errors - do not
/// stop the pipeline before discovery, so an identical note would otherwise be
/// printed twice for the root module.
fn emit_discovery_diagnostics(handler: &diag::Handler, diagnostics: Vec<diag::Diagnostic>) {
    for diagnostic in diagnostics {
        let duplicate_note = diagnostic.level == diag::Level::Note
            && handler.diagnostics().iter().any(|previous| {
                previous.level == diag::Level::Note
                    && previous.code == diagnostic.code
                    && previous.message == diagnostic.message
                    && previous
                        .labels
                        .iter()
                        .map(|label| label.span)
                        .eq(diagnostic.labels.iter().map(|label| label.span))
            });
        if !duplicate_note {
            handler.emit(diagnostic);
        }
    }
}

/// Collects every reachable `import c "header.h" as name` request for the
/// Phase 49C pre-discovery generation stage (spec §7.4), across all modules of
/// the source-only pre-scan (`discovery`), not just the root. Each request is
/// attributed to the package that owns its importing module (`packages`); a
/// module with no owning package falls back to `fallback`.
///
/// Identical requests are **deduplicated** by `(package, header, alias)` so a
/// header imported under one name in several modules generates exactly one
/// namespace (no duplicate generation, no self-collision). Two distinct
/// headers claiming one alias are kept, so the deterministic E4429 collision
/// diagnostic still fires.
fn collect_c_imports(
    discovery: &resolve::loader::Discovery,
    packages: &pkg::graph::PackageGraph,
    sm: &span::SourceMap,
    fallback: pkg::graph::PackageId,
) -> Vec<build::cimport::CImportRequest> {
    let mut requests = Vec::new();
    let mut seen: std::collections::HashSet<(u32, String, String)> =
        std::collections::HashSet::new();
    for (module, krate) in discovery.graph.modules.iter().zip(&discovery.asts) {
        let package = packages
            .package_for_path(Path::new(sm.file(module.source).name()))
            .unwrap_or(fallback);
        for item in &krate.items {
            let ast::Item::CImport(decl) = item else {
                continue;
            };
            let key = (
                package.0,
                decl.header.clone(),
                decl.alias.as_ref().to_string(),
            );
            if !seen.insert(key) {
                continue;
            }
            requests.push(build::cimport::CImportRequest {
                header: decl.header.clone(),
                alias: decl.alias.clone(),
                span: decl.span,
                package,
            });
        }
    }
    requests
}

/// Builds the Phase 43 discovery loader from a finalized namespace-root table.
/// A `GeneratedSource` root resolves a bare alias to `<alias>.tn`; an ordinary
/// root keeps the unchanged directory semantics (Phase 49 §7.1).
fn discovery_loader(
    root_name: &str,
    table: &roots::NamespaceRootTable,
    packages: &pkg::graph::PackageGraph,
    build_graph: &buildgraph::BuildGraph,
    actions: &actions::ActionGraph,
    target: buildgraph::TargetId,
) -> FsModuleLoader {
    use resolve::loader::SourceOwner;
    let mut loader = FsModuleLoader::from_root_file(root_name);
    if let Some(package) = packages.package_for_path(Path::new(root_name)) {
        loader = loader.with_source_owner(SourceOwner::Package(packages.get(package).instance));
    }
    for (name, directory) in table.source_directories(packages, build_graph, actions, target) {
        if table.is_generated_root(target, &name) {
            loader = loader.with_generated_root(name.clone(), directory);
        } else {
            loader = loader.with_root(name.clone(), directory);
        }
        let entry = table.entries().iter().find(|entry| {
            entry.target == target && entry.name.as_ref() == name && entry.is_visible()
        });
        let owner = entry.and_then(|entry| match &entry.provider {
            buildgraph::NamespaceRootProvider::LocalSourceTree { package, .. }
            | buildgraph::NamespaceRootProvider::LocalSubtree { package, .. } => {
                Some(SourceOwner::Package(packages.get(*package).instance))
            }
            buildgraph::NamespaceRootProvider::PackageProduct(product)
            | buildgraph::NamespaceRootProvider::GeneratedSource(product) => {
                let product_data = build_graph.product(*product)?;
                let target_data = build_graph.target(product_data.target)?;
                Some(SourceOwner::Product {
                    package: packages.get(target_data.package).instance,
                    product: product.0,
                })
            }
            buildgraph::NamespaceRootProvider::StandardLibrary => None,
        });
        if let Some(owner) = owner {
            loader = loader.with_root_owner(name, owner);
        }
    }
    loader
}

/// Phase 50 I1 (50-R1): run the forbidden-layer-dependency check over the
/// discovered module graph (E5001) with a package-aware layer assignment.
/// Extracted from the pipeline so the call site is unit-testable; a `None`
/// graph (discovery did not run) is a no-op.
fn check_layer_graph(
    module_graph: Option<&resolve::modules::ModuleGraph>,
    layers: Option<&[Option<resolve::layers::Layer>]>,
    handler: &Handler,
) {
    if let Some(graph) = module_graph {
        match layers {
            Some(layers) => resolve::layers::check_layer_edges_assigned(graph, layers, handler),
            None => resolve::layers::check_layer_edges(graph, handler),
        }
    }
}

/// Phase 50 I1 §2.1: the layer assigned to each module by its owning package. A
/// package named `core`/`alloc`/`std` assigns that layer to every module it
/// contains; other packages (and synthetic/embedded modules) fall back to the
/// reserved module root via [`resolve::layers::module_layers`].
fn package_layer_table(
    sm: &span::SourceMap,
    graph: &resolve::modules::ModuleGraph,
    packages: &pkg::graph::PackageGraph,
) -> Vec<Option<resolve::layers::Layer>> {
    graph
        .modules
        .iter()
        .map(|module| {
            let file = sm.file(module.source).name();
            packages.package_for_path(Path::new(file)).and_then(|id| {
                let metadata = &packages.get(id).metadata;
                // Phase 44 rev 12 / Phase 50 §2.1: a declared manifest `layer` is
                // the package's assignment; the reserved package name is the
                // fallback when the key is absent.
                metadata
                    .layer
                    .as_ref()
                    .and_then(|layer| resolve::layers::Layer::of_package(layer.as_ref()))
                    .or_else(|| resolve::layers::Layer::of_package(metadata.name.as_ref()))
            })
        })
        .collect()
}

/// Phase 55 §2.2 (I2): whether a crate contains an item-level `when`. The
/// probe resolution (and the second one it feeds) only runs when it does, so
/// every program that does not use the form keeps the single-resolution
/// pipeline. `for type` needs neither: it is expanded syntactically.
fn has_item_blocks(krate: &ast::Crate) -> bool {
    krate
        .items
        .iter()
        .any(|item| matches!(item, ast::Item::ItemWhen(_)))
}

/// Phase 55 L9: an item-level `for type` whose domain is a checked type needs
/// the post-resolution expansion too.
fn has_derived_item_for_type(krate: &ast::Crate) -> bool {
    krate.items.iter().any(|item| {
        matches!(
            item,
            ast::Item::ForType(decl) if decl.domain != ast::ForDomain::List
        )
    })
}

/// Phase 44 §20.5 item 2: the C link inputs of `id`, in `link_c_*` call order.
///
/// The linker receives an absolute path for every artifact that is one: a
/// `prebuilt_*` library as given, a declared library at the archive or shared
/// library §20.4 produced (a Windows shared library through its import
/// library), and a `system_library` by the linker's `-l` spelling. An object
/// set and a C executable are not link inputs at all (§20.1), so they are
/// refused with this phase's "unsupported" code (E4432) anchored at the
/// declaration instead of being dropped silently.
/// What a declared C library contributes to a link line, in the order §20.4
/// produced it: a prebuilt path, `-l<name>` for a system library, or the
/// artifact of §20.4 (a Windows shared library through its import library).
/// `None` is a kind `link_c_*` already refuses (E4438, §20.1); the guard keeps a
/// future producer from slipping an object set or a host program onto a link
/// line unnoticed.
pub(crate) fn library_link_argument(
    plan: &buildtn::CPlan,
    root: &Path,
    triple: &str,
) -> Option<String> {
    match plan.kind {
        buildtn::CLibraryKind::PrebuiltStatic | buildtn::CLibraryKind::PrebuiltShared => {
            let path = plan.prebuilt.clone().unwrap_or_default();
            Some(root.join(path).display().to_string())
        }
        buildtn::CLibraryKind::System => Some(system_library_argument(&plan.name)),
        buildtn::CLibraryKind::Static => {
            let archive = cbuild::static_archive_of(plan);
            Some(root.join(archive).display().to_string())
        }
        buildtn::CLibraryKind::Shared => {
            let path = if cbuild::is_windows_target(triple) {
                cbuild::import_library_of(plan)
            } else {
                cbuild::shared_library_of(plan, triple)
            };
            Some(root.join(path).display().to_string())
        }
        buildtn::CLibraryKind::ObjectSet | buildtn::CLibraryKind::Executable => {
            debug_assert!(
                false,
                "an object set or a C executable reached the link inputs"
            );
            None
        }
    }
}

/// Phase 53 section 2.29: compares the manifest this build produced with the baseline. Returns
/// `false` after reporting E5314 (the contract changed without a major bump) or E5315 (the
/// baseline cannot be used).
fn check_abi_baseline(handler: &diag::Handler, baseline: &Path, built: &str) -> bool {
    use ty::public_manifest::{diff, parse_manifest, Verdict};
    let unusable = |message: String| {
        handler.emit(diag::Diagnostic::error("E5315", message).unlocated());
        false
    };
    let text = match std::fs::read_to_string(baseline) {
        Ok(text) => text,
        Err(error) => {
            return unusable(format!(
                "cannot read the ABI baseline `{}`: {error} (Phase 53 section 2.29)",
                baseline.display()
            ))
        }
    };
    let Some(old) = parse_manifest(&text) else {
        return unusable(format!(
            "`{}` is not a valid `.tnabi` manifest of a descriptor version this compiler knows (Phase 53 section 2.29)",
            baseline.display()
        ));
    };
    let Some(new) = parse_manifest(built) else {
        return unusable("the manifest this build produced cannot be parsed".to_string());
    };
    match diff(&old, &new) {
        None => unusable(format!(
            "`{}` describes `{}` for `{}`, but this library is `{}` for `{}`: they are not comparable (Phase 53 section 2.17 item 4)",
            baseline.display(),
            old.family,
            old.target,
            new.family,
            new.target
        )),
        Some((Verdict::Identical | Verdict::MajorChanged, _)) => true,
        Some((Verdict::Breaking, reasons)) => {
            let mut message = format!(
                "the Public ABI of `{}` major {} changed without a major bump (Phase 53 section 2.29)",
                new.family, new.major
            );
            for reason in &reasons {
                message.push_str("
  ");
                message.push_str(reason);
            }
            handler.emit(
                diag::Diagnostic::error("E5314", message)
                    .with_note(diag::Diagnostic::note(
                        "raise `major` in the `@abi` declaration, or regenerate the baseline with `tn build --emit-abi` when this is a deliberate new release",
                    ))
                    .unlocated(),
            );
            false
        }
    }
}

fn c_link_inputs(
    packages: &pkg::graph::PackageGraph,
    graph: &buildgraph::BuildGraph,
    id: buildgraph::TargetId,
    triple: &str,
) -> Result<Vec<String>, diag::Diagnostic> {
    let mut inputs = Vec::new();
    let Some(definition) = graph.target(id) else {
        return Ok(inputs);
    };
    for input in &definition.link_inputs {
        match input {
            buildgraph::LinkInput::CLibrary(index) => {
                let Some(library) = graph.c_libraries().get(*index) else {
                    continue;
                };
                let root = &packages.get(library.package).root;
                if let Some(argument) = library_link_argument(&library.plan, root, triple) {
                    inputs.push(argument);
                }
            }
        }
    }
    Ok(inputs)
}

/// The record a nested build leaves beside its library, so the next `tn build`
/// can decide **without launching the child** (G44-11). The inputs are the
/// observation of every package file (names and contents), plus the compiler's
/// own identity, the target triple and `-O`; the outputs are the two artifacts,
/// hashed, so a tampered library is rebuilt (the A44-09 rule).
struct NestedRecord {
    compiler: String,
    triple: String,
    opt: String,
    inputs: String,
    library: String,
    import: String,
    /// How many times this record's library was actually rebuilt. It is a
    /// self-report of the only action that matters here - launching the child -
    /// and is what the acceptance test observes.
    runs: u64,
}

/// Where the record of one TypedNative target lives: beside its outputs.
fn nested_record_path(shared: &Path) -> PathBuf {
    shared.with_file_name(format!(
        "{}.observed",
        shared
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "library".to_string())
    ))
}

/// The per-source witness that lets the next observation skip unchanged
/// files: `w <path>\0<hash>\0<size>\0<mtime>` per line.
fn nested_witness_path(shared: &Path) -> PathBuf {
    shared.with_file_name(format!(
        "{}.witness",
        shared
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "library".to_string())
    ))
}

fn read_nested_record(path: &Path) -> Option<NestedRecord> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut record = NestedRecord {
        compiler: String::new(),
        triple: String::new(),
        opt: String::new(),
        inputs: String::new(),
        library: String::new(),
        import: String::new(),
        runs: 0,
    };
    for line in text.lines() {
        let (key, value) = line.split_once(' ')?;
        match key {
            "compiler" => record.compiler = value.to_string(),
            "triple" => record.triple = value.to_string(),
            "opt" => record.opt = value.to_string(),
            "inputs" => record.inputs = value.to_string(),
            "library" => record.library = value.to_string(),
            "import" => record.import = value.to_string(),
            "runs" => record.runs = value.parse().ok()?,
            _ => return None,
        }
    }
    Some(record)
}

/// The record is written only when **every** part of it could be observed: an
/// incomplete observation writes nothing and the next run misses, which is the
/// rule the C depfile already follows.
fn write_nested_record(path: &Path, record: &NestedRecord) -> bool {
    let text = format!(
        "compiler {}\ntriple {}\nopt {}\ninputs {}\nlibrary {}\nimport {}\nruns {}\n",
        record.compiler,
        record.triple,
        record.opt,
        record.inputs,
        record.library,
        record.import,
        record.runs
    );
    std::fs::write(path, text).is_ok()
}

/// The identity of the compiler that produced a library: its size and
/// modification time, which is what the action cache already uses for a host tool
/// (A44-09). A rebuilt compiler is a different producer, so its library is not
/// reused.
fn compiler_identity(compiler: &Path) -> Option<String> {
    let metadata = std::fs::metadata(compiler).ok()?;
    let modified = metadata
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some(format!(
        "{}:{}:{}",
        metadata.len(),
        modified,
        compiler.display()
    ))
}

fn file_digest(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let mut hasher = pkg::manifest::Sha256::new();
    hasher.update(&bytes);
    Some(format!("sha256:{}", pkg::manifest::hex(&hasher.finish())))
}

/// Phase 44 §20.5 item 4: builds the TypedNative library a C host links, as a
/// shared library, by running this compiler on the target's root module. The
/// child inherits the environment (it is the driver, not a build action), so the
/// same cache and toolchain configuration apply.
///
/// **G44-11:** the child is launched only when the record beside the library says
/// something it reads changed. The observation is the package tree the nested
/// build compiles (every file, names and contents, minus `target/` and
/// `.tn-generated/`), the compiler's identity, the triple and `-O`, and the two
/// outputs hashed. The whole point is that the decision costs a walk over the
/// package, not the 2.3 s the child charges for re-checking a large target.
fn build_typednative_shared(
    host: &cbuild::TypednativeHost<'_>,
    package_root: &Path,
    observed_roots: &[PathBuf],
    external_include: bool,
    opts: &Options,
) -> Result<(), String> {
    let compiler = std::env::current_exe()
        .map_err(|error| format!("cannot locate the compiler executable: {error}"))?;
    let mut command = std::process::Command::new(&compiler);
    command
        .arg("build")
        .arg("--shared")
        .arg(format!("-O{}", opts.opt_level));
    if let Some(triple) = &opts.target_triple {
        command.arg(format!("--target-triple={triple}"));
    }
    // The child compiles the same modules, so it needs the same integrated-C
    // surface; without these a package whose `import c` resolves through
    // `--c-include` fails inside the child with E4923.
    for path in &opts.c_include_paths {
        command.arg("--c-include").arg(path);
    }
    for (name, value) in &opts.c_defines {
        match value {
            Some(value) => command.arg("--c-define").arg(format!("{name}={value}")),
            None => command.arg("--c-define").arg(name),
        };
    }
    if let Some(std) = &opts.c_std {
        command.arg("--c-std").arg(std);
    }
    if let Some(lang) = &opts.c_lang {
        command.arg("--c-lang").arg(lang);
    }
    if let Some(sysroot) = &opts.c_sysroot {
        command.arg("--c-sysroot").arg(sysroot);
    }
    // Paths are package-relative; the child runs in this process's directory.
    let shared = package_root.join(&host.shared);
    if let Some(parent) = shared.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let import = package_root.join(&host.import);
    let identity = compiler_identity(&compiler);
    // The previous witness lets the observation stat each source instead of
    // reading it; an unchanged file keeps its recorded hash (measured: reading
    // every source of the raylib package cost about 1 s per build).
    let witness_path = nested_witness_path(&shared);
    let previous_witness = std::fs::read_to_string(&witness_path).ok();
    let observed = cbuild::observe_package_roots(
        observed_roots,
        &[link::cache::cache_dir()],
        previous_witness.as_deref(),
    );
    let triple = opts.target_triple.clone().unwrap_or_default();
    let opt = opts.opt_level.to_string();
    let record_path = nested_record_path(&shared);
    let previous = read_nested_record(&record_path);
    // The escape hatch, in the shape `TN_RUNTIME_CACHE=0` already has: with
    // `TN_NESTED_CACHE=0` nothing is reused, and the record is still rewritten so
    // its `runs` counter shows the launch that happened.
    let cache_enabled = std::env::var("TN_NESTED_CACHE").map_or(true, |value| value != "0");
    // An include root outside every package root holds headers the observation
    // cannot see, so a change there would be reused blindly. Such a package pays
    // the child every time instead; the limit is recorded in the audit.
    if cache_enabled && !external_include {
        if let (Some(identity), Some(observed)) = (&identity, &observed) {
            if let Some(record) = &previous {
                let outputs_match = file_digest(&shared).as_deref()
                    == Some(record.library.as_str())
                    && file_digest(&import).as_deref() == Some(record.import.as_str());
                if record.compiler == *identity
                    && record.triple == triple
                    && record.opt == opt
                    && record.inputs == observed.inputs()
                    && outputs_match
                {
                    return Ok(());
                }
            }
        }
    }
    let output = command
        .arg("-o")
        .arg(&shared)
        .arg(package_root.join(&host.root))
        .output()
        .map_err(|error| format!("cannot run the compiler: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "the TypedNative target `{}` could not be built as a shared library (Phase 44 §20.5 \
             item 4):\n{}{}",
            host.target,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    // The host has to find the library at run time: it is published beside the
    // executable, which is the first place a Windows loader looks and what the
    // link's `$ORIGIN` means elsewhere.
    let beside = package_root.join(&host.host);
    if let (Some(directory), Some(name)) = (beside.parent(), shared.file_name()) {
        let _ = std::fs::create_dir_all(directory);
        let _ = std::fs::copy(&shared, directory.join(name));
    }
    // The record, only when every part of it could be observed (§6.1: a partial
    // list is a blind reuse, so it is a permanent miss instead).
    if let (Some(identity), Some(observed), Some(library), Some(import)) = (
        identity,
        observed,
        file_digest(&shared),
        file_digest(&import),
    ) {
        let runs = previous.map_or(0, |record| record.runs) + 1;
        let witness = observed.witness.clone();
        if write_nested_record(
            &record_path,
            &NestedRecord {
                compiler: identity,
                triple,
                opt,
                inputs: observed.inputs,
                library,
                import,
                runs,
            },
        ) {
            // The witness travels with the record: a record that cannot be
            // written leaves no witness either, so the next build re-reads.
            let _ = std::fs::write(&witness_path, witness);
        }
    }
    Ok(())
}

/// The linker spelling of a system library: `-l<name>`, which the `clang`
/// driver translates for the target on every host. Measured on
/// `x86_64-pc-windows-msvc`: `-lkernel32` resolves through the linker's library
/// path while a bare `kernel32.lib` on the command line is read as a relative
/// file name and fails.
fn system_library_argument(name: &str) -> String {
    format!("-l{name}")
}

/// The source of the input file in `sm`: the file whose name is the input path, compared as
/// given and then as canonical paths.
fn root_source(sm: &span::SourceMap, input: &str) -> Option<SourceId> {
    let wanted = std::fs::canonicalize(input).ok();
    sm.files()
        .find(|file| {
            file.name() == input
                || (wanted.is_some() && std::fs::canonicalize(file.name()).ok() == wanted)
        })
        .map(|file| file.id())
}

/// `--emit-resolution`: the modules with their imports and exports, then the shape of the
/// definition table (A02-08). A multi-module compilation uses the module graph's rows; a single
/// file is one row built from its own exports.
fn print_resolution(sm: &span::SourceMap, data: &analysis::FrontendData, input: &str) {
    let single_exports;
    let mut rows: Vec<resolve::dump::ModuleRow<'_>> = Vec::new();
    if let Some(graph) = data.module_graph.as_ref() {
        for module in &graph.modules {
            rows.push(resolve::dump::ModuleRow {
                path: module.path.to_string(),
                source: module.source,
                imports: &module.imports,
                exports: &module.exports,
            });
        }
    } else if let Some(root) = root_source(sm, input) {
        single_exports =
            resolve::modules::ExportMap::from_exported(&data.defs, &data.resolution, root);
        // The old pipeline named a single file's module by its file stem.
        let path = sm
            .try_file(root)
            .and_then(|file| {
                Path::new(file.name())
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| "<root>".to_string());
        rows.push(resolve::dump::ModuleRow {
            path,
            source: root,
            imports: &[],
            exports: &single_exports,
        });
    }
    print!(
        "{}",
        resolve::dump::resolution(sm, &data.defs, &data.resolution, &rows)
    );
}

/// `--emit-loops`: the loop analysis of every body (CR-analyses-04).
fn print_loops(mir: &mir::Mir, checked: &ty::CheckResult, opts: &Options) {
    let typed = analyses::mir_loops::typed_verdicts(mir, &checked.cx);
    let loops = analyses::mir_loops::analyze(mir);
    // `analyze` keeps body order, so pair each function with the body it was
    // computed from; one generic function has one body per instance and a
    // `find` by owner would report instance A's verdict for instance B
    // (CR-analyses-04).
    for (body, func) in mir.bodies.iter().zip(&loops.functions) {
        println!("function {}:", func.owner.0);
        for lp in &func.loops {
            let verdict = typed
                .get(&(body.key.clone(), lp.header))
                .copied()
                .unwrap_or(analyses::mir_loops::Verdict::Skip);
            println!(
                "  loop header bb{}: body {:?}, exits {:?}, preheader {:?}, induction {:?}, {:?}",
                lp.header,
                lp.body,
                lp.exits,
                lp.preheader,
                lp.induction.iter().map(|i| i.local).collect::<Vec<_>>(),
                verdict
            );
        }
    }
    let dynamic_mode = experimental_mode(
        opts,
        "TN_EXPERIMENTAL_DYNAMIC_LOOPS",
        !checked.tables.experimental_dynamic_loop.is_empty(),
    );
    if opts.emit_loops && dynamic_mode != 0 {
        for plan in analyses::mir_loops::dynamic::analyze_selected(
            mir,
            &checked.cx,
            (dynamic_mode == 1).then_some(&checked.tables.experimental_dynamic_loop),
        ) {
            println!("  guarded fast copy function {:?} header bb{}: {:?} only after length/overflow/alias/header guards; original checked fallback unchanged",plan.body,plan.header,plan.fast_verdict);
        }
    }
}

/// `--explain-parallel`: the static DAG of every `parallel` region (Phase 47 increment J, design
/// section 55), read from the same analysis the region rules use. A region is reported by its
/// function and index and a node as `N<k>` (the recorded v1 rendering assumption).
fn print_parallel_regions(
    mir: &mir::Mir,
    liveness: &analyses::mir_liveness::MirLiveness,
    effects: &analyses::alias::EffectMap,
    defs: &resolve::DefTable,
    checked: &ty::CheckResult,
) {
    for body in &mir.bodies {
        let Some(live) = liveness.functions.get(&body.key) else {
            continue;
        };
        let copies = analyses::mir_access::copy_locals(
            body,
            &checked.cx,
            &checked.tables,
            &checked.struct_instances,
        );
        let regions = analyses::mir_parallel::parallel_regions(mir, body, live, effects, &copies);
        if regions.is_empty() {
            continue;
        }
        let labels = analyses::mir_parallel::access_labels(mir, body, live, defs, effects, &copies);
        let function = defs.get(body.owner).name.as_ref();
        for (index, region) in regions.iter().enumerate() {
            let mut header = String::from(if region.iteration {
                "parallel for"
            } else {
                "parallel"
            });
            if let Some(workers) = region.request.workers {
                header.push_str(&format!(", workers: {workers}"));
            }
            if let Some(grainsize) = region.request.grainsize {
                header.push_str(&format!(", grainsize: {grainsize}"));
            }
            if region.request.require {
                header.push_str(", require: true");
            }
            match region.parent {
                Some(parent) => println!(
                    "parallel region {index} in {function} ({header}) inside region {} {}",
                    parent.region,
                    regions[parent.region].node_name(parent.node)
                ),
                None => println!("parallel region {index} in {function} ({header})"),
            }
            println!();
            println!("nodes: {}", region.nodes.len());
            println!("edges: {}", region.edges.len());
            println!(
                "maximum static width: {}",
                analyses::mir_parallel::static_width(region)
            );
            for node in &region.nodes {
                println!();
                println!("{}", region.node_name(node.canonical_id));
                // A node's reads then its writes, each named place once (the model
                // may attribute several declarations to one place).
                let mut places: Vec<(&str, bool)> = Vec::new();
                for index in node.reads.iter().chain(node.writes.iter()) {
                    let (label, write) = &labels[*index];
                    if label.is_empty()
                        || places.iter().any(|(seen, w)| seen == label && w == write)
                    {
                        continue;
                    }
                    places.push((label.as_str(), *write));
                }
                for (label, write) in &places {
                    println!("    {} {label}", if *write { "write" } else { "read" });
                }
                let mut deps: Vec<(u32, String)> = region
                    .edges
                    .iter()
                    .zip(&region.edge_reasons)
                    .filter(|(edge, _)| edge.to == node.canonical_id)
                    .map(|(edge, reason)| {
                        (
                            edge.from,
                            analyses::mir_parallel::edge_reason_text(region, reason, &labels),
                        )
                    })
                    .collect();
                deps.sort();
                if !deps.is_empty() {
                    let names: Vec<String> = deps
                        .iter()
                        .map(|(id, why)| format!("{} ({why})", region.node_name(*id)))
                        .collect();
                    println!("    depends: {}", names.join(", "));
                }
            }
            if let Some(note) = analyses::mir_parallel::serialized_note(region) {
                println!();
                println!("{note}");
            }
            println!();
        }
    }
}

/// F0b strangler step: `tn check` and `tn lint context` run the same sequence
/// through the analysis API, which is the compiler-side surface the editor
/// consumes. `build`/`run` keep the existing pipeline (codegen/link/build
/// actions stay here). `--emit-ast` and `--emit-hir` are answered from the analysis
/// result; the other dumps, the `lint trusted` listing and the explain/report modes fall
/// back to the old pipeline.
fn run_check_via_analysis(
    session: &mut Session,
    src: SourceId,
    opts: &Options,
    target: &link::Target,
) -> bool {
    let ordinary_check = opts.command == Command::Check;
    let context_lint = opts.command == Command::Lint && opts.lint.as_deref() == Some("context");
    let trusted_lint = opts.command == Command::Lint && opts.lint.as_deref() == Some("trusted");
    if !(ordinary_check || context_lint || trusted_lint)
        || opts.emit_c
        || opts.emit_llvm
        || opts.emit_build_graph
        || opts.emit_namespace_roots
        || (opts.trusted_report && !ordinary_check)
        || (opts.lint.is_some() && !context_lint && !trusted_lint)
    {
        return false;
    }
    let Some(input) = opts.input.as_deref() else {
        return false;
    };
    // An input that cannot be read (a directory, an unreadable file) keeps the old
    // pipeline, which reports it. A native-test file goes through the analysis with the
    // same text filter the build uses (`native_tests::strip_for_build`, F0b), unless
    // `--keep-native-tests` asks for the test bodies to be checked.
    if std::fs::read_to_string(input).is_err() {
        return false;
    }
    // `--emit-tokens` is the lexer's own surface: it prints the root's tokens first and a lexer
    // error ends the run (CR-driver-11), exactly as the old pipeline did.
    let emit_tokens = |session: &mut Session| {
        if !opts.emit_tokens {
            return false;
        }
        let lexed = lex(&session.sm, src);
        for diagnostic in lexed.errors {
            session.handler.emit(diagnostic);
        }
        for token in &lexed.tokens {
            println!("{:?}	{}", token.kind, session.sm.span_to_string(token.span));
        }
        session.handler.error_count() > 0
    };
    if (context_lint || trusted_lint) && emit_tokens(session) {
        return true;
    }
    let analysis_options = analysis::AnalysisOptions {
        target_triple: opts.target_triple.clone(),
        target_cpu: opts.target_cpu.clone(),
        target_features: opts.target_features.clone(),
        native_simd_lanes: link::native_simd_lanes(&target.cpu, &target.triple, &target.features)
            as i64,
        partial_moves: opts.partial_moves,
        no_gc: opts.no_gc,
        strict_memory: opts.strict_memory,
        deny_unknown_attrs: opts.deny_unknown_attrs,
        deny_trusted: opts.deny_trusted,
        trusted_budget: opts.trusted_budget,
        locked: opts.locked,
        c_include_paths: opts.c_include_paths.clone(),
        c_defines: opts.c_defines.clone(),
        c_std: opts.c_std.clone(),
        c_lang: opts.c_lang.clone(),
        c_sysroot: opts.c_sysroot.clone(),
        cache_dir: Some(link::cache::action_dir()),
        shared: opts.shared,
        require_hermetic: opts.require_hermetic,
        allow_dependency_actions: opts.allow_dependency_actions,
        // The CLI has no editor rename opt-ins.
        rename_outside_root_package: false,
        rename_split_shared_implementers: false,
        stop_after_resolution: trusted_lint,
        scope_names: None,
        text_filter: (!opts.keep_native_tests).then_some(crate::native_tests::strip_for_build),
        generations: None,
        prune_generated: false,
    };
    let project = analysis::Project::new(input, analysis_options);
    if trusted_lint {
        // `tn lint trusted` stops after resolution in the old pipeline too: the listing needs
        // no type check, so a type error elsewhere in the file does not appear.
        let frontend = project.analyze_frontend(&analysis::Overlay::default());
        let has_errors = frontend
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.level == diag::Level::Error);
        session.sm = frontend.sources;
        for diagnostic in &frontend.diagnostics {
            session.handler.emit(diagnostic.clone());
        }
        if !has_errors {
            if let Some(names) = project.resolved_trusted() {
                for name in &names {
                    println!("trusted {name}");
                }
                println!("{} trusted declaration(s)", names.len());
            }
        }
        trace_check_path();
        return true;
    }
    if context_lint {
        // `tn lint context` stops after the type check in the old pipeline, so
        // it uses the front end alone and keeps the checker diagnostics.
        let frontend = project.analyze_frontend(&analysis::Overlay::default());
        let has_errors = frontend
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.level == diag::Level::Error);
        session.sm = frontend.sources;
        for diagnostic in &frontend.diagnostics {
            session.handler.emit(diagnostic.clone());
        }
        if !has_errors {
            if let Some(data) = frontend.data.as_ref() {
                crate::lint::report_context_uses(
                    &session.handler,
                    &data.flat_ast.items,
                    &data.resolution,
                    &data.check,
                );
            }
        }
        trace_check_path();
        return true;
    }
    let result = crate::daemon::analyze(project, &analysis::Overlay::default());
    if let Ok(semantic) = &result {
        if let Some(data) = &semantic.frontend.data {
            // `project` is always valid, including the stdlib's open_project_root body.
            // Other literal scope calls need the old pipeline's owning-target table.
            let scope_calls = Handler::new();
            analysis::scope_names::validate(
                &data.flat_ast.items,
                &data.defs,
                &data.check,
                &semantic.frontend.sources,
                &["project".to_string()],
                &scope_calls,
            );
            if scope_calls.error_count() > 0 {
                return false;
            }
        }
    }
    // Defer printing until dispatch is final: a fallback must not duplicate tokens.
    if emit_tokens(session) {
        return true;
    }
    match result {
        Ok(semantic) => {
            let diagnostics = semantic.all_diagnostics();
            let has_errors = diagnostics
                .iter()
                .any(|diagnostic| diagnostic.level == diag::Level::Error);
            // The old pipeline returns before its trusted report when the front
            // end failed; semantic-stage errors do not suppress the listing.
            let frontend_error = semantic
                .frontend
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.level == diag::Level::Error);
            if !has_errors && opts.emit_abi {
                if let Some(data) = semantic.frontend.data.as_ref() {
                    // A check prints the manifest; a baseline is a build-only comparison.
                    let _ = emit_abi_manifest(
                        &session.handler,
                        opts,
                        None,
                        false,
                        None,
                        &data.check,
                        &data.defs,
                    );
                }
            }
            session.sm = semantic.frontend.sources.clone();
            for diagnostic in diagnostics {
                session.handler.emit(diagnostic);
            }
            if opts.trusted_report && !frontend_error {
                if let Some(data) = semantic.frontend.data.as_ref() {
                    print_trusted(&data.defs, &data.resolution.trusted);
                }
            }
            // The dumps come before the MIR analyses in the old pipeline, so they are printed
            // when the stage that feeds them succeeded, even if a later analysis reports an
            // error: the AST after a clean front end, the HIR once it is lowered and checked.
            // The resolution dump precedes the type check's early return in the old pipeline,
            // so it prints whenever resolution produced a result.
            if opts.emit_resolution {
                if let Some(data) = semantic.frontend.data.as_ref() {
                    print_resolution(&session.sm, data, input);
                }
            }
            if !frontend_error {
                if let Some(data) = semantic.frontend.data.as_ref() {
                    if opts.emit_ast {
                        print!("{}", pretty::print_crate(&data.ast));
                    }
                }
                if opts.emit_hir {
                    if let Some(hir) = semantic.hir.as_ref() {
                        print!("{}", hir::dump(hir));
                    }
                }
                // The alias and storage reports also come before the later checks, so they
                // print as soon as the analysis computed them.
                if let Some(data) = semantic.frontend.data.as_ref() {
                    if opts.emit_alias {
                        if let Some(effects) = semantic.effects.as_ref() {
                            print!("{}", analyses::dump::effects(effects, &data.defs));
                        }
                    }
                    if opts.explain_memory {
                        if let Some(storage) = semantic.storage.as_ref() {
                            print!(
                                "{}",
                                analyses::report::explain_storage(storage, &data.check, &data.defs)
                            );
                        }
                    }
                    // The MIR dumps are the program after every analysis accepted it.
                    if !has_errors {
                        if let Some(mir) = semantic.mir.as_ref() {
                            if opts.emit_mir {
                                print!("{}", mir::dump(mir, &data.check.cx, &data.defs));
                            }
                            if opts.emit_loops {
                                print_loops(mir, &data.check, opts);
                            }
                            if opts.explain_parallel {
                                if let Some(effects) = semantic.effects.as_ref() {
                                    let mut db = analyses::db::Db::new();
                                    let liveness = db.liveness_all(mir);
                                    print_parallel_regions(
                                        mir,
                                        liveness,
                                        effects,
                                        &data.defs,
                                        &data.check,
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
        Err(panic) => session.handler.emit(
            diag::Diagnostic::error(
                "E9000",
                format!("internal compiler error during analysis: {}", panic.message),
            )
            .unlocated(),
        ),
    }
    trace_check_path();
    true
}

/// Test-only marker for the analysis-driven `check`/`lint` paths, mirroring the
/// build path's marker so a test can tell which pipeline answered.
fn trace_check_path() {
    if std::env::var_os("TN_F0B_TRACE").is_some() {
        eprintln!("f0b: check/lint front end ran through analysis::Project");
    }
}

/// F0b: the entry-point signature rule for a **built** program (Phase 51
/// 51A/Design §3.1). The analysis front end already rejects a generic `main`
/// (E2206); this check needs the checked signature table, so both the old
/// pipeline and the analysis-driven build share it.
pub(crate) fn validate_entry(
    flat_ast: &ast::Crate,
    checked: &ty::CheckResult,
    resolution: &resolve::Resolution,
    building: bool,
    handler: &Handler,
) -> bool {
    if !building {
        return true;
    }
    let entry = flat_ast.items.iter().find_map(|item| match item {
        ast::Item::Fn(decl) if decl.name.as_ref() == "main" => Some(decl),
        _ => None,
    });
    let Some(decl) = entry else {
        return true;
    };
    let Some(def) = resolution.def_of(decl.id) else {
        return true;
    };
    let params = checked
        .tables
        .fn_sigs
        .get(&def)
        .map(|sig| sig.params.clone())
        .unwrap_or_default();
    let ok = match params.len() {
        0 => true,
        1 => {
            let resolved = checked.cx.resolve(params[0]);
            matches!(
                checked.cx.kind(resolved),
                ty::TyKind::Struct(param_def, _) if Some(*param_def) == resolution.process_context
            )
        }
        _ => false,
    };
    if !ok {
        handler.emit(
            diag::Diagnostic::error(
                "E5101",
                "the entry point `main` takes no parameters, or a single \
                 `std.context.ProcessContext`",
            )
            .with_primary(decl.span, "not the entry signature"),
        );
    }
    ok
}

/// The linker symbols of every required `extern(ABI)` import (function or
/// foreign global), for a link failure that names the unresolved symbol
/// (Phase 49 §2.9/§9).
pub(crate) fn import_symbols(
    checked: &ty::CheckResult,
    defs: &resolve::DefTable,
) -> Vec<(String, span::Span)> {
    checked
        .tables
        .extern_fns
        .iter()
        .filter(|(_, f)| f.is_import)
        .map(|(def, f)| (f.symbol.clone(), defs.get(*def).span))
        .chain(
            checked
                .tables
                .extern_globals
                .iter()
                .map(|(def, g)| (g.symbol.clone(), defs.get(*def).span)),
        )
        .collect()
}

/// 0=disabled,1=explicit definitions,2=global override. Safety profiles win.
pub(crate) fn experimental_mode(opts: &Options, variable: &str, attributed: bool) -> u8 {
    if !cfg!(target_arch = "x86_64")
        || opts.backend != Backend::Llvm
        || opts.shared
        || opts.debug_info
        || !opts
            .target_triple
            .as_deref()
            .is_none_or(|t| t.starts_with("x86_64"))
    {
        return 0;
    }
    match std::env::var(variable).as_deref() {
        Ok("0") => 0,
        Ok("1") => 2,
        _ => u8::from(attributed),
    }
}
pub(crate) fn owner_slot_experiment(opts: &Options) -> bool {
    experimental_mode(opts, "TN_EXPERIMENTAL_OWNER_SLOTS", false) == 2
}

/// F0b: emits LLVM for a coherent checked program and links it when this is a
/// build. Shared by the old pipeline's LLVM arm and the analysis-driven build,
/// so both produce byte-identical IR/caching.
/// `TN_TEST_OS_FAULTS=1` at build time selects the runtime variant with file and watcher fault
/// injection (Phase 51 section 2.39); it exists for the library's own tests.
fn os_faults_requested() -> bool {
    std::env::var("TN_TEST_OS_FAULTS").is_ok_and(|v| v == "1")
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_llvm_and_link(
    sm: &span::SourceMap,
    files: &mut HashMap<String, String>,
    handler: &Handler,
    opts: &Options,
    target: &link::Target,
    package_output: Option<&Path>,
    checked: &ty::CheckResult,
    defs: &resolve::DefTable,
    mir: &mir::Mir,
    module_graph: Option<&resolve::modules::ModuleGraph>,
    root_src: SourceId,
    no_gc_mode: bool,
    building: bool,
    import_symbols: &[(String, span::Span)],
    header_notes: &[String],
    owner_slots: &[codegen_llvm::OwnerSlot],
) -> bool {
    let fingerprints: Vec<(String, String)> = {
        let mut out = vec![{
            let file = sm.file(root_src);
            (file.name().to_string(), file.text().to_string())
        }];
        if let Some(graph) = module_graph {
            for module in &graph.modules {
                let file = sm.file(module.source);
                out.push((file.name().to_string(), file.text().to_string()));
            }
        }
        out
    };
    let mut current: HashMap<String, String> = HashMap::with_capacity(fingerprints.len());
    for (name, text) in &fingerprints {
        let fp = span::hash::file_hash(text.as_bytes());
        files.insert(name.clone(), fp.clone());
        current.insert(name.clone(), fp);
    }
    let tls = program_uses_tls(sm, module_graph);
    let crypto = program_uses_std_module(sm, module_graph, "std.crypto");
    let archive = program_uses_std_module(sm, module_graph, "std.archive");
    let cares = program_uses_cares(sm, mir, defs);
    if building && (tls || crypto || cares) && opts.toolchain != link::toolchain::Toolchain::Clang {
        handler.emit(
            diag::Diagnostic::error(
                "E0702",
                "TLS, crypto and c-ares providers require --toolchain clang in this SDK",
            )
            .unlocated(),
        );
        return false;
    }
    let cares_test = std::env::var("TN_TEST_DNS_CARES").is_ok_and(|value| value == "1");
    let zones = program_uses_zones(sm, mir, defs);
    if zones && building {
        current.insert(
            "<native:tz-runtime>".into(),
            span::hash::file_hash(codegen_llvm::tz_fragment_source().as_bytes()),
        );
    }
    let idna = program_reaches_native(sm, mir, defs, |name| name == "tn_net_idna_ascii");
    if idna && building {
        current.insert(
            "<native:idna-runtime>".into(),
            span::hash::file_hash(codegen_llvm::idna_fragment_source().as_bytes()),
        );
    }
    // Full LLVM emission includes the parser bodies even when a client
    // only converts TomlValue. Those bodies still reference the C adapter.
    let toml = module_graph.is_some_and(|graph| {
        graph
            .modules
            .iter()
            .any(|module| sm.file(module.source).name() == "<stdlib:std.toml>")
    }) || program_reaches_native(sm, mir, defs, |name| name.starts_with("tn_toml_"));
    if toml && building {
        current.insert(
            "<native:toml-runtime>".into(),
            span::hash::file_hash(codegen_llvm::toml_fragment_source().as_bytes()),
        );
    }
    let rand = program_reaches_native(sm, mir, defs, |name| name == "tn_rand_fill");
    if rand && building {
        current.insert(
            "<native:rand-runtime>".into(),
            span::hash::file_hash(codegen_llvm::rand_fragment_source().as_bytes()),
        );
    }
    let yaml = program_reaches_native(sm, mir, defs, |name| name.starts_with("tn_yaml_"));
    if yaml && building {
        current.insert(
            "<native:yaml-runtime>".into(),
            span::hash::file_hash(codegen_llvm::yaml_fragment_source().as_bytes()),
        );
    }
    // Importing the HTTP module emits concrete bodies with HTTP native
    // references even when the application only uses listener lifecycle APIs.
    let http = module_graph.is_some_and(|graph| {
        graph
            .modules
            .iter()
            .any(|module| sm.file(module.source).name() == "<stdlib:std.net.http>")
    }) || program_reaches_native(sm, mir, defs, |name| name.starts_with("tn_http_"));
    let http2 =
        tls && http && program_reaches_native(sm, mir, defs, |name| name.starts_with("tn_h2_"));
    if http2 && building {
        current.insert(
            "<native:http2-runtime>".into(),
            span::hash::file_hash(codegen_llvm::http2_fragment_source().as_bytes()),
        );
    }
    if http && building {
        current.insert(
            "<native:http-runtime>".into(),
            span::hash::file_hash(codegen_llvm::http_fragment_source().as_bytes()),
        );
    }
    let regex = program_reaches_native(sm, mir, defs, |name| name.starts_with("tn_regex_"));
    if regex && building {
        current.insert(
            "<native:regex-runtime>".into(),
            span::hash::file_hash(codegen_llvm::regex_fragment_source().as_bytes()),
        );
    }
    let unicode = program_uses_unicode(sm, mir, defs);
    if unicode && building {
        current.insert(
            "<native:unicode-runtime>".into(),
            span::hash::file_hash(codegen_llvm::unicode_fragment_source().as_bytes()),
        );
    }
    let unicode_text =
        regex || program_reaches_native(sm, mir, defs, |name| name.starts_with("tn_uxt_"));
    if unicode_text && building {
        current.insert(
            "<native:unicode-text-runtime>".into(),
            span::hash::file_hash(codegen_llvm::unicode_text_fragment_source().as_bytes()),
        );
    }
    if cares && building {
        current.insert(
            "<native:net_dns_cares-runtime>".into(),
            span::hash::file_hash(cares_fragment(target, cares_test).source.as_bytes()),
        );
        match link::cares_provider::fingerprint(target, opts.opt_level, opts.shared) {
            Ok(key) => {
                current.insert("<native:net_dns_cares>".into(), key);
            }
            Err(message) => {
                link::report_link_failure(handler, "E0702", message, import_symbols, header_notes);
                return false;
            }
        }
    }
    let mut tls_plan = None;
    if tls && building {
        current.insert(
            "<native:tls-runtime>".into(),
            span::hash::file_hash(codegen_llvm::tls_fragment_source().as_bytes()),
        );
    }
    if archive && building {
        current.insert(
            "<native:archive-runtime>".into(),
            span::hash::file_hash(codegen_llvm::archive_fragment_source().as_bytes()),
        );
        for (name, source) in [
            ("<native:zstd>", codegen_llvm::ZSTD_RUNTIME),
            ("<native:lz4>", codegen_llvm::LZ4_RUNTIME),
            ("<native:brotli_encoder>", codegen_llvm::BROTLI_ENCODER),
            ("<native:brotli_decoder>", codegen_llvm::BROTLI_DECODER),
            ("<native:brotli_common>", codegen_llvm::BROTLI_COMMON),
        ] {
            current.insert(name.into(), span::hash::file_hash(source.as_bytes()));
        }
    }
    if crypto && building {
        current.insert(
            "<native:crypto-runtime>".into(),
            span::hash::file_hash(codegen_llvm::crypto_fragment_source().as_bytes()),
        );
        current.insert(
            "<native:sodium>".into(),
            span::hash::file_hash(codegen_llvm::SODIUM_RUNTIME.as_bytes()),
        );
    }
    if (tls || crypto) && building {
        match link::provider_cache::prepare(target, opts.opt_level, opts.shared) {
            Ok(key) => {
                let provider = if tls {
                    "<native:tls>"
                } else {
                    "<native:crypto>"
                };
                current.insert(provider.into(), key.key().to_owned());
                tls_plan = Some(key);
            }
            Err(message) => {
                link::report_link_failure(handler, "E0702", message, import_symbols, header_notes);
                return false;
            }
        }
    }
    if target.native.is_some() {
        current.insert(
            "<native:toolchain>".into(),
            target.native_identity().to_owned(),
        );
    }
    let program_fp = link::cache::program_fingerprint(&current);
    let prefix = link::cache::key_prefix(
        &target.triple,
        &target.cpu,
        &opts.target_features,
        opts.opt_level,
    );
    let link_fp = {
        let mut bytes = Vec::new();
        for input in &target.link {
            bytes.extend_from_slice(input.as_bytes());
            bytes.push(0);
            bytes.extend_from_slice(&std::fs::read(input).unwrap_or_default());
            bytes.push(0);
        }
        // Phase 44 §26 item 5: the scope table is emitted into the program.
        for (name, path) in &target.scopes {
            bytes.extend_from_slice(b"scope\0");
            bytes.extend_from_slice(name.as_bytes());
            bytes.push(0);
            bytes.extend_from_slice(path.as_bytes());
            bytes.push(0);
        }
        if bytes.is_empty() {
            String::new()
        } else {
            format!("l{}", span::hash::file_hash(&bytes))
        }
    };
    let bounds_experiment = std::env::var("TN_EXPERIMENTAL_BOUNDS_CHECKS").as_deref() == Ok("1");
    let dynamic_mode = experimental_mode(
        opts,
        "TN_EXPERIMENTAL_DYNAMIC_LOOPS",
        !checked.tables.experimental_dynamic_loop.is_empty(),
    );
    let owner_mode = experimental_mode(
        opts,
        "TN_EXPERIMENTAL_OWNER_SLOTS",
        !checked.tables.experimental_owner_return_slots.is_empty(),
    );
    let variant = format!(
        "{}i4v4{}bcev2{}dlv4{}nv1sc1",
        if no_gc_mode { "ng" } else { "g" },
        owner_mode,
        u8::from(bounds_experiment),
        dynamic_mode
    );
    let variant = if target.debug {
        format!("{variant}d")
    } else {
        variant.to_string()
    };
    // Phase 51 section 2.39: the fault-injection runtime is a separate variant, so a test build
    // never reuses a normal program and a normal build never reuses a faulting one.
    let os_faults = os_faults_requested();
    let variant = if os_faults {
        format!("{variant}of")
    } else {
        variant
    };
    let variant = if opts.shared {
        format!("{variant}sh")
    } else {
        variant
    };
    let program_cache_key =
        |backend: &str| format!("{prefix}{backend}{variant}p{program_fp}{link_fp}");
    // Only a successful, byte-verified build can skip the backend. Coverage
    // maps and requested LLVM dumps still require the complete emission path.
    let ordinary = building
        && opts.backend == Backend::Llvm
        && !opts.shared
        && !opts.emit_llvm
        && opts.test.coverage.is_none();
    if ordinary {
        let out = link::output_path(
            opts.input.as_deref(),
            opts.output.as_deref(),
            package_output,
        );
        let key = program_cache_key("llvm");
        if link::cache::artifact_is_current(&key, Path::new(&out))
            && link::cache::has_llvm_module(&key)
        {
            return true;
        }
    }
    let loop_gating = analyses::mir_loops::gating_with_types(mir, &checked.cx);
    // The bounded family currently duplicates LLVM's O2 result while adding
    // analysis cost. Keep it opt-in until a measured production gain exists.
    let proven_bounds = if bounds_experiment {
        analyses::mir_bounds::analyze(mir, &checked.cx, &checked.tables)
    } else {
        Default::default()
    };
    let dynamic_loops: Vec<codegen_llvm::DynamicLoop<'_>> = if dynamic_mode != 0 {
        analyses::mir_loops::dynamic::analyze_selected(
            mir,
            &checked.cx,
            (dynamic_mode == 1).then_some(&checked.tables.experimental_dynamic_loop),
        )
        .into_iter()
        .map(|p| codegen_llvm::DynamicLoop {
            source: p.source(),
            generation: p.generation,
            body: p.body,
            preheader: p.preheader,
            header: p.header,
            blocks: p.blocks,
            bound: p.bound,
            induction: p.induction,
            buffers: p
                .buffers
                .into_iter()
                .map(|b| codegen_llvm::DynamicBuffer {
                    local: b.local,
                    bytes: b.bytes,
                    write: b.write,
                })
                .collect(),
            scalar_calls: p
                .scalar_calls
                .into_iter()
                .map(|c| (c.caller, c.block, c.statement))
                .collect(),
            accesses: p
                .accesses
                .into_iter()
                .map(|a| (a.block, a.statement))
                .collect(),
        })
        .collect()
    } else {
        Vec::new()
    };
    let all_types: Vec<ty::TyId> = checked.types.values().copied().collect();
    // Phase 44 §26 item 6: a program always has the scope `project`, even without a manifest.
    let scope_table: Vec<(String, String)> = if target.scopes.is_empty() {
        vec![("project".to_string(), ".".to_string())]
    } else {
        target.scopes.clone()
    };
    let inputs = codegen_llvm::BackendInputs {
        owner_slots,
        proven_bounds: &proven_bounds,
        dynamic_loops: &dynamic_loops,
        tables: &checked.tables,
        defs,
        loop_gating: &loop_gating,
        cx: &checked.cx,
        struct_instances: &checked.struct_instances,
        triple: opts.target_triple.as_deref(),
        shared: opts.shared,
        no_gc: no_gc_mode,
        scopes: &scope_table,
        target_cpu: opts.target_cpu.as_deref(),
        target_features: &opts.target_features,
        all_types: &all_types,
        source_map: sm,
        readable_symbols: building && (opts.opt_level == 0 || opts.debug_info) && !opts.shared,
        optimized: opts.opt_level > 0,
    };
    let codegen = if opts.test.coverage.is_some() {
        codegen_llvm::emit_with_coverage(mir, &inputs, opts.test.coverage_origin.as_ref())
    } else if ordinary && target.link.is_empty() {
        crate::daemon::emit(mir, &inputs)
    } else {
        codegen_llvm::emit(mir, &inputs)
    };
    for diagnostic in codegen.errors {
        handler.emit(diagnostic);
    }
    if handler.error_count() > 0 {
        return false;
    }
    if no_gc_mode {
        if let Some(symbol) = no_gc_emitted_violation(&codegen.ir) {
            handler.emit(
                diag::Diagnostic::error(
                    "E9003",
                    format!(
                        "the emitted code references `@{symbol}` in the no-GC mode \
                         (level 0 forbids collector and compiler allocation entry points)"
                    ),
                )
                .unlocated(),
            );
            return false;
        }
    }
    if opts.emit_llvm {
        print!("{}", codegen.ir);
    }
    if building && opts.backend == Backend::Llvm {
        let out = link::output_path(
            opts.input.as_deref(),
            opts.output.as_deref(),
            package_output,
        );
        let out = shared_output(opts, out);
        // SourceMap also owns spans from previous daemon requests. A
        // removed import must not select a native fragment in the new program.
        let active = std::iter::once(root_src).chain(
            module_graph
                .into_iter()
                .flat_map(|graph| graph.modules.iter().map(|module| module.source))
                .filter(|id| *id != root_src),
        );
        let counters = program_names_a_counter(sm, active.clone());
        let with_fragments = fragments_for(sm, target, active);
        let with_fragments = if cares {
            let mut linked = with_fragments.unwrap_or_else(|| target.clone());
            linked
                .fragments
                .retain(|fragment| fragment.name != "net" && fragment.name != "net_dns_cares");
            linked.fragments.push(cares_fragment(target, cares_test));
            Some(linked)
        } else {
            with_fragments
        };
        let mut with_fragments = with_fragments;
        for (enabled, name, source) in [
            (tls, "tls", codegen_llvm::tls_fragment_source()),
            (crypto, "crypto", codegen_llvm::crypto_fragment_source()),
            (crypto, "sodium", codegen_llvm::SODIUM_RUNTIME),
            (archive, "archive", codegen_llvm::archive_fragment_source()),
            (archive, "zstd", codegen_llvm::ZSTD_RUNTIME),
            (archive, "lz4", codegen_llvm::LZ4_RUNTIME),
            (archive, "brotli_encoder", codegen_llvm::BROTLI_ENCODER),
            (archive, "brotli_decoder", codegen_llvm::BROTLI_DECODER),
            (archive, "brotli_common", codegen_llvm::BROTLI_COMMON),
        ] {
            if enabled {
                let linked = with_fragments.get_or_insert_with(|| target.clone());
                linked.fragments.push(link::Fragment {
                    name: name.into(),
                    source: source.to_string(),
                    libs: Vec::new(),
                });
            }
        }
        let with_fragments = if zones {
            let mut linked = with_fragments.unwrap_or_else(|| target.clone());
            linked.fragments.push(link::Fragment {
                name: "tz".into(),
                source: codegen_llvm::tz_fragment_source().to_string(),
                libs: Vec::new(),
            });
            Some(linked)
        } else {
            with_fragments
        };
        let with_fragments = if toml {
            let mut linked = with_fragments.unwrap_or_else(|| target.clone());
            linked.fragments.push(link::Fragment {
                name: "toml".into(),
                source: codegen_llvm::toml_fragment_source().to_string(),
                libs: Vec::new(),
            });
            Some(linked)
        } else {
            with_fragments
        };
        let with_fragments = if rand {
            let mut linked = with_fragments.unwrap_or_else(|| target.clone());
            let windows = if linked.triple.is_empty() {
                cfg!(windows)
            } else {
                linked.triple.contains("windows")
            };
            linked.fragments.push(link::Fragment {
                name: "rand".into(),
                source: codegen_llvm::rand_fragment_source().to_string(),
                libs: if windows {
                    vec!["bcrypt".into()]
                } else {
                    Vec::new()
                },
            });
            Some(linked)
        } else {
            with_fragments
        };
        let with_fragments = if yaml {
            let mut linked = with_fragments.unwrap_or_else(|| target.clone());
            linked.fragments.push(link::Fragment {
                name: "yaml".into(),
                source: codegen_llvm::yaml_fragment_source().to_string(),
                libs: Vec::new(),
            });
            Some(linked)
        } else {
            with_fragments
        };
        let with_fragments = if http2 {
            let mut linked = with_fragments.unwrap_or_else(|| target.clone());
            linked.fragments.push(link::Fragment {
                name: "http2".into(),
                source: codegen_llvm::http2_fragment_source().to_string(),
                libs: Vec::new(),
            });
            Some(linked)
        } else {
            with_fragments
        };
        let with_fragments = if http {
            let mut linked = with_fragments.unwrap_or_else(|| target.clone());
            let windows = if linked.triple.is_empty() {
                cfg!(windows)
            } else {
                linked.triple.contains("windows")
            };
            linked.fragments.push(link::Fragment {
                name: "http".into(),
                source: codegen_llvm::http_fragment_source().to_string(),
                libs: if windows {
                    vec!["bcrypt".into()]
                } else {
                    Vec::new()
                },
            });
            Some(linked)
        } else {
            with_fragments
        };
        let with_fragments = if regex {
            let mut linked = with_fragments.unwrap_or_else(|| target.clone());
            linked.fragments.push(link::Fragment {
                name: "regex".into(),
                source: codegen_llvm::regex_fragment_source().to_string(),
                libs: Vec::new(),
            });
            Some(linked)
        } else {
            with_fragments
        };
        let with_fragments = if unicode {
            let mut linked = with_fragments.unwrap_or_else(|| target.clone());
            linked.fragments.push(link::Fragment {
                name: "unicode".into(),
                source: codegen_llvm::unicode_fragment_source().to_string(),
                libs: Vec::new(),
            });
            Some(linked)
        } else {
            with_fragments
        };
        let with_fragments = if unicode_text {
            let mut linked = with_fragments.unwrap_or_else(|| target.clone());
            linked.fragments.push(link::Fragment {
                name: "unicode-text".into(),
                source: codegen_llvm::unicode_text_fragment_source().to_string(),
                libs: Vec::new(),
            });
            Some(linked)
        } else {
            with_fragments
        };
        let with_fragments = if idna {
            let mut linked = with_fragments.unwrap_or_else(|| target.clone());
            let linux = if target.triple.is_empty() {
                cfg!(target_os = "linux")
            } else {
                target.triple.contains("linux")
            };
            linked.fragments.push(link::Fragment {
                name: "idna".into(),
                source: codegen_llvm::idna_fragment_source().to_string(),
                libs: if linux {
                    vec!["dl".into(), "pthread".into()]
                } else {
                    Vec::new()
                },
            });
            Some(linked)
        } else {
            with_fragments
        };
        let target = with_fragments.as_ref().unwrap_or(target);
        let runtime = if opts.test.coverage.is_some() {
            codegen_llvm::runtime_source_coverage(no_gc_mode, counters)
        } else {
            codegen_llvm::runtime_source_variant(no_gc_mode, counters)
        };
        let runtime = if os_faults {
            format!(
                "#define TN_OS_FAULTS 1
{runtime}"
            )
        } else {
            runtime
        };
        let cache_key = match &codegen.coverage {
            Some(map) => format!("{}cov1{}", program_cache_key("llvm"), map.build_id),
            None => program_cache_key("llvm"),
        };
        let cached = link::cache::has_program(&cache_key, link::cache::Backend::Llvm);
        let fresh = cached && link::cache::artifact_is_current(&cache_key, Path::new(&out));
        if !fresh {
            let target_dir = pkg::target_dir_for(opts.input.as_deref().map(Path::new));
            if let Err(message) = link::build_llvm_prepared(
                &codegen.ir,
                &runtime,
                Path::new(&out),
                target,
                opts.opt_level,
                &target_dir,
                opts.shared,
                tls_plan.as_deref(),
            ) {
                link::report_link_failure(handler, "E0702", message, import_symbols, header_notes);
                return false;
            }
            link::cache::record_program(&cache_key, link::cache::Backend::Llvm, Path::new(&out));
        }
        if let Some(map) = &codegen.coverage {
            let destination = crate::native_artifact::map_path(Path::new(&out));
            if let Err(error) = crate::native_artifact::invalidate(&destination)
                .and_then(|()| crate::native_artifact::publish(&destination, &map.encode()))
            {
                handler.emit(
                    diag::Diagnostic::error("E0703", format!("coverage map: {error}")).unlocated(),
                );
                return false;
            }
        }
    }
    true
}

/// F0b: runs the built executable for `tn run`.
pub(crate) fn run_built_program(
    handler: &Handler,
    opts: &Options,
    target: &link::Target,
    package_output: Option<&Path>,
    building: bool,
) {
    if building {
        crate::install::install_built_program(handler, opts, target, package_output);
    }
    if !(building && opts.command == Command::Run && handler.error_count() == 0) {
        return;
    }
    let exe = link::output_path(
        opts.input.as_deref(),
        opts.output.as_deref(),
        package_output,
    );
    // Phase 44 §26 item 6: a program run by `tn run` learns its resource base, the package root
    // (`package_output` is `<root>/target/<profile>`). A single file has none.
    let package_root: Option<String> = package_output
        .and_then(Path::parent)
        .and_then(Path::parent)
        .map(|root| root.to_string_lossy().into_owned());
    if crate::daemon::auto::defer(&exe, package_root.as_deref()) {
        return;
    }
    let mut environment: Vec<(&str, &str)> = run_environment(opts).to_vec();
    if let Some(root) = &package_root {
        environment.push(("TN_PACKAGE_ROOT", root.as_str()));
    }
    match link::run_executable(Path::new(&exe), &environment) {
        Ok(stdout) => print!("{stdout}"),
        Err(message) => handler.emit(diag::Diagnostic::error("E0703", message).unlocated()),
    }
}

/// Phase 53 section 2.17/2.29: builds and optionally prints/writes the Public ABI manifest,
/// compares it with `abi_baseline`, and reports **E5314**/**E5315**/**E5311**/**E0703**. The checked
/// tables are the input, so both the old pipeline and the analysis-driven build/check use it.
/// Returns `false` after a diagnostic that must stop the command.
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_abi_manifest(
    handler: &diag::Handler,
    opts: &Options,
    package_output: Option<&Path>,
    building: bool,
    abi_baseline: Option<&Path>,
    checked: &ty::CheckResult,
    defs: &resolve::DefTable,
) -> bool {
    if !(opts.emit_abi || (building && abi_baseline.is_some())) {
        return true;
    }
    let name_of = |def: resolve::DefId| defs.get(def).name.to_string();
    match ty::public_manifest::build_manifest(
        &checked.cx,
        &checked.tables,
        &name_of,
        opts.target_triple
            .as_deref()
            .or(Some(&crate::tooling::host_triple())),
    ) {
        Ok(manifest) => {
            let text = manifest.render();
            if opts.emit_abi {
                print!("{text}");
            }
            if building {
                if let Some(baseline) = abi_baseline {
                    if !check_abi_baseline(handler, baseline, &text) {
                        return false;
                    }
                }
            }
            if opts.emit_abi && building {
                let out = link::output_path(
                    opts.input.as_deref(),
                    opts.output.as_deref(),
                    package_output,
                );
                if let Some(parent) = Path::new(&out).parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let abi_path = Path::new(&out).with_extension("tnabi");
                if let Err(err) = std::fs::write(&abi_path, &text) {
                    handler.emit(
                        diag::Diagnostic::error(
                            "E0703",
                            format!("cannot write `{}`: {err}", abi_path.display()),
                        )
                        .unlocated(),
                    );
                    return false;
                }
            }
            true
        }
        Err(ty::public_manifest::ManifestError::Empty) => {
            if building && abi_baseline.is_some() {
                handler.emit(
                    diag::Diagnostic::error(
                        "E5315",
                        "an ABI baseline was given but this library declares no public member (Phase 53 section 2.29)",
                    )
                    .unlocated(),
                );
                return false;
            }
            true
        }
        Err(ty::public_manifest::ManifestError::Mixed(found)) => {
            let list: Vec<String> = found.iter().map(|(f, m)| format!("{f} {m}")).collect();
            handler.emit(
                diag::Diagnostic::error(
                    "E5311",
                    format!(
                        "one library has one family and major: this compilation declares {} (Phase 53 section 2.16)",
                        list.join(", ")
                    ),
                )
                .unlocated(),
            );
            false
        }
    }
}

/// Phase 40 trusted tooling: the `trusted <name>` listing shared by
/// `--trusted-report` and `tn lint trusted`.
pub(crate) fn print_trusted(defs: &resolve::DefTable, trusted: &[resolve::DefId]) {
    for def in trusted {
        println!("trusted {}", defs.get(*def).name.as_ref());
    }
}

fn run_inner(session: &mut Session, src: SourceId, opts: &Options) {
    // Phase 33 E3301/E3302: reject a malformed `--target-cpu` /
    // `--target-feature` before any work, so the failure names the value and
    // the valid form instead of surfacing late as a `clang` failure (E0702). Well-formed but semantically unknown values still pass through
    // to `clang`, which owns that database.
    if let Err(target_error) =
        link::validate_target_options(opts.target_cpu.as_deref(), &opts.target_features)
    {
        session
            .handler
            .emit(diag::Diagnostic::error(target_error.code, target_error.message).unlocated());
        return;
    }
    let mut target = link::Target::from_options(
        opts.target_triple.as_deref(),
        opts.target_cpu.as_deref(),
        &opts.target_features,
    );
    if matches!(opts.command, Command::Build | Command::Run) {
        match opts.toolchain.discover(&target.triple) {
            Ok(native) => target.native = Some(native),
            Err(message) => {
                session
                    .handler
                    .emit(diag::Diagnostic::error("E0702", message).unlocated());
                return;
            }
        }
    }
    target.link = opts.link_inputs.clone();
    target.debug = opts.debug_info;
    if run_check_via_analysis(session, src, opts, &target) {
        return;
    }
    let sm = &mut session.sm;
    let handler: &Handler = &session.handler;
    if opts.command == Command::Fmt {
        let parsed = parse(sm, src);
        for diagnostic in parsed.errors {
            handler.emit(diagnostic);
        }
        if handler.error_count() > 0 {
            return;
        }
        // Phase 29 §5.1a: the formatter consumes the AST **plus** the
        // comment/trivia table from Phase 1, so a run never silently discards
        // comments — including the `//@`/`//~` test directives.
        let lexed = lex(sm, src);
        let source = sm.file(src).text();
        let comments: Vec<pretty::Comment> = lexed
            .trivia
            .iter()
            .map(|trivia| {
                let lo = trivia.span.lo.0 as usize;
                let hi = trivia.span.hi.0 as usize;
                pretty::Comment {
                    span: trivia.span,
                    text: source.get(lo..hi).unwrap_or_default().to_string(),
                }
            })
            .collect();
        let formatted = pretty::format_crate(&parsed.ast, &comments, source);
        for span in &formatted.unattached {
            // Phase 29 §7 W2603: the formatter could not attach a comment; it is
            // preserved anyway.
            handler.emit(
                diag::Diagnostic::warning("W2603", "formatter could not attach a comment")
                    .with_primary(*span, "preserved in place"),
            );
        }
        match link::format_source(&formatted.text, opts.input.as_deref(), opts.write) {
            Ok(text) => print!("{text}"),
            // Phase 29 rev 5 (CR-driver-06): a failed write is the formatter's
            // I/O failure (E2610), not E0004 ("malformed numeric literal").
            Err(message) => handler.emit(diag::Diagnostic::error("E2610", message)),
        }
        return;
    }

    if opts.emit_tokens {
        let lexed = lex(sm, src);
        // CR-driver-11: the lexer's diagnostics belong to this surface too. A
        // file with an invalid byte or an unterminated literal used to print a
        // token stream and report nothing.
        for diagnostic in lexed.errors {
            handler.emit(diagnostic);
        }
        for token in &lexed.tokens {
            println!("{:?}\t{}", token.kind, sm.span_to_string(token.span));
        }
        if handler.error_count() > 0 {
            return;
        }
    }

    let root_name = sm.file(src).name().to_string();

    // Phase 44: declarative package metadata is a pre-stage. It validates the
    // input's `package.tn.json` (when one is found), resolves path
    // dependencies, hashes the package sources, verifies `tn.lock` under
    // `--locked` (E4408/E4409), and freezes the `PackageGraph` before module
    // discovery. An input with no manifest stays on the Phase 43 synthetic
    // path. The graph feeds the build graph, `internal` visibility, and
    // (rev 11) the namespace-root bridge into discovery.
    //
    // S25 (rev 21): it also runs **before the root source is parsed**, because a
    // package's declared `semantics` decides the parser switches; resolving it
    // first is what makes `partial_moves` a per-package policy instead of a
    // command-line one.
    let mut package_resolution = pkg::resolve(sm, &root_name, opts.locked);
    for diagnostic in std::mem::take(&mut package_resolution.diagnostics) {
        handler.emit(diagnostic);
    }
    if handler.error_count() > 0 {
        return;
    }
    debug_assert!(package_resolution.graph.is_frozen());

    // The root source belongs to the graph's root package. The command-line
    // flag stays a build-wide **override** (it can only turn a switch on).
    let root_semantics = package_resolution
        .graph
        .get(package_resolution.graph.root())
        .metadata
        .semantics;
    // Phase 20 §13 item 1: the runtime variant is chosen once per build, from
    // the root package's declaration or the build-wide flag. A dependency's
    // `no_gc` still diagnoses its own sources (the per-file closure below) but
    // does not switch the runtime.
    let no_gc_mode = opts.no_gc || root_semantics.no_gc;
    let root_package_name = package_resolution
        .graph
        .get(package_resolution.graph.root())
        .metadata
        .name
        .to_string();
    let features = ParseFeatures {
        partial_moves: opts.partial_moves || root_semantics.partial_moves,
    };
    let parsed = parse_with(sm, src, features);
    for diagnostic in parsed.errors {
        handler.emit(diagnostic);
    }

    // `build`/`run` execute declared build actions; `check` never does (Phase
    // 44 §17, design §44/§90).
    let building = opts.command == Command::Build || opts.command == Command::Run;

    // Phase 44 §13 (rev 11): `tn build|run --write-lock` refreshes the
    // canonical lockfile beside the root manifest (the workspace root for a
    // workspace). `check` never reaches this code, and a synthetic
    // (no-manifest) graph has no lockfile. `--locked` drift already failed
    // above, so a locked build never silently refreshes a stale lockfile.
    if building && opts.write_lock && !package_resolution.graph.is_synthetic() {
        let lock_dir = package_resolution
            .graph
            .get(package_resolution.graph.root())
            .root
            .clone();
        if let Err(message) = pkg::Lockfile::write(&package_resolution.graph, &lock_dir) {
            // SPEC-GAP: phase-44 §13 rev 11 — the frozen E44xx table has no
            // "lockfile write failed" code; the conservative choice is E4401
            // (invalid/missing package metadata), reported with the path.
            // (delivery report T-G11-REM.)
            handler.emit(diag::Diagnostic::error("E4401", message));
            return;
        }
    }

    // A package build publishes its program under its own `target/`, split by
    // optimization level (`-O0`, the default, is debug; any `-O` is release).
    // A single file with no manifest keeps the `cc`-like working-directory
    // default, so a scratch build never creates a `target/` tree.
    let package_output = if package_resolution.graph.is_synthetic() {
        None
    } else {
        let root = package_resolution
            .graph
            .get(package_resolution.graph.root())
            .root
            .clone();
        Some(root.join("target").join(if opts.opt_level == 0 {
            "debug"
        } else {
            "release"
        }))
    };
    // Phase 44 increment 3: the default `BuildGraph` is a data/analysis stage
    // that lowers the frozen `PackageGraph` by the `src/`/`src/main.tn`
    // convention. Increment 4 evaluates an optional typed `build.tn` per
    // package at analysis time and lowers its custom targets through the same
    // IR; packages without one keep the default convention. Increment 5 lowers
    // the declared build actions through the frozen `ActionGraph`, validating
    // cycles/collisions/inputs and computing a deterministic `ActionKey`
    // without executing anything. `--emit-build-graph` exposes both dumps.
    let mut build_analysis = buildtn::analyze(
        &package_resolution.graph,
        sm,
        &build::target_facts::TargetFacts::of_triple(opts.target_triple.as_deref()),
    );
    for diagnostic in std::mem::take(&mut build_analysis.diagnostics) {
        handler.emit(diagnostic);
    }
    if handler.error_count() > 0 {
        return;
    }
    // Phase 44 §20.3/§20.4: the declared C artifacts are expanded against the
    // package tree **before** the action graph freezes, because each source is a
    // compile action (§20.4 item 1) and the frozen graph cannot gain one. The
    // evaluator still reads no file system; this stage does, once.
    let (c_libraries, c_diagnostics) =
        buildgraph::expand_c(&package_resolution.graph, &build_analysis.c_libraries);
    if !c_libraries.is_empty() && opts.toolchain != link::toolchain::Toolchain::Clang {
        handler.emit(
            diag::Diagnostic::error(
                "E0702",
                "package C libraries require --toolchain clang in this SDK",
            )
            .unlocated(),
        );
        return;
    }
    for diagnostic in c_diagnostics {
        handler.emit(diagnostic);
    }
    if handler.error_count() > 0 {
        return;
    }
    // The per-file compile actions and, over their objects, the archive
    // (static) or link (shared) action of §20.4 item 2.
    let triple = opts.target_triple.as_deref().unwrap_or("");
    let c_actions = [
        cbuild::compile_actions(&c_libraries, triple),
        cbuild::archive_actions(&c_libraries, triple),
    ];
    // §20.5 item 4: a `b.c.executable` that links a TypedNative library needs that
    // library built as a shared library first, and then links its import
    // library. The nested build is not a cache entry of this compilation: it
    // runs whenever a host is built, and the nested compilation's own caches make
    // it a no-op when nothing changed. The host's link action declares the import
    // library as an input, so the host relinks exactly when the library's bytes
    // change. A `--shared` build never builds the hosts that link it, which is
    // what ends the recursion.
    let mut host_actions = Vec::new();
    if !opts.shared {
        let hosts = match cbuild::typednative_hosts(&build_analysis.custom, &c_libraries, triple) {
            Ok(hosts) => hosts,
            Err(diagnostic) => {
                handler.emit(diagnostic);
                return;
            }
        };
        if building {
            // The nested build reads every file of every package it can see, so
            // the observation is taken once for all hosts.
            let observed_roots: Vec<PathBuf> = package_resolution
                .graph
                .iter()
                .filter(|package| package.manifest.is_some())
                .map(|package| package.root.clone())
                .collect();
            // A declared include root outside the packages holds headers the
            // observation does not cover; the cache is refused rather than reused
            // blindly (G44-11, recorded limit).
            let external_include = opts
                .c_include_paths
                .iter()
                .map(PathBuf::from)
                .chain(opts.c_sysroot.as_ref().map(PathBuf::from))
                .any(|declared| {
                    let Ok(real) = std::fs::canonicalize(&declared) else {
                        return false;
                    };
                    !observed_roots.iter().any(|root| {
                        std::fs::canonicalize(root).is_ok_and(|root| real.starts_with(&root))
                    })
                });
            for host in &hosts {
                let package_root = &package_resolution.graph.get(host.library.package).root;
                if let Err(message) = build_typednative_shared(
                    host,
                    package_root,
                    &observed_roots,
                    external_include,
                    opts,
                ) {
                    handler.emit(
                        diag::Diagnostic::error(execute::ACTION_EXECUTION_FAILED, message)
                            .with_primary(host.library.plan.span, "the host links this target"),
                    );
                    return;
                }
            }
        }
        host_actions.extend(
            hosts
                .iter()
                .map(|host| (host.library.package, cbuild::host_link_action(host, triple))),
        );
    }
    for (package, action) in host_actions {
        build_analysis
            .actions
            .entry(package)
            .or_default()
            .push(action);
    }
    for declared in c_actions {
        for (package, mut actions) in declared {
            build_analysis
                .actions
                .entry(package)
                .or_default()
                .append(&mut actions);
        }
    }
    let action_config = actions::ActionConfig {
        target_triple: opts.target_triple.clone(),
        target_cpu: opts.target_cpu.clone(),
        target_features: opts.target_features.clone(),
    };
    let mut action_build = actions::build(
        &package_resolution.graph,
        &build_analysis.actions,
        &action_config,
        opts.require_hermetic,
    );
    for diagnostic in action_build.diagnostics {
        handler.emit(diagnostic);
    }
    if handler.error_count() > 0 {
        return;
    }
    // Phase 44 increment 6: finalize the per-target `NamespaceRootTable` after
    // the `BuildGraph` freezes and before Phase 43 module discovery (design
    // §68). Every target gains the reserved `std` root; explicit roots are
    // validated for collisions (E4413/E4420/E4429) and ownership escapes
    // (E4414). Generated-source roots are visible only while their producing
    // action's key is current (design §67.1): `tn build`/`tn run` may have just
    // recorded it in the executor above, while `tn check` uses the restored
    // generation state and executes nothing.
    let mut build_graph = buildgraph::lower_all(
        &package_resolution.graph,
        &build_analysis.custom,
        &action_build.graph,
        &c_libraries,
    );
    // CR-build-06: lowering reports an inconsistent generated root instead of
    // dropping it silently.
    for diagnostic in build_graph.diagnostics() {
        handler.emit(diagnostic.clone());
    }
    if handler.error_count() > 0 {
        return;
    }
    debug_assert!(build_graph.is_frozen());
    debug_assert!(action_build.graph.is_frozen());

    // Phase 44 §20.5 item 2: a compilation's link inputs come from the
    // frozen graph, in `link_c_*` call order, appended after the `--link`
    // options the command line already placed. Only a linking command
    // consumes them: `tn check` links nothing (§20.7 item 1), so a
    // library it cannot build yet must not fail the check.
    // Phase 53 section 2.29 / Phase 44 section 23: the baseline manifest this build compares with.
    // The command line wins over a declaration (W5314); a check never compares.
    let mut abi_baseline: Option<PathBuf> = opts.abi_baseline.as_ref().map(PathBuf::from);
    // Phase 44 §26: `tn check` has the scope table too, so E4441 is reported without building.
    if !building {
        if let Some(id) =
            roots::target_owning_root_file(&package_resolution.graph, &build_graph, &root_name)
        {
            if let Some(definition) = build_graph.target(id) {
                target.scopes = definition
                    .scopes
                    .iter()
                    .map(|scope| (scope.name.clone(), scope.path.clone()))
                    .collect();
            }
        }
    }
    if building {
        if let Some(id) =
            roots::target_owning_root_file(&package_resolution.graph, &build_graph, &root_name)
        {
            if let Some(definition) = build_graph.target(id) {
                if let Some(declared) = &definition.abi_baseline {
                    let declared_path = package_resolution
                        .graph
                        .get(definition.package)
                        .root
                        .join(declared);
                    if abi_baseline.is_some() {
                        handler.emit(
                            diag::Diagnostic::warning(
                                "W5314",
                                format!(
                                    "`--abi-baseline` overrides the baseline `{}` that `build.tn` declares for `{}` (Phase 53 section 2.29)",
                                    declared.display(),
                                    definition.name
                                ),
                            )
                            .unlocated(),
                        );
                    } else {
                        abi_baseline = Some(declared_path);
                    }
                }
            }
            // Phase 44 §26: the scope table of the program being built.
            if let Some(definition) = build_graph.target(id) {
                target.install = definition.install.clone();
                target.scopes = definition
                    .scopes
                    .iter()
                    .map(|scope| (scope.name.clone(), scope.path.clone()))
                    .collect();
            }
            match c_link_inputs(&package_resolution.graph, &build_graph, id, &target.triple) {
                Ok(inputs) => target.link.extend(inputs),
                Err(diagnostic) => {
                    handler.emit(diagnostic);
                    return;
                }
            }
        }
    }

    // Phase 49A §5.3: record this compilation's `NativeAbiKey` in artifact
    // metadata. The build graph is target-agnostic at lowering time, so the
    // key is stamped here once the target configuration is known; the
    // compatibility check runs before execution (below).
    let native_abi_key =
        pkg::native::NativeAbiKey::for_target(opts.target_triple.as_deref(), &opts.target_features);
    if let Some(key) = &native_abi_key {
        build_graph.stamp_native_abi(key);
    }

    // Phase 44 increment 9: execute the declared actions for `tn build`/`tn
    // run`, reusing the content-addressed local cache. A successful run records
    // each produced generated-source product in the generation state, so the
    // root finalization below makes the generated namespace root visible
    // (design §67.1). `tn check` skips this entirely.
    if building {
        let cache = link::cache::action_dir();
        let result = {
            let mut executor = execute::ProcessExecutor;
            execute::run(
                &package_resolution.graph,
                &build_graph,
                &action_build.graph,
                &cache,
                &mut session.generations,
                &mut executor,
                &execute::ExecutionPolicy {
                    allow_dependency_actions: opts.allow_dependency_actions,
                },
            )
        };
        for diagnostic in result.diagnostics {
            handler.emit(diagnostic);
        }
        if handler.error_count() > 0 {
            return;
        }
    }

    if handler.error_count() == 0
        && build_analysis::applicable(opts)
        && !owner_slot_experiment(opts)
    {
        let lanes = link::native_simd_lanes(&target.cpu, &target.triple, &target.features) as i64;
        if build_analysis::run(
            sm,
            handler,
            &mut session.files,
            &mut session.generations,
            opts,
            &target,
            package_output.as_deref(),
            abi_baseline.as_deref(),
            lanes,
        ) {
            return;
        }
    }

    // Phase 49C §7.4: the restricted pre-discovery generation stage. A
    // source-only pass loads the ordinary import graph from the root and
    // collects every reachable `import c "header.h" as name` (root and
    // non-root modules). Each is translated through the 49B frontend and
    // committed as a `GeneratedSource(ProductId)` root before Phase 43
    // discovery freezes the module graph. It is transactional and records its
    // outcome in the generation state, so the root finalization below makes the
    // generated namespace visible only when the generation actually succeeded.
    //
    // When there is no integrated C import the pass has already produced the
    // exact discovery the graph needs, so it is reused below instead of parsing
    // every module a second time. Only a successful generation (which adds new
    // visible roots) forces a fresh discovery.
    // S25: a module is parsed under its **own package's** declared semantics,
    // which is why the resolver asks per file. The closure answers `None` when
    // the file belongs to no package (the standard library, a generated
    // source), and the build-wide `features` then apply.
    let package_graph = &package_resolution.graph;
    let per_file = |path: &std::path::Path| -> Option<ParseFeatures> {
        // A synthetic graph declares no semantics (no manifest exists), so the
        // build-wide switches apply - the same rule as before S25.
        if package_graph.is_synthetic() {
            return None;
        }
        let id = package_graph.package_for_path(path)?;
        let semantics = package_graph.get(id).metadata.semantics;
        Some(ParseFeatures {
            partial_moves: semantics.partial_moves,
        })
    };
    let mut pre_discovery: Option<resolve::loader::Discovery> = None;
    // Phase 49 section 7.9 item 3: what an E4904 says about a header whose library is not linked.
    let mut header_notes: Vec<String> = Vec::new();
    if handler.error_count() == 0 {
        if let Some(target) =
            roots::target_owning_root_file(&package_resolution.graph, &build_graph, &root_name)
        {
            let package = build_graph
                .target(target)
                .map(|target| target.package)
                .unwrap_or(package_resolution.graph.root());
            let pre_table = roots::build(
                &package_resolution.graph,
                &build_graph,
                &action_build.graph,
                &session.generations,
            );
            let mut pre_loader = discovery_loader(
                &root_name,
                &pre_table.table,
                &package_resolution.graph,
                &build_graph,
                &action_build.graph,
                target,
            );
            if !opts.keep_native_tests {
                pre_loader = pre_loader.with_text_filter(crate::native_tests::strip_for_build);
            }
            let pre = resolve::loader::discover_with_semantics(
                &mut pre_loader,
                sm,
                src,
                features,
                &per_file,
            );
            let requests = collect_c_imports(&pre, &package_resolution.graph, sm, package);
            if requests.is_empty() {
                pre_discovery = Some(pre);
            } else {
                match build::cimport::CImportOptions::for_target_triple(
                    opts.target_triple.as_deref(),
                ) {
                    Ok(mut options) => {
                        // Phase 49C §7.5/§7.6: declared capabilities and cache
                        // inputs reachable from the CLI. They are folded into
                        // the generator action key, so changing any of them
                        // invalidates a stale generated namespace.
                        options.include_paths =
                            opts.c_include_paths.iter().map(PathBuf::from).collect();
                        options.defines = opts.c_defines.clone();
                        options.std = opts.c_std.clone();
                        options.lang = opts.c_lang.clone();
                        options.sysroot = opts.c_sysroot.clone().map(PathBuf::from);
                        // Phase 49 §7.9: the C libraries the importing target links offer
                        // their include directories and export headers first.
                        options.library_roots =
                            build_graph.linked_header_roots(target, &package_resolution.graph);
                        // CR-build-08: a read-only command generates the module it
                        // needs but must not prune another run's output.
                        options.prune = building;
                        for request in &requests {
                            let exporters =
                                build_graph.unlinked_header_exporters(target, &request.header);
                            if !exporters.is_empty() {
                                header_notes.push(format!(
                                    "header `{}` is exported by the declared librar{} {}, which this target does not link",
                                    request.header,
                                    if exporters.len() == 1 { "y" } else { "ies" },
                                    exporters
                                        .iter()
                                        .map(|name| format!("`{name}`"))
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                ));
                            }
                        }
                        let cache = link::cache::action_dir();
                        let generation = build::cimport::generate_with_cache(
                            &package_resolution.graph,
                            &mut build_graph,
                            &mut action_build.graph,
                            &mut session.generations,
                            target,
                            &requests,
                            &options,
                            Some(&cache),
                        );
                        for diagnostic in generation.diagnostics {
                            handler.emit(diagnostic);
                        }
                    }
                    Err(diagnostic) => handler.emit(diagnostic),
                }
            }
        }
    }
    if handler.error_count() > 0 {
        return;
    }

    let root_build = roots::build(
        &package_resolution.graph,
        &build_graph,
        &action_build.graph,
        &session.generations,
    );
    for diagnostic in root_build.diagnostics {
        handler.emit(diagnostic);
    }
    if handler.error_count() > 0 {
        return;
    }
    if opts.emit_build_graph {
        print!("{}", build_graph.dump(&package_resolution.graph));
        print!("{}", action_build.graph.dump(&package_resolution.graph));
    }
    if opts.emit_namespace_roots {
        print!("{}", root_build.table.dump(&package_resolution.graph));
    }

    // Phase 43: discover the module graph reachable from the root. Discovery
    // loads every referenced file into the `SourceMap`, parses it, and reports
    // module diagnostics. With more than one module we resolve the whole graph
    // (per-module scopes + shared `DefTable`) before whole-program lowering.
    let mut module_graph: Option<resolve::modules::ModuleGraph> = None;
    let mut module_asts: Vec<ast::Crate> = Vec::new();
    let mut multi_module = false;
    // Phase 48 I4: discovery's next free node id and root module index, so the
    // synthetic prelude extension can be appended without node-id collisions.
    let mut discover_next_node = 0u32;
    let mut discover_main = 0usize;
    if handler.error_count() == 0 {
        // Phase 43 rev 7 / Phase 44 §18: discovery consumes the finalized
        // namespace-root table of the target owning this root file. Its visible
        // roots (excluding the synthetic `std`) become `(first segment,
        // source directory)` aliases; an import whose first segment is not a
        // declared root keeps the unchanged root-file-relative search, so
        // no-manifest and single-file programs are unaffected.
        if let Some(pre) = pre_discovery.take() {
            // No integrated C import was generated, so the source-only pre-scan
            // already parsed exactly this module graph with exactly the roots
            // that survive generation: reuse it instead of a second parse.
            emit_discovery_diagnostics(handler, pre.diagnostics);
            multi_module = pre.needs_modules;
            discover_next_node = pre.next_node;
            discover_main = pre.graph.main().0 as usize;
            module_asts = pre.asts;
            module_graph = Some(pre.graph);
        } else {
            let loader = if let Some(target) =
                roots::target_owning_root_file(&package_resolution.graph, &build_graph, &root_name)
            {
                discovery_loader(
                    &root_name,
                    &root_build.table,
                    &package_resolution.graph,
                    &build_graph,
                    &action_build.graph,
                    target,
                )
            } else {
                FsModuleLoader::from_root_file(&root_name)
            };
            let mut loader = loader;
            if !opts.keep_native_tests {
                loader = loader.with_text_filter(crate::native_tests::strip_for_build);
            }
            let discovery =
                resolve::loader::discover_with_semantics(&mut loader, sm, src, features, &per_file);
            emit_discovery_diagnostics(handler, discovery.diagnostics);
            multi_module = discovery.needs_modules;
            // Phase 48 I4: the synthetic prelude extension is appended to the
            // root module's items below (it must exist before resolution). Node
            // ids must not collide with any discovered module's, so carry
            // discovery's next free id forward.
            discover_next_node = discovery.next_node;
            discover_main = discovery.graph.main().0 as usize;
            module_asts = discovery.asts;
            module_graph = Some(discovery.graph);
        }
    }
    if handler.error_count() > 0 {
        return;
    }

    // Phase 50 I1 (50-R1): reject forbidden `core`/`alloc`/`std` layer
    // dependencies (E5001) over the discovered module graph, before resolution
    // and codegen. The layer assignment is package-aware (§2.1): a package named
    // `core`/`alloc`/`std` labels all its modules, otherwise the reserved module
    // root decides. The check is transitive, so a reverse edge hidden behind an
    // unlabelled intermediary does not legalize it (Phase 50 §2.2).
    let layer_assignment = module_graph.as_ref().map(|graph| {
        let package_layer = package_layer_table(sm, graph, &package_resolution.graph);
        resolve::layers::module_layers(graph, &package_layer)
    });
    check_layer_graph(module_graph.as_ref(), layer_assignment.as_deref(), handler);
    if handler.error_count() > 0 {
        return;
    }
    // Phase 50 I1 (50-R1) §2.3: a `core`/`alloc` module that declares an
    // `extern(C)` binding or an integrated C import requires libc/OS outside its
    // layer's capability closure (**E5002**). `extern(native)` is TypedNative's
    // own ABI, not a platform dependency, so it is not flagged.
    if let (Some(graph), Some(layers)) = (module_graph.as_ref(), layer_assignment.as_deref()) {
        resolve::stdlib::check_capability_closure(graph, &module_asts, layers, handler);
    }
    if handler.error_count() > 0 {
        return;
    }
    // Phase 50 I1 (50-R1) §2.6: a `std` module or API unavailable on the
    // selected target is **E5005**, never a hidden `core` fallback. `core`
    // atomic-capability absence is Phase 47's **E4714** (reused, not redefined
    // here); this increment has no atomic capability model to consult.
    if let (Some(graph), Some(layers)) = (module_graph.as_ref(), layer_assignment.as_deref()) {
        resolve::stdlib::check_target_availability(
            graph,
            layers,
            opts.target_triple.as_deref(),
            handler,
        );
    }
    if handler.error_count() > 0 {
        return;
    }

    // Phase 34 §5.4 P34.5.10: the native width is resolved per target, so the
    // CPU, the triple, and the requested `--target-feature` entries all feed
    // `native_simd_lanes` (A34-09: `+avx2` used to be ignored). The item-level
    // expansion (phase 55 §2.2) evaluates predicates, so it needs it too.
    let lanes = link::native_simd_lanes(&target.cpu, &target.triple, &target.features) as i64;

    let (ast, flat_ast, resolved) = if multi_module {
        let mut asts: Vec<ast::Crate> = module_asts;
        // Phase 48 I4: make the standard-library `Result.map_error` extension
        // available to every module by appending it to the root module's items
        // before module resolution.
        if let Some(root) = asts.get_mut(discover_main) {
            discover_next_node = resolve::inject_prelude_extension(root, sm, discover_next_node);
        }
        // Phase 55 §2.2 (I2): `for type` at item position is a syntactic
        // repetition of ordinary declarations, so it expands before any
        // resolution and every module draws its fresh node ids from the one
        // compilation-wide counter (`when` needs type facts and is expanded
        // below, after the probe).
        {
            let mut diagnostics = Vec::new();
            for krate in asts.iter_mut() {
                diagnostics.extend(ty::expand_item_for_types(krate, &mut discover_next_node));
            }
            if !diagnostics.is_empty() {
                for diagnostic in diagnostics {
                    handler.emit(diagnostic);
                }
                return;
            }
        }
        let mut result = {
            let graph = module_graph.as_ref().unwrap();
            let packages = pkg::graph::PackageIndex::from_graph(&package_resolution.graph);
            let packages = resolve::modules::module_packages(sm, graph, &packages);
            if asts
                .iter()
                .any(|krate| has_item_blocks(krate) || has_derived_item_for_type(krate))
            {
                // Phase 55 §2.2 (I2): an item-level `when` is decided from the
                // declarations written outside the blocks. The facts come from a
                // resolution of a clone (discarded); the expansion rewrites each
                // module, and the call below is the only one the program sees.
                let mut probe_asts = asts.clone();
                let probe = resolve::resolve_modules_in_configured(
                    graph,
                    &mut probe_asts,
                    &packages,
                    opts.target_triple.as_deref(),
                );
                let mut diagnostics = Vec::new();
                for krate in asts.iter_mut() {
                    diagnostics.extend(ty::expand_item_blocks(
                        krate,
                        &probe.defs,
                        &probe.res,
                        opts.deny_unknown_attrs,
                        lanes,
                        opts.target_triple.as_deref(),
                    ));
                }
                for krate in asts.iter_mut() {
                    diagnostics.extend(ty::expand_item_type_domains(
                        krate,
                        &probe.defs,
                        &probe.res,
                        opts.deny_unknown_attrs,
                        lanes,
                        opts.target_triple.as_deref(),
                        &mut discover_next_node,
                    ));
                }
                if !diagnostics.is_empty() {
                    for diagnostic in diagnostics {
                        handler.emit(diagnostic);
                    }
                    return;
                }
            }
            resolve::resolve_modules_in_configured(
                graph,
                &mut asts,
                &packages,
                opts.target_triple.as_deref(),
            )
        };
        for diagnostic in std::mem::take(&mut result.errors) {
            handler.emit(diagnostic);
        }
        if handler.error_count() > 0 {
            return;
        }
        // Record each module's owned, exported declarations (algorithm step 2).
        if let Some(graph) = module_graph.as_mut() {
            // S22: the resolver's map is the complete one (owned declarations
            // plus re-exports); the source-filtered rebuild stays as the
            // fallback for a path that has no per-module table.
            let exports: Vec<(resolve::modules::ModuleId, resolve::modules::ExportMap)> = graph
                .modules
                .iter()
                .map(|module| {
                    let map = result
                        .module_exports
                        .get(module.id.0 as usize)
                        .cloned()
                        .unwrap_or_else(|| {
                            resolve::modules::ExportMap::from_exported(
                                &result.defs,
                                &result.res,
                                module.source,
                            )
                        });
                    (module.id, map)
                })
                .collect();
            for (id, map) in exports {
                graph.set_exports(id, map);
            }
        }
        // Whole-program lowering (Phase 43 §4): concatenate every module's
        // items into one crate. Node ids are globally unique, so the shared
        // `Resolution`/`DefTable` maps stay valid.
        let mut merged = ast::Crate { items: Vec::new() };
        for mut krate in asts {
            merged.items.append(&mut krate.items);
        }
        let mut flat = merged.clone();
        flat.flatten_exports();
        (merged, flat, result)
    } else {
        let start = parsed.next_node;
        let mut ast = parsed.ast;
        // Phase 48 I4: inject the standard-library `Result.map_error` extension
        // before resolution (single-module path). It returns the next free node
        // id, which the item-level `for type` expansion takes its ids from.
        let mut next_node = resolve::inject_prelude_extension(&mut ast, sm, start);
        // Phase 55 §2.2 (I2): `for type` is a syntactic repetition, so it runs
        // before any resolution.
        let for_type_errors = ty::expand_item_for_types(&mut ast, &mut next_node);
        for diagnostic in for_type_errors {
            handler.emit(diagnostic);
        }
        let mut resolved: Option<ResolveResult> = None;
        if handler.error_count() == 0 {
            let mut result = resolve::resolve_configured(&ast, src, opts.target_triple.as_deref());
            if has_item_blocks(&ast) || has_derived_item_for_type(&ast) {
                // Phase 55 §2.2 (I2): decide the blocks from the written
                // declarations, splice the selected arms, then resolve again so the
                // contributed declarations are ordinary items. The first resolution
                // only supplies the facts: it reports the names the blocks have not
                // contributed yet, so its diagnostics are dropped and the second
                // resolution is the one the program sees.
                let diagnostics = ty::expand_item_blocks(
                    &mut ast,
                    &result.defs,
                    &result.res,
                    opts.deny_unknown_attrs,
                    lanes,
                    opts.target_triple.as_deref(),
                );
                if !diagnostics.is_empty() {
                    for diagnostic in diagnostics {
                        handler.emit(diagnostic);
                    }
                    return;
                }
                // Phase 55 L9: a type-derived item-level `for type` needs the
                // checked types, so it expands here too.
                let diagnostics = ty::expand_item_type_domains(
                    &mut ast,
                    &result.defs,
                    &result.res,
                    opts.deny_unknown_attrs,
                    lanes,
                    opts.target_triple.as_deref(),
                    &mut next_node,
                );
                if !diagnostics.is_empty() {
                    for diagnostic in diagnostics {
                        handler.emit(diagnostic);
                    }
                    return;
                }
                result = resolve::resolve_configured(&ast, src, opts.target_triple.as_deref());
            }
            for diagnostic in std::mem::take(&mut result.errors) {
                handler.emit(diagnostic);
            }
            resolved = Some(result);
        }
        if handler.error_count() > 0 {
            return;
        }
        let result = resolved.unwrap();
        if let Some(graph) = module_graph.as_mut() {
            let exports = resolve::modules::ExportMap::from_resolution(&result.defs, &result.res);
            graph.set_exports(graph.main(), exports);
        }
        let mut flat = ast.clone();
        flat.flatten_exports();
        (ast, flat, result)
    };
    let resolution = &resolved;

    // A02-08: the resolution map had no observable surface. `--emit-resolution`
    // prints it (modules with imports and owned exports, then the definition
    // table) in a sorted, stable form: the artifact every later stage stands on
    // becomes reviewable instead of only inferable from downstream effects.
    if opts.emit_resolution {
        let single_exports;
        let mut rows: Vec<resolve::dump::ModuleRow<'_>> = Vec::new();
        if let Some(graph) = module_graph.as_ref() {
            for module in &graph.modules {
                rows.push(resolve::dump::ModuleRow {
                    path: module.path.to_string(),
                    source: module.source,
                    imports: &module.imports,
                    exports: &module.exports,
                });
            }
        } else {
            single_exports =
                resolve::modules::ExportMap::from_exported(&resolution.defs, &resolution.res, src);
            let path = sm
                .try_file(src)
                .map(|file| file.name().to_string())
                .unwrap_or_else(|| "<root>".to_string());
            rows.push(resolve::dump::ModuleRow {
                path,
                source: src,
                imports: &[],
                exports: &single_exports,
            });
        }
        print!(
            "{}",
            resolve::dump::resolution(sm, &resolution.defs, &resolution.res, &rows)
        );
    }

    // Phase 50 I1 (50-R1) §2.5: the prelude is the fixed set
    // (`Result`/`Ordering`/`Iterator`) plus the single `Result.map_error`
    // exemption. Reject any other extension active in every module (**E5004**),
    // so the prelude can never silently activate an extension pack; and verify
    // no seeded prelude name lies beyond the fixed set (condition (b)).
    resolve::prelude::check_seeded_prelude(resolve::PRELUDE_TYPES, handler);
    // The value-namespace counterpart (CR-resolve-04): a seeded builtin value
    // must be registered, so adding one is an explicit act (E5004).
    resolve::prelude::check_seeded_builtin_values(resolve::PRELUDE_BUILTIN_VALUES, handler);
    resolve::prelude::check_prelude_extensions(&resolution.defs, &resolution.res, handler);
    resolve::prelude::check_library_prelude(&resolution.defs, &resolution.res, handler);
    if handler.error_count() > 0 {
        return;
    }

    // Phase 40 `tn lint trusted`: report the trusted-code surface and exit.
    if opts.command == Command::Lint {
        match opts.lint.as_deref() {
            Some("trusted") => {
                let trusted = &resolution.res.trusted;
                print_trusted(&resolution.defs, trusted);
                println!("{} trusted declaration(s)", trusted.len());
            }
            // Phase 51 P51.2.1.u4 (A51-07): reported after the type check below.
            Some("context") => {}
            Some(other) => {
                // An invocation-level diagnostic: there is no source location to
                // anchor it at, and without the marker it trips
                // `Handler::emit`'s invariant and surfaces as an E9000 ICE
                // (A40-08).
                handler.emit(
                    diag::Diagnostic::error("E4015", format!("unknown lint `{other}`")).unlocated(),
                );
            }
            None => {
                handler.emit(
                    diag::Diagnostic::error(
                        "E4015",
                        "`lint` requires a lint name (`trusted` or `context`)",
                    )
                    .unlocated(),
                );
            }
        }
        if opts.lint.as_deref() != Some("context") {
            return;
        }
    }

    let mut checked = ty::check_configured(
        &flat_ast,
        &resolution.defs,
        &resolution.res,
        opts.deny_unknown_attrs,
        lanes,
        opts.target_triple.as_deref(),
    );
    for diagnostic in std::mem::take(&mut checked.errors) {
        handler.emit(diagnostic);
    }
    if handler.error_count() > 0 {
        return;
    }

    // Phase 44 §24: the program's `@global_allocator` declaration. The check
    // needs the root package name and the conformance tables, so it runs after
    // the checker; a valid declaration is recorded for codegen, which emits the
    // two accessors `DefaultAllocator` forwards through.
    let global_allocator = crate::global_allocator::validate(
        crate::global_allocator::Inputs {
            items: &flat_ast.items,
            defs: &resolution.defs,
            res: &resolution.res,
            tables: &checked.tables,
            cx: &checked.cx,
            instances: &checked.struct_instances,
            sm,
            root_package: &root_package_name,
            no_gc: no_gc_mode,
        },
        handler,
    );
    if handler.error_count() > 0 {
        return;
    }
    checked.tables.global_allocator = global_allocator;

    // Phase 44 §26 / Phase 51 §2.21 item 3: a literal `open_scope` name the target does not
    // declare is E4441 when the program is built.
    if building || opts.command == Command::Check {
        let names: Vec<String> = if target.scopes.is_empty() {
            vec!["project".to_string()]
        } else {
            target.scopes.iter().map(|(name, _)| name.clone()).collect()
        };
        analysis::scope_names::validate(
            &flat_ast.items,
            &resolution.defs,
            &checked,
            sm,
            &names,
            handler,
        );
        if handler.error_count() > 0 {
            return;
        }
    }

    // Phase 51 P51.2.1.u4 (A51-07): `tn lint context` reports exported parameters of the
    // bootstrap `ProcessContext` type and ends the run. Shared with the analysis path.
    if opts.command == Command::Lint {
        crate::lint::report_context_uses(handler, &flat_ast.items, &resolution.res, &checked);
        return;
    }

    // Phase 22 §5.6 / rev 14 (A22-07): the entry point is concrete. A `main`
    // that declares a generic parameter has no single instance to run, so it
    // is E2206 in check and build alike (unlike E5101, which is build-only).
    // Like E5101 below, only the first `main` in emission order is the entry.
    if let Some(decl) = flat_ast.items.iter().find_map(|item| match item {
        ast::Item::Fn(decl) if decl.name.as_ref() == "main" => Some(decl),
        _ => None,
    }) {
        if let Some(param) = decl.generics.first() {
            handler.emit(
                diag::Diagnostic::error(
                    "E2206",
                    format!(
                        "the entry point `main` must not be generic: it declares `{}`",
                        param.name
                    ),
                )
                .with_primary(decl.span, "generic entry point"),
            );
            return;
        }
    }

    // Phase 51 51A (Design §3.1): the entry point is the bootstrap boundary. A
    // *built* program's `main` takes no parameters or exactly one of the
    // recognized `std.context.ProcessContext` — the value the runtime hands it —
    // and `EntryContext::None` is the only other shape codegen can call. A
    // check-only run skips the rule, because nothing executes its `main` and a
    // fixture may declare parameters for its own purposes.
    //
    // Only the entry `main` is validated: codegen selects the first `main` in
    // emission order (`mir::Mir::entry_body`), which is the root module's `main`
    // because module 0 is discovered first and `flat_ast` preserves module/item
    // order. A `main` declared by an imported module — or a helper that happens
    // to be named `main` — is never the entry when an earlier one exists, so its
    // signature is not the bootstrap boundary.
    if building && !validate_entry(&flat_ast, &checked, &resolution.res, building, handler) {
        return;
    }

    // Phase 48 I2 §5.6: an extension method is active only in modules that
    // declare it or explicitly import it (the Phase 43 containing-module rule
    // is superseded). Qualified calls (`Name.method(receiver, …)`) select a
    // named extension directly and are exempt from activation.
    if multi_module {
        if let Some(graph) = module_graph.as_ref() {
            let uses = checked
                .method_calls
                .iter()
                .filter(|(node, _)| !checked.qualified_extension_calls.contains(node))
                .map(|(node, mdef)| (*node, *mdef))
                .chain(
                    checked
                        .for_protocols
                        .iter()
                        .map(|(node, proto)| (*node, proto.next)),
                )
                .chain(
                    checked
                        .for_mut_protocols
                        .iter()
                        .map(|(node, proto)| (*node, proto.next)),
                )
                .chain(
                    checked
                        .for_index_protocols
                        .iter()
                        .map(|(node, (mdef, _))| (*node, *mdef)),
                )
                .collect::<Vec<_>>();
            resolve::modules::check_extension_visibility(
                graph,
                &resolution.defs,
                &resolution.res,
                &uses,
                &checked.method_use_spans,
                handler,
            );
        }
        if handler.error_count() > 0 {
            return;
        }
    }

    // Phase 40 trusted tooling: report / deny / budget.
    let trusted = &resolution.res.trusted;
    if opts.trusted_report {
        print_trusted(&resolution.defs, trusted);
    }
    resolve::check_trusted(
        opts.deny_trusted,
        opts.trusted_budget,
        &resolution.defs,
        trusted,
        handler,
    );
    if handler.error_count() > 0 {
        return;
    }

    if opts.emit_ast {
        print!("{}", pretty::print_crate(&ast));
    }

    // HIR is built, then lowered to MIR. MIR is the primary analysis IR.
    // A04-06 / phase-04 §4: lowering has an error channel. A non-empty one means
    // the checker accepted a shape the lowerer cannot represent, so the compiler
    // reports E9000 instead of letting an `Expr::Error` placeholder flow into
    // analyses and codegen.
    let lowered = hir::lower(&flat_ast, &checked, &resolution.defs, &resolution.res);
    for diagnostic in &lowered.errors {
        handler.emit(diagnostic.clone());
    }
    if handler.error_count() > 0 {
        return;
    }
    let hir = lowered.hir;
    // Region escape validation (Phase 21).
    for diagnostic in hir::escape::check_regions(&hir, &checked) {
        handler.emit(diagnostic);
    }
    // Phase 47 §6.4/§7: a captured/outlined concurrency body must satisfy the
    // derived thread properties (`ThreadTransferable`/`ThreadShareable`, E4702/E4703).
    for diagnostic in hir::thread_capture::check(&hir, &checked) {
        handler.emit(diagnostic);
    }
    // Phase 40 P40.4.10: a by-value closure capture of a live `@fixed_address`
    // value moves it into the closure environment, so it is E4010 like every
    // other consuming form.
    for diagnostic in hir::fixed_address::check(&hir) {
        handler.emit(diagnostic);
    }
    if handler.error_count() > 0 {
        return;
    }
    if opts.emit_hir {
        print!("{}", hir::dump(&hir));
    }

    let instances = checked
        .instances
        .iter()
        .map(|(def, args)| (*def, args.clone()))
        .collect::<Vec<_>>();
    // `mir::lower` completes the aggregate-instantiation registry (Phase 50
    // I5), so the tables and the registry are borrowed mutably; `methods` is
    // cloned for the same reason `instances` is.
    let methods = checked.tables.methods.clone();
    let mut mir = mir::lower(
        &hir,
        &mut checked.cx,
        &instances,
        &methods,
        &mut checked.tables,
        &mut checked.struct_instances,
        &resolution.defs,
        opts.partial_moves,
    );
    for diagnostic in std::mem::take(&mut mir.errors) {
        handler.emit(diagnostic);
    }
    if handler.error_count() > 0 {
        return;
    }

    // Semantic analyses over MIR: ownership, liveness, access. Liveness and
    // escape flow through the demand-driven `Db` at the current revision
    // (computed on first request, cached within the revision).
    // P16.5.2b: drop the replaced-value reads of stores into moved places first.
    analyses::mir_guard::checked(&mut mir.mir, "strip_moved_replacements", |m| {
        analyses::mir_drops::strip_moved_replacements(m)
    });
    // Phase 45 rev 16: a whole-global store over a moved-out or uninitialized global drops nothing.
    analyses::mir_guard::checked(&mut mir.mir, "strip_dead_global_replacements", |m| {
        analyses::lifecycle::strip_dead_global_replacements(m, &checked.tables, &resolution.defs)
    });
    let ownership = analyses::mir_ownership::check_ownership(&mir.mir, &checked, &resolution.defs);
    for diagnostic in ownership {
        handler.emit(diagnostic);
    }
    // G04 (Phase 23 rev 2): effect summaries feed access checking. Escape is
    // demand-computed here (cached in the Db for storage analysis below) and
    // the owned effect map is built per revision.
    let effects = {
        let escape = session.db.escape(&mir.mir);
        let extern_globals: std::collections::BTreeSet<resolve::DefId> =
            checked.tables.extern_globals.keys().copied().collect();
        analyses::alias::compute_effect_map(
            &mir.mir,
            escape,
            &extern_globals,
            &checked.cx,
            &checked.tables,
        )
    };
    // A23-04: the effect summaries the alias analysis computes feed every access,
    // storage and parallel verdict; `--emit-alias` prints them in a sorted, stable
    // form so a change in what the analysis infers is reviewable on its own.
    if opts.emit_alias {
        print!("{}", analyses::dump::effects(&effects, &resolution.defs));
    }
    let parallel_exempt: Vec<resolve::DefId> = resolution
        .res
        .parallel_record
        .into_iter()
        .chain(resolution.res.parallel_record_node)
        .chain(resolution.res.parallel_step)
        .collect();
    // Phase 47 increment D.2: a `parallel for` iteration must not write a place
    // carried across iterations, which has no defined parallel meaning (E4701).
    // The frozen remedies are reduce, `Atomic<T>`, `Shared<T>`, or disjoint
    // partitioning; a disjoint element store and a read-only body stay accepted.
    {
        // CR-analyses-11: through the revision-stamped `Db`, so the three
        // whole-program liveness consumers share one computation.
        let closure_borrows = analyses::queries::closure_borrows_env(&mir.mir);
        let liveness = session.db.liveness_all(&mir.mir);
        for body in &mir.mir.bodies {
            let Some(live) = liveness.functions.get(&body.key) else {
                continue;
            };
            for conflict in analyses::mir_parallel::iteration_conflicts(
                body,
                live,
                &effects,
                &resolution.defs,
                &parallel_exempt,
                &closure_borrows,
            ) {
                handler.emit(
                    diag::Diagnostic::error(
                        "E4701",
                        format!(
                            "a `parallel for` iteration writes {} carried across iterations",
                            conflict.place
                        ),
                    )
                    .with_primary(conflict.span, "this write conflicts with another iteration")
                    .with_note(diag::Diagnostic::note(
                        "use a reduction, `Atomic<T>`, `Shared<T>`, or a disjoint per-iteration place",
                    )),
                );
            }
        }
    }

    // Pooled `parallel for` bodies are outlined closures: their captured writes are checked
    // here by the same rule (Phase 54 rev 10, condition 6).
    for (code, conflict) in analyses::mir_parallel::pooled_capture_conflicts_with_codes(
        &mir.mir,
        &checked.cx,
        &resolution.defs,
        &parallel_exempt,
    ) {
        let message = if code == "E4701" {
            format!(
                "a `parallel for` iteration writes {} carried across iterations",
                conflict.place
            )
        } else {
            format!(
                "a `parallel for` body writes {}, which a captured view of it is live across",
                conflict.place
            )
        };
        handler.emit(
            diag::Diagnostic::error(code, message)
                .with_primary(
                    conflict.span,
                    "this conflicts with another iteration or a live view",
                )
                .with_note(diag::Diagnostic::note(
                    "use a reduction, `Atomic<T>`, `Shared<T>`, or a disjoint per-iteration place",
                )),
        );
    }

    {
        let liveness = session.db.liveness_all(&mir.mir);
        for diagnostic in analyses::mir_access::check_access(
            &mir.mir,
            liveness,
            &effects,
            &checked.cx,
            &checked.tables.class_base,
            &checked.tables,
            &checked.struct_instances,
            &resolution.defs,
        ) {
            handler.emit(diagnostic);
        }
    }
    // Phase 45 increments 4/11: definite initialization — a read of storage
    // that is not definitely initialized on every reaching path is E4505,
    // and `NeedsDrop` program storage left `live` at normal program exit is
    // E4508.
    for diagnostic in analyses::mir_init::check(
        &mir.mir,
        &checked.tables,
        &resolution.defs,
        &checked.cx,
        &checked.struct_instances,
    ) {
        handler.emit(diagnostic);
    }
    let owner_receipt = if handler.error_count() == 0
        && experimental_mode(
            opts,
            "TN_EXPERIMENTAL_OWNER_SLOTS",
            !checked.tables.experimental_owner_return_slots.is_empty(),
        ) != 0
    {
        analyses::mir_storage::construction::receipt::Receipt::capture(
            &mir.mir,
            &checked,
            &resolution.defs,
            sm,
        )
    } else {
        None
    };
    // Escape and storage analysis (storage drives `--explain-memory`).
    let escape = session.db.escape(&mir.mir);
    let storage = analyses::mir_storage::analyze_with_sources(
        &mir.mir,
        escape,
        &checked,
        &resolution.defs,
        sm,
    );
    // Phase 17 E1701: an escaping closure must not hold a by-reference
    // (frame-address) capture. The verifier uses Phase 14's MIR escape
    // classification, independently of the HIR capture-kind decision.
    for diagnostic in analyses::mir_verify::verify_escaping_closure_captures(&mir.mir, escape) {
        handler.emit(diagnostic);
    }
    if opts.explain_memory {
        print!(
            "{}",
            analyses::report::explain_storage(&storage, &checked, &resolution.defs)
        );
    }
    // Phase 19/20: explain implicit GC fallback, or reject it in strict mode.
    // S25: `strict_memory` is a package declaration; the command-line flag stays
    // a build-wide override. A source that belongs to no package (the standard
    // library) keeps the default: the perf note, never a rejection.
    let strict_memory_for = |src: span::SourceId| -> bool {
        if opts.strict_memory {
            return true;
        }
        let Some(file) = sm.try_file(src) else {
            return false;
        };
        let path = std::path::Path::new(file.name());
        package_resolution
            .graph
            .package_for_path(path)
            .map(|id| {
                package_resolution
                    .graph
                    .get(id)
                    .metadata
                    .semantics
                    .strict_memory
            })
            .unwrap_or(false)
    };
    // Phase 20 §13 item 1: the mode is per source file, judged by the package
    // that owns it; `--no-gc` is the build-wide override. A source that belongs
    // to no package (the standard library) is not diagnosed in itself.
    let no_gc_for = |src: span::SourceId| -> bool {
        let Some(file) = sm.try_file(src) else {
            return false;
        };
        // The standard library is not diagnosed in itself (Phase 20 §13 item 1):
        // its allocations are diagnosed at the user call that instantiates them.
        if file.name().starts_with("<stdlib:") {
            return false;
        }
        if opts.no_gc {
            return true;
        }
        // Phase 20 rev 8: when the root package selects the mode (or `--no-gc`
        // is given), the runtime variant is collector-free for the whole build,
        // so every source is compiled under the mode: a dependency cannot opt
        // out of the runtime it links. A dependency that declares `no_gc` under
        // a collecting root is still diagnosed in its own sources below.
        if no_gc_mode {
            return true;
        }
        let path = std::path::Path::new(file.name());
        package_resolution
            .graph
            .package_for_path(path)
            .map(|id| package_resolution.graph.get(id).metadata.semantics.no_gc)
            .unwrap_or(false)
    };
    analyses::report::emit_storage_policy(&storage, &strict_memory_for, &no_gc_for, handler);
    // Phase 15 §5.3: a managed object that would reference shorter-lived
    // frame storage is rejected with E1501 (promotion/copy are Phase 19).
    for diagnostic in analyses::mir_storage_boundary::check_boundary(&mir.mir, &storage, &checked) {
        handler.emit(diagnostic);
    }
    if handler.error_count() > 0 {
        return;
    }

    // Phase 16: insert deterministic drops for owned heap values. `elaborate`
    // mutates the MIR, so the pre-mutation liveness borrow ends before the
    // revision bump; afterwards liveness is re-queried at the new revision,
    // so the `Db` can never hand out the stale pre-`elaborate` result again
    // (this closes the stale-`liveness`-after-`elaborate` hazard).
    {
        let liveness = session.db.liveness_all(&mir.mir);
        analyses::mir_guard::checked(&mut mir.mir, "elaborate", |m| {
            analyses::mir_drops::elaborate(m, liveness, &checked, &resolution.defs)
        });
    }
    // Phase 54 rev 9, condition 7 (b): a view that outlives its owner's scope end, where the
    // scope end is the lowering's `ScopeEnd` marker (not a drop obligation).
    {
        let liveness = session.db.liveness_all(&mir.mir);
        for diagnostic in analyses::mir_access::check_scope_escapes(
            &mir.mir,
            liveness,
            &checked.cx,
            &checked.tables,
            &checked.struct_instances,
        ) {
            handler.emit(diagnostic);
        }
    }
    // Phase 03 §5.10 and Phase 50 §2.6: `string.clone` allocates, and a freestanding target
    // has no allocator, so a use of it is E5005 (the rule a hosted `std` module follows).
    if resolve::stdlib::TargetEnv::of_triple(opts.target_triple.as_deref())
        == resolve::stdlib::TargetEnv::Freestanding
    {
        let allocates = mir.mir.bodies.iter().any(|body| {
            body.blocks.iter().any(|block| {
                block
                    .stmts
                    .iter()
                    .any(|stmt| matches!(stmt, mir::Stmt::Assign(_, mir::Rvalue::StringClone(_))))
            })
        });
        if allocates {
            handler.emit(diag::Diagnostic::error(
                "E5005",
                "`string.clone` allocates, and the selected freestanding target has no allocator (Phase 50 §2.6)",
            ));
        }
    }
    // The passes above touch `mir.mir` when they rewrite it, so the `Db` keys on that
    // generation and no manual `advance` is needed here.
    let _ = session.db.liveness_all(&mir.mir);
    for diagnostic in analyses::mir_drops::verify(&mir.mir, &checked, &resolution.defs) {
        handler.emit(diagnostic);
    }
    // Phase 47 rev 68 (H4): the node lifecycle of every `parallel` region (E4716).
    for diagnostic in analyses::mir_parallel::verify_regions(&mir.mir, &parallel_exempt) {
        handler.emit(diagnostic);
    }
    // Phase 47 rev 71: every use of a value another node defined is ordered after it (E4716).
    let liveness = session.db.liveness_all(&mir.mir);
    for diagnostic in
        analyses::mir_parallel::verify_edge_completeness(&mir.mir, liveness, &effects, &checked)
    {
        handler.emit(diagnostic);
    }

    // Structural MIR verifier gate before codegen.
    for body in &mir.mir.bodies {
        for diagnostic in mir::verify_with_context(body, &checked.cx, &checked.tables) {
            handler.emit(diagnostic);
        }
    }
    if handler.error_count() > 0 {
        return;
    }

    // Phase 15 §5.4 (A15-02): the storage decisions are written into MIR for
    // the backends to consume (`ResolveStorage`/`Alloc`). The analyses above
    // ran on the decision-free MIR, so the revision is bumped afterwards: a
    // later query (`--explain-parallel` asks for liveness below) must not read
    // a cache entry computed before these statements existed (CR-analyses-11).
    analyses::mir_guard::checked(&mut mir.mir, "mir_storage::apply", |m| {
        analyses::mir_storage::apply(m, &storage)
    });

    // Phase 20 §13 item 4 (rev 9): level 1 accepts a fresh-buffer temporary that
    // is consumed in its own statement and rejects every transfer of the handle
    // (E2005); `Heap + Owned`, including the frame-bound promotion, is legal
    // because its owner releases the block. The check runs over the lowered MIR
    // (after storage decisions and monomorphization), so it follows what the
    // program does; it also inserts the statement-end release.
    for diagnostic in analyses::mir_guard::checked(&mut mir.mir, "mir_no_gc::check", |m| {
        analyses::mir_no_gc::check(
            m,
            &resolution.defs,
            &checked.cx,
            &checked.tables,
            sm,
            &no_gc_for,
        )
    }) {
        handler.emit(diagnostic);
    }
    if handler.error_count() > 0 {
        return;
    }

    if opts.emit_mir {
        print!("{}", mir::dump(&mir.mir, &checked.cx, &resolution.defs));
    }

    if opts.emit_loops {
        print_loops(&mir.mir, &checked, opts);
    }

    // Phase 47 increment J (design §55): the static DAG of every `parallel` region, read
    // from the same analysis the region rules use. The design's example names a region by
    // its source location and a node by a source-level label; MIR keeps a region's form
    // and its §5 request but no span, and a node is its canonical id plus the places it
    // owns. So a region is reported by its function and index and a node as `N<k>` — the
    // recorded v1 rendering assumption; span plumbing and source labels are later tooling.
    if opts.explain_parallel {
        let liveness = session.db.liveness_all(&mir.mir);
        print_parallel_regions(&mir.mir, liveness, &effects, &resolution.defs, &checked);
    }

    // Phase 49A §5.3/§5.4: an `extern(native)` import makes this compilation a
    // consumer whose `NativeAbiKey` must match each referenced provider
    // artifact's recorded metadata. This is a hard rejection checked at
    // link/compatibility time, before execution: absent metadata is E4913, a
    // field mismatch E4914. A program with no `extern(native)` import has no
    // native key requirement.
    //
    // SPEC-GAP: phase-49 §5.4 — `check_links` visits only artifacts marked as
    // referenced `extern(native)` providers. This compiler produces one
    // artifact per build and has no provider-reference resolution or separately
    // compiled provider artifact yet, so `native_provider_ids()` is empty and
    // the check is wired but not yet exercisable end-to-end (it is unit-tested
    // via `build::buildgraph`). A future provider importer marks the referenced
    // artifacts; no E4913/E4914 is fabricated here.
    let uses_native_import = checked
        .tables
        .extern_fns
        .values()
        .any(|f| f.abi == ast::ExternAbi::Native && f.is_import)
        || checked
            .tables
            .extern_globals
            .values()
            .any(|g| g.abi == ast::ExternAbi::Native);
    if uses_native_import {
        if let Some(consumer) = &native_abi_key {
            for diagnostic in build::native::check_links(&build_graph, consumer) {
                handler.emit(diagnostic);
            }
        }
    }
    if handler.error_count() > 0 {
        return;
    }

    // Phase 49 §2.9/§9: every required `extern(ABI)` import (function or
    // foreign global) must be defined by a linked artifact; a missing one is
    // **E4904** at link. Collect the linker symbols with their declaration
    // spans so the link-failure path can name the unresolved symbol rather than
    // emitting a raw backend link error.
    let import_symbols: Vec<(String, span::Span)> = import_symbols(&checked, &resolution.defs);

    // Phase 53 I4a (section 2.17): the manifest is built from the checked
    // tables, so it needs no backend. Shared with the analysis-driven paths.
    if !emit_abi_manifest(
        handler,
        opts,
        package_output.as_deref(),
        building,
        abi_baseline.as_deref(),
        &checked,
        &resolution.defs,
    ) {
        return;
    }

    let want_c = opts.emit_c || (opts.backend == Backend::C && building);
    let want_llvm = opts.emit_llvm || (opts.backend == Backend::Llvm && building);

    // Phase 18 §13 / ENG-5.3: the collector-free runtime variant is LLVM-only.
    // The frozen C backend still emits the collecting runtime and its `main`
    // calls `tn_gc_init`, so a no-GC build would silently keep the collector.
    if no_gc_mode && want_c {
        handler.emit(
            diag::Diagnostic::error(
                "E9003",
                "the no-GC mode requires the LLVM backend; the C backend is frozen and \
                 emits the collecting runtime",
            )
            .unlocated(),
        );
        return;
    }
    // Phase 44 §24: the facade's forwarding accessors are emitted by the LLVM
    // backend; the frozen C backend has no implementation of them.
    if checked.tables.global_allocator.is_some() && want_c {
        handler.emit(
            diag::Diagnostic::error(
                "E9003",
                "a `@global_allocator` requires the LLVM backend; the C backend is frozen \
                 and does not emit the forwarding accessors",
            )
            .unlocated(),
        );
        return;
    }

    // Phase 51 section 2.24: the net fragment is linked by the LLVM path only; the frozen C backend
    // refuses a program that names `std.net` instead of failing at link.
    if want_c && !want_llvm && program_names_net(sm) {
        handler.emit(
            diag::Diagnostic::error(
                "E9003",
                "`std.net` requires the LLVM backend; the C backend is frozen and has no net fragment",
            )
            .unlocated(),
        );
        return;
    }

    // Only run codegen when requested.
    if !want_c && !want_llvm {
        return;
    }

    // Incremental v1: fingerprint every loaded source (root plus discovered
    // modules), then probe the per-body codegen cache. Each key carries the
    // full backend target configuration (triple + cpu + features) and opt
    // level via `link::cache::key_prefix`, so target switches never collide.
    // A hit reuses the cached object bytes for that body; any miss forces a
    // fresh emit below, and the link step is skipped only when every body
    // hits and the artifact is already on disk.
    let fingerprints: Vec<(String, String)> = {
        let sm = &session.sm;
        let mut out = vec![{
            let file = sm.file(src);
            (file.name().to_string(), file.text().to_string())
        }];
        if let Some(graph) = module_graph.as_ref() {
            for module in &graph.modules {
                let file = sm.file(module.source);
                out.push((file.name().to_string(), file.text().to_string()));
            }
        }
        out
    };
    // CR-driver-03: the program fingerprint covers **this compilation's**
    // files only. Folding the whole session table made it depend on every file
    // a previous `tn test` had seen, changing every per-body key of an
    // unrelated build.
    let mut current: std::collections::HashMap<String, String> =
        std::collections::HashMap::with_capacity(fingerprints.len());
    for (name, text) in &fingerprints {
        // `Session::note_file` spelled field-level: `handler` borrows
        // `session.handler`, so the whole-session method cannot be called
        // here. The changed-flag is unused (the per-process `Db` is fresh).
        let fp = span::hash::file_hash(text.as_bytes());
        session.files.insert(name.clone(), fp.clone());
        current.insert(name.clone(), fp);
    }
    if target.native.is_some() {
        current.insert(
            "<native:toolchain>".into(),
            target.native_identity().to_owned(),
        );
    }
    let program_fp = link::cache::program_fingerprint(&current);
    let prefix = link::cache::key_prefix(
        &target.triple,
        &target.cpu,
        &opts.target_features,
        opts.opt_level,
    );
    // One program-level cache entry per backend (CR-link-02): the artifact a
    // build reuses is the *whole* program's generated source, so keying it by
    // every body wrote N identical copies and gave no extra reuse granularity
    // (`all_hit` over the bodies is just "the program hit"). The key is the
    // target/opt/compiler prefix plus the program fingerprint, which already
    // folds every source the program was built from.
    // The extra link inputs are part of what was linked: a different library must not
    // reuse the artifact (their content, not only their names, decides the result).
    // Phase 44 §20.5 item 3: the list is the target's, so the `link_c_*` inputs
    // of a `build.tn` are covered exactly as the `--link` options are. Hashing
    // the file bytes is the sound stand-in for the library's `ActionKey` until
    // §20.4 exists: a rebuilt archive, or one whose headers changed, has
    // different bytes. A system library is a name, not a file, and contributes
    // its name alone.
    let link_fp = {
        let mut bytes = Vec::new();
        for input in &target.link {
            bytes.extend_from_slice(input.as_bytes());
            bytes.push(0);
            bytes.extend_from_slice(&std::fs::read(input).unwrap_or_default());
            bytes.push(0);
        }
        if bytes.is_empty() {
            String::new()
        } else {
            format!("l{}", span::hash::file_hash(&bytes))
        }
    };
    // Phase 18 §13 item 1: the runtime variant is part of the program cache
    // key, so a collecting build never reuses a collector-free artifact.
    let variant = if no_gc_mode { "ng" } else { "g" };
    let program_cache_key =
        |backend: &str| format!("{prefix}{backend}{variant}p{program_fp}{link_fp}");

    // Narrow backend inputs: both backends read only these fragments of the
    // checked program (the loop-vectorization gating is shared; the C backend
    // ignores the fields it does not need).
    let loop_gating = analyses::mir_loops::gating_with_types(&mir.mir, &checked.cx);
    let all_types: Vec<ty::TyId> = checked.types.values().copied().collect();

    if want_c {
        let inputs = codegen_c::BackendInputs {
            tables: &checked.tables,
            defs: &resolution.defs,
            loop_gating: &loop_gating,
            cx: &checked.cx,
            struct_instances: &checked.struct_instances,
            triple: opts.target_triple.as_deref(),
            all_types: &all_types,
        };
        let codegen = codegen_c::emit(&mir.mir, &inputs);
        for diagnostic in codegen.errors {
            handler.emit(diagnostic);
        }
        if handler.error_count() > 0 {
            return;
        }
        if opts.emit_c {
            print!("{}", codegen.source);
        }
        if building && opts.backend == Backend::C {
            let out = link::output_path(
                opts.input.as_deref(),
                opts.output.as_deref(),
                package_output.as_deref(),
            );
            // A cache hit and the artifact is already on disk: the previous
            // link embodies exactly these sources and flags, so skip the
            // `clang` invocation and reuse it.
            let cache_key = program_cache_key("c");
            let cached = link::cache::has_program(&cache_key, link::cache::Backend::C);
            let fresh = cached && link::cache::artifact_is_current(&cache_key, Path::new(&out));
            if !fresh {
                let target_dir = pkg::target_dir_for(opts.input.as_deref().map(Path::new));
                if let Err(message) = link::build_c(
                    &codegen.source,
                    Path::new(&out),
                    &target,
                    opts.opt_level,
                    &target_dir,
                ) {
                    link::report_link_failure(
                        handler,
                        "E0702",
                        message,
                        &import_symbols,
                        &header_notes,
                    );
                    return;
                }
                link::cache::record_program(&cache_key, link::cache::Backend::C, Path::new(&out));
            }
        }
    }

    let owner_slots: Vec<codegen_llvm::OwnerSlot> = owner_receipt
        .as_ref()
        .map(|receipt| {
            receipt
                .validate(&mir.mir)
                .into_iter()
                .filter(|slot| {
                    owner_slot_experiment(opts)
                        || mir.mir.bodies.iter().any(|body| {
                            body.key == slot.caller
                                && checked
                                    .tables
                                    .experimental_owner_return_slots
                                    .contains(&body.owner)
                        })
                })
                .map(|slot| codegen_llvm::OwnerSlot {
                    generation: mir.mir.generation,
                    caller: slot.caller.clone(),
                    destination: slot.destination,
                    callee: slot.callee.clone(),
                    name: slot.name.clone(),
                    returned: slot.returned,
                    align: slot.align,
                    fields: slot
                        .fields
                        .iter()
                        .map(|f| codegen_llvm::OwnerSlotField {
                            source: f.source,
                            ty: f.ty,
                            offset: f.offset,
                            align: f.align,
                        })
                        .collect(),
                })
                .collect()
        })
        .unwrap_or_default();
    if want_llvm
        && handler.error_count() == 0
        && !emit_llvm_and_link(
            &session.sm,
            &mut session.files,
            handler,
            opts,
            &target,
            package_output.as_deref(),
            &checked,
            &resolution.defs,
            &mir.mir,
            module_graph.as_ref(),
            src,
            no_gc_mode,
            building,
            &import_symbols,
            &header_notes,
            &owner_slots,
        )
    {
        return;
    }

    run_built_program(handler, opts, &target, package_output.as_deref(), building);
}

/// Phase 53: a shared library defaults to the platform's extension instead of
/// `.exe` when no `-o` was given.
fn shared_output(opts: &Options, out: String) -> String {
    if !opts.shared || opts.output.is_some() {
        return out;
    }
    let ext = if cfg!(target_os = "windows") {
        "dll"
    } else if cfg!(target_os = "macos") {
        "dylib"
    } else {
        "so"
    };
    Path::new(&out)
        .with_extension(ext)
        .to_string_lossy()
        .into_owned()
}

/// Whether a `define` line's signature can carry an owned value out to the
/// caller (an aggregate return, a named aggregate type, or an `sret` result).
fn no_gc_function_returns_an_owner(define: &str) -> bool {
    let head = define.split('@').next().unwrap_or("");
    let aggregate = head.contains('{')
        || head.contains('[')
        || head.split_whitespace().any(|token| token.starts_with('%'));
    aggregate || define.contains("sret(")
}

/// Imported standard-library bodies are emitted even when unused. Start from application bodies
/// and follow concrete call/closure references; only explicit native DNS leaves activate
/// c-ares. This also handles aliases, user helper modules and cold async constructors.
fn program_uses_cares(sm: &span::SourceMap, mir: &mir::Mir, defs: &resolve::DefTable) -> bool {
    program_reaches_native(sm, mir, defs, |name| {
        matches!(
            name,
            "tn_net_resolve_dns"
                | "tn_net_async_resolve_dns_task"
                | "tn_net_resolve_dns_options"
                | "tn_net_async_resolve_dns_options_task"
                | "tn_net_dns_wire_query"
                | "tn_net_dns_wire_addresses"
                | "tn_net_doh_request"
        )
    })
}

/// Phase 58 section 2.6 item 5: the zone fragment is linked only when the lowered program reaches a
/// `tn_tz_*` entry, through any chain of calls from a body outside the standard library.
fn program_uses_zones(sm: &span::SourceMap, mir: &mir::Mir, defs: &resolve::DefTable) -> bool {
    program_reaches_native(sm, mir, defs, |name| name.starts_with("tn_tz_"))
}

/// Phase 59 section 2.4 item 5: whether a program body reaches a `tn_uc_*` entry (the Unicode
/// property tables), through any chain of calls from a body outside the standard library.
fn program_uses_unicode(sm: &span::SourceMap, mir: &mir::Mir, defs: &resolve::DefTable) -> bool {
    program_reaches_native(sm, mir, defs, |name| name.starts_with("tn_uc_"))
}

/// Whether a body the program owns reaches (by call, function address or closure) a native entry
/// that `native` accepts. Standard-library bodies count only when a program body reaches them.
fn program_reaches_native(
    sm: &span::SourceMap,
    mir: &mir::Mir,
    defs: &resolve::DefTable,
    native: impl Fn(&str) -> bool,
) -> bool {
    let mut pending: Vec<usize> = mir
        .bodies
        .iter()
        .enumerate()
        .filter_map(|(i, body)| {
            ((body.owner.0 as usize) < defs.len()
                && !sm
                    .file(defs.get(body.owner).span.src)
                    .name()
                    .starts_with("<stdlib:"))
            .then_some(i)
        })
        .collect();
    let by_name: HashMap<&str, usize> = mir
        .bodies
        .iter()
        .enumerate()
        .map(|(i, body)| (body.name.as_str(), i))
        .collect();
    let mut visited = std::collections::HashSet::new();
    while let Some(i) = pending.pop() {
        if !visited.insert(i) {
            continue;
        }
        for block in &mir.bodies[i].blocks {
            for stmt in &block.stmts {
                let mir::Stmt::Assign(_, value) = stmt else {
                    continue;
                };
                match value {
                    mir::Rvalue::Call { name, .. } | mir::Rvalue::FnAddr { name, .. } => {
                        if native(name.as_str()) {
                            return true;
                        }
                        if let Some(index) = by_name.get(name.as_str()) {
                            pending.push(*index);
                        }
                    }
                    mir::Rvalue::ClosureCtor { id, .. } => {
                        pending.extend(
                            mir.bodies
                                .iter()
                                .enumerate()
                                .filter_map(|(i, body)| (body.closure == Some(*id)).then_some(i)),
                        );
                    }
                    _ => {}
                }
            }
        }
    }
    false
}

fn cares_fragment(target: &link::Target, test: bool) -> link::Fragment {
    let windows = if target.triple.is_empty() {
        cfg!(windows)
    } else {
        target.triple.contains("windows")
    };
    let source = codegen_llvm::net_dns_cares_fragment_source();
    link::Fragment {
        name: "net_dns_cares".into(),
        source: if test {
            format!("#define TN_TEST_DNS_CARES 1\n{source}")
        } else {
            source.into()
        },
        libs: if windows {
            vec!["ws2_32".into()]
        } else {
            Vec::new()
        },
    }
}

/// Only the discovered standard-library identity activates the native dependency (TLS.6.3).
fn program_uses_tls(sm: &span::SourceMap, graph: Option<&resolve::modules::ModuleGraph>) -> bool {
    program_uses_std_module(sm, graph, "std.net.tls")
}

fn program_uses_std_module(
    sm: &span::SourceMap,
    graph: Option<&resolve::modules::ModuleGraph>,
    name: &str,
) -> bool {
    graph.is_some_and(|graph| {
        let source = format!("<stdlib:{name}>");
        graph.modules.iter().any(|module| {
            module.path.to_string() == name && sm.file(module.source).name() == source.as_str()
        })
    })
}

/// Phase 51 section 2.24 (rev 39): the runtime fragments a program links. The net fragment is linked when a
/// source of the program outside the standard library names the module (`std.net`, or a `.net` member such as
/// `ctx.net`). The emitted IR cannot decide: every program that imports `std.context` loads `std.net` and gets
/// its function bodies, so a reference test would link the fragment into all of them. A false positive (an
/// unrelated `.net` member) only costs one cached object. `None` when the target needs no change.
fn fragments_for(
    sm: &span::SourceMap,
    target: &link::Target,
    mut active: impl Iterator<Item = SourceId>,
) -> Option<link::Target> {
    if !active.any(|id| !sm.file(id).name().starts_with("<stdlib:") && source_names_net(sm, id)) {
        return None;
    }
    let windows = if target.triple.is_empty() {
        cfg!(windows)
    } else {
        target.triple.contains("windows")
    };
    let mut linked = target.clone();
    linked.fragments.push(link::Fragment {
        name: "net".to_string(),
        source: codegen_llvm::net_fragment_source().to_string(),
        libs: if windows {
            vec!["ws2_32".to_string()]
        } else {
            Vec::new()
        },
    });
    Some(linked)
}

/// Trivia never changes module/member spelling; literal text does not name a module.
fn source_names_net(sm: &span::SourceMap, src: span::SourceId) -> bool {
    use lexer::{Punct, TokenKind};
    lexer::lex(sm, src).tokens.windows(2).any(|pair| {
        matches!(
            (&pair[0].kind, &pair[1].kind),
            (TokenKind::Punct(Punct::Dot), TokenKind::Ident(name)) if name.as_ref() == "net"
        )
    })
}

#[cfg(test)]
fn text_names_net(text: &str) -> bool {
    let mut sm = span::SourceMap::new();
    let src = sm.add("main.tn", text);
    source_names_net(&sm, src)
}

fn program_names_net(sm: &span::SourceMap) -> bool {
    sm.files()
        .any(|file| !file.name().starts_with("<stdlib:") && source_names_net(sm, file.id()))
}

/// Phase 18 section 14: the counting runtime is linked only when a source of the program (not
/// the standard library) names a counter or a function that reads one. The standard library
/// declares the readers for every importer, so the emitted IR cannot decide; a false positive
/// (an unrelated `bench(` of the user) only costs a relaxed atomic per allocation.
fn program_names_a_counter(sm: &span::SourceMap, active: impl Iterator<Item = SourceId>) -> bool {
    const NAMES: [&str; 4] = ["alloc_count", "free_count", "assert_no_leak", "bench("];
    active.map(|id| sm.file(id)).any(|file| {
        !file.name().starts_with("<stdlib:") && NAMES.iter().any(|name| file.text().contains(name))
    })
}

/// Phase 20 §13 item 8 (rev 9): the symbols a no-GC build must not call.
/// Declarations are fine (the runtime object provides the entry points); a call
/// is the violation. Level 1 permits the compiler's allocation entry points when
/// they are paired with `tn_dealloc`: `tn_alloc` for an owned heap local (the
/// drop glue releases the block) and `tn_alloc_desc` for a slice literal (the
/// statement-end release frees it). The collector API stays forbidden and the
/// `tn_default_alloc*` hooks are the system-backed facade.
fn no_gc_emitted_violation(ir: &str) -> Option<String> {
    // Phase 54 rev 17 (54-B1) level 2: an owned `[T]` literal allocates one block
    // and releases it through the drop glue. Two mutually exclusive arms (`if`,
    // `match`) allocate at their own sites and share one drop site at the join, so
    // a whole-module site count is not the invariant. A function with an
    // allocation and **no** release is the original `Heap + Owned` prologue bug,
    // unless the function returns the owning value (an aggregate return, or an
    // `sret` out-parameter): then the caller owns and releases it. Exact per-value
    // pairing is the drop elaboration's, which the no-GC fixtures and IR tests pin.
    let lines: Vec<&str> = ir.lines().collect();
    let mut paired = vec![true; lines.len()];
    let mut function_start: Option<usize> = None;
    let mut function_signature = "";
    let mut allocs = 0usize;
    let mut deallocs = 0usize;
    for (index, line) in lines.iter().enumerate() {
        if line.starts_with("define ") {
            function_start = Some(index);
            function_signature = line;
            allocs = 0;
            deallocs = 0;
            continue;
        }
        let Some(start) = function_start else {
            continue;
        };
        if *line == "}" {
            let escapes = no_gc_function_returns_an_owner(function_signature);
            if allocs > 0 && deallocs == 0 && !escapes {
                for flag in paired.iter_mut().take(index + 1).skip(start) {
                    *flag = false;
                }
            }
            function_start = None;
            continue;
        }
        let trimmed = line.trim_start();
        if !(trimmed.starts_with("call ")
            || trimmed.starts_with("invoke ")
            || trimmed.contains("= call ")
            || trimmed.contains("= invoke "))
        {
            continue;
        }
        if line.contains("@tn_alloc(") || line.contains("@tn_alloc_desc(") {
            allocs += 1;
        }
        if line.contains("@tn_dealloc(") {
            deallocs += 1;
        }
    }
    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        let is_call = trimmed.starts_with("call ")
            || trimmed.starts_with("invoke ")
            || trimmed.contains("= call ")
            || trimmed.contains("= invoke ");
        if !is_call {
            continue;
        }
        for symbol in [
            "tn_gc_alloc",
            "tn_gc_alloc_desc",
            "tn_gc_alloc_atomic",
            "tn_gc_alloc_gc",
            "tn_gc_collect",
            "tn_gc_init",
            "tn_gc_add_root",
            "tn_gc_pin",
            "tn_gc_unpin",
        ] {
            if line.contains(&format!("@{symbol}(")) {
                return Some(symbol.to_string());
            }
        }
        if !paired[index] && line.contains("@tn_alloc(") {
            return Some("tn_alloc".to_string());
        }
        if !paired[index] && line.contains("@tn_alloc_desc(") {
            return Some("tn_alloc_desc".to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{check_layer_graph, no_gc_emitted_violation, run_environment};
    use diag::Handler;
    use resolve::modules::{ModuleGraph, ModulePath};
    use resolve::ImportBinding;
    use span::{BytePos, SourceId, Span};
    use symbol::sym;

    #[test]
    fn dns_provider_activation_follows_native_leaves_instead_of_imports() {
        use mir::{BasicBlock, Mir, MirBody, Rvalue, Stmt, Terminator};
        let mut sm = span::SourceMap::new();
        let user = sm.add("main.tn", "function main(): void {}");
        let library = sm.add("<stdlib:std.net>", "function helper(): void {}");
        let mut parsed = parser::parse(&sm, user);
        let helper_ast = parser::parse_at(&sm, library, parsed.next_node);
        parsed.ast.items.extend(helper_ast.ast.items);
        let resolved = resolve::resolve(&parsed.ast, user);
        let defs = resolved.defs;
        let app = defs
            .iter()
            .find(|def| def.name.as_ref() == "main")
            .unwrap()
            .id;
        let helper = defs
            .iter()
            .find(|def| def.name.as_ref() == "helper")
            .unwrap()
            .id;
        let make = |owner, name: &str, callee: &str| MirBody {
            return_access: None,
            async_task: None,
            owner,
            key: mir::body_key(name, 0),
            name: name.into(),
            closure: None,
            capture_tys: vec![],
            has_env: false,
            ret: ty::TyId(0),
            arg_count: 0,
            locals: vec![],
            access: vec![],
            entry: 0,
            read_spans: Default::default(),
            blocks: vec![BasicBlock {
                stmts: vec![Stmt::Assign(
                    0,
                    Rvalue::FnAddr {
                        name: callee.into(),
                        ty: ty::TyId(0),
                    },
                )],
                term: Terminator::Return(None),
            }],
        };
        let mut mir = Mir {
            bodies: vec![
                make(app, "main", "tn_net_resolve"),
                make(helper, "helper", "tn_net_resolve_dns"),
            ],
            destructor_glue: Default::default(),
            instance_names: Default::default(),
            generation: 0,
        };
        assert!(!super::program_uses_cares(&sm, &mir, &defs));
        mir.bodies[0] = make(app, "main", "tn_net_resolve_dns_suffix");
        assert!(!super::program_uses_cares(&sm, &mir, &defs));
        mir.bodies[0] = make(app, "main", "helper");
        assert!(super::program_uses_cares(&sm, &mir, &defs));
        mir.bodies[1] = make(helper, "helper", "tn_net_async_resolve_dns_task");
        assert!(super::program_uses_cares(&sm, &mir, &defs));
        mir.bodies[0].blocks[0].stmts = vec![Stmt::Assign(
            0,
            Rvalue::ClosureCtor {
                id: 9,
                captures: vec![],
                ty: ty::TyId(0),
            },
        )];
        mir.bodies[1].closure = Some(9);
        assert!(super::program_uses_cares(&sm, &mir, &defs));
    }

    #[test]
    fn dns_wire_test_variant_changes_fragment_and_fingerprint() {
        let target = link::Target::new(String::new(), String::new(), String::new());
        let production = super::cares_fragment(&target, false);
        let test = super::cares_fragment(&target, true);
        assert_eq!(production.name, "net_dns_cares");
        assert_eq!(production.libs, test.libs);
        assert!(!production.source.starts_with("#define TN_TEST_DNS_CARES"));
        assert!(test.source.starts_with("#define TN_TEST_DNS_CARES 1\n"));
        assert_ne!(
            span::hash::file_hash(production.source.as_bytes()),
            span::hash::file_hash(test.source.as_bytes())
        );
    }

    #[test]
    fn archive_and_crypto_require_matching_stdlib_sources() {
        let mut sm = span::SourceMap::new();
        for (name, other) in [("archive", "crypto"), ("crypto", "archive")] {
            let path = ModulePath::new(vec![sym("std"), sym(name)]);
            let module = format!("std.{name}");
            let mut graph = ModuleGraph::new();
            graph.alloc_module(path.clone(), sm.add(format!("<stdlib:std.{other}>"), ""));
            assert!(!super::program_uses_std_module(&sm, Some(&graph), &module));
            let mut graph = ModuleGraph::new();
            graph.alloc_module(path, sm.add(format!("<stdlib:{module}>"), ""));
            assert!(super::program_uses_std_module(&sm, Some(&graph), &module));
            assert!(!super::program_uses_tls(&sm, Some(&graph)));
        }
    }

    #[test]
    fn tls_activation_uses_the_discovered_standard_library_module_identity() {
        let mut sm = span::SourceMap::new();
        sm.add("main.tn", "// std.net.tls\nfunction main(): void {}");
        let mut graph = ModuleGraph::new();
        assert!(!super::program_uses_tls(&sm, Some(&graph)));
        let impostor = sm.add("tls.tn", "");
        let path = ModulePath::new(vec![sym("std"), sym("net"), sym("tls")]);
        graph.alloc_module(path.clone(), impostor);
        assert!(!super::program_uses_tls(&sm, Some(&graph)));
        let mut graph = ModuleGraph::new();
        let source = sm.add("<stdlib:std.net.tls>", "");
        graph.alloc_module(path, source);
        assert!(super::program_uses_tls(&sm, Some(&graph)));
        assert!(!super::program_uses_tls(&sm, None));
    }

    /// Phase 51 section 2.24 (rev 39): the net fragment is linked when a source outside the standard library names
    /// `std.net` or a `.net` member, and only then.
    #[test]
    fn the_net_fragment_links_only_when_the_program_names_the_module() {
        use super::text_names_net;
        assert!(text_names_net("import std.net;"));
        assert!(text_names_net(
            "let c = try ctx.net.connect(a) else { return; };"
        ));
        assert!(text_names_net("ctx.net"));
        assert!(!text_names_net(
            "import std.context;
function main(ctx: ProcessContext): void { }"
        ));
        assert!(!text_names_net(
            "let x = network.netting;
let y = a.network;"
        ));
        let target = link::Target::new(String::new(), String::new(), String::new());
        let mut named = span::SourceMap::new();
        named.add(
            "main.tn",
            "import std.net;
"
            .to_string(),
        );
        let linked = super::fragments_for(&named, &target, named.files().map(|f| f.id()))
            .expect("a program naming std.net links the fragment");
        assert_eq!(linked.fragments.len(), 1);
        assert_eq!(linked.fragments[0].name, "net");
        assert_eq!(linked.fragments[0].libs.is_empty(), !cfg!(windows));
        let mut only_stdlib = span::SourceMap::new();
        only_stdlib.add(
            "<stdlib:std.context>",
            "import std.net;
"
            .to_string(),
        );
        only_stdlib.add(
            "main.tn",
            "import std.context;
"
            .to_string(),
        );
        assert!(
            super::fragments_for(&only_stdlib, &target, only_stdlib.files().map(|f| f.id()))
                .is_none()
        );
        let active = named.add("next.tn", "function main(): void {}");
        named.add("old.tn", "// alloc_count");
        assert!(super::fragments_for(&named, &target, std::iter::once(active)).is_none());
        assert!(!super::program_names_a_counter(
            &named,
            std::iter::once(active)
        ));
    }

    #[test]
    fn net_fragment_detection_follows_tokens_instead_of_source_spelling() {
        for text in [
            "import std . net;",
            "ctx. /* capability */ net.listen(addr, 8)",
            "ctx. // capability\n net.connect(addr)",
            "let s = `socket: ${ctx . net}`;",
        ] {
            assert!(super::text_names_net(text), "missed network tokens: {text}");
        }
    }

    #[test]
    fn net_fragment_detection_ignores_literals_comments_and_longer_names() {
        for text in [
            "// import std.net;\nimport std.context;",
            "/* ctx.net */ function main(): void {}",
            r#"let s = "std.net";"#,
            "let s = `ctx.net`;",
            "let x = a.network; let y = a.netting; let z = a.net_thing;",
        ] {
            assert!(
                !super::text_names_net(text),
                "unrelated network text: {text}"
            );
        }
    }

    /// A47-03: `--parallel=deterministic` must reach the child as
    /// `TN_PARALLEL_WORKERS=1` (an explicit request), and a plain run must not
    /// override a host setting.
    #[test]
    fn parallel_deterministic_sets_the_child_worker_override() {
        let mut opts = crate::cli::Options::default();
        assert!(run_environment(&opts).is_empty());
        opts.parallel_deterministic = true;
        assert_eq!(run_environment(&opts), [("TN_PARALLEL_WORKERS", "1")]);
    }

    /// Phase 50 I1: the pipeline's E5001 call site rejects a forbidden
    /// `core -> alloc` edge in a discovered module graph.
    #[test]
    fn layer_check_call_site_reports_e5001() {
        let mut graph = ModuleGraph::new();
        let source = SourceId(0);
        let from = graph.alloc_module(ModulePath::new(vec![sym("core"), sym("a")]), source);
        let _to = graph.alloc_module(ModulePath::new(vec![sym("alloc"), sym("b")]), source);
        graph.get_mut(from).imports = vec![ImportBinding {
            local_name: sym("b"),
            local_name_span: Span::new(source, BytePos(0), BytePos(0)),
            path: vec![sym("alloc"), sym("b")],
            path_spans: vec![Span::new(source, BytePos(0), BytePos(0)); 2],
            alias: None,
            alias_span: None,
            span: Span::new(source, BytePos(0), BytePos(0)),
            exported: false,
        }];
        graph.freeze();

        let handler = Handler::new();
        check_layer_graph(Some(&graph), None, &handler);
        assert!(
            handler.diagnostics().iter().any(|d| d.code == "E5001"),
            "{:?}",
            handler.diagnostics()
        );
    }

    /// Phase 50 I1: the call site accepts an allowed graph and a missing graph.
    #[test]
    fn layer_check_call_site_accepts_allowed_and_none() {
        let mut graph = ModuleGraph::new();
        let source = SourceId(0);
        let from = graph.alloc_module(ModulePath::new(vec![sym("alloc"), sym("a")]), source);
        let _to = graph.alloc_module(ModulePath::new(vec![sym("core"), sym("b")]), source);
        graph.get_mut(from).imports = vec![ImportBinding {
            local_name: sym("b"),
            local_name_span: Span::new(source, BytePos(0), BytePos(0)),
            path: vec![sym("core"), sym("b")],
            path_spans: vec![Span::new(source, BytePos(0), BytePos(0)); 2],
            alias: None,
            alias_span: None,
            span: Span::new(source, BytePos(0), BytePos(0)),
            exported: false,
        }];
        graph.freeze();

        let handler = Handler::new();
        check_layer_graph(Some(&graph), None, &handler);
        check_layer_graph(None, None, &handler);
        assert_eq!(handler.error_count(), 0, "{:?}", handler.diagnostics());
    }

    /// Phase 54 rev 17 (54-B1): the no-GC emitted-code assertion flags a
    /// function that allocates and never releases, but accepts mutually
    /// exclusive arm allocations that share a drop at the join.
    #[test]
    fn no_gc_emitted_allocation_needs_a_release_or_an_aggregate_return() {
        let unpaired = "\
define void @f() {
entry:
  %p = call ptr @tn_alloc(i64 8, i64 8)
  ret void
}
";
        assert_eq!(
            no_gc_emitted_violation(unpaired).as_deref(),
            Some("tn_alloc")
        );
        let arms = "\
define void @f() {
entry:
  br i1 %c, label %a, label %b
a:
  %p = call ptr @tn_alloc_desc(i64 8, i64 8, ptr %d)
  br label %join
b:
  %q = call ptr @tn_alloc_desc(i64 8, i64 8, ptr %d)
  br label %join
join:
  call void @tn_dealloc(ptr %r)
  ret void
}
";
        assert_eq!(no_gc_emitted_violation(arms), None);
        let escapes = "\
define { ptr, i64 } @f() {
entry:
  %p = call ptr @tn_alloc_desc(i64 8, i64 8, ptr %d)
  ret { ptr, i64 } zeroinitializer
}
";
        assert_eq!(no_gc_emitted_violation(escapes), None);
    }
}
