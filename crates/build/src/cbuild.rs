//! Phase 44 §20.4: a declared C artifact lowers to one compile action per
//! source file.
//!
//! The expansion of the source list (§20.2/§20.3) already happened; this module
//! turns each expanded `.c` file into a [`DeclaredAction`] the existing
//! `ActionGraph` freezes and executes - there is no second execution engine
//! (§20.4). The action's arguments are the toolchain's own spelling, the
//! dependency file records the headers the compiler actually read, and a failed
//! compile is **E4437** naming the library and the file (§20.4 item 4).
//!
//! The archive (static) and link (shared) actions over the objects are the other
//! half of §20.4 and are not built here.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use diag::Diagnostic;

use pkg::graph::PackageId;
use pkg::manifest as digest;

use crate::actions::{
    ActionArg, ActionFailure, ActionInput, DeclaredAction, ExecutionConstraint, ToolRef,
};
use crate::buildgraph::{CLibrary, CustomTarget, TargetKind};
use crate::buildtn::CLibraryKind;

/// A failed C compile (§20.4 item 4).
pub const C_COMPILE_FAILED: &str = "E4437";

/// Where the object of one source lives, package-relative. `target/` is never
/// expanded (§20.2 item 4), so the objects cannot feed back into the source
/// list, and the source's own relative path keeps two same-named files apart.
pub fn object_path(library: &CLibrary, source: &Path) -> PathBuf {
    let mut path = PathBuf::from("target").join("c").join(&library.plan.name);
    path.push(format!("{}.o", source.display()));
    path
}

/// The dependency file of one source, beside its object.
pub fn depfile_path(library: &CLibrary, source: &Path) -> PathBuf {
    let mut path = PathBuf::from("target").join("c").join(&library.plan.name);
    path.push(format!("{}.d", source.display()));
    path
}

/// The archive of a `static_library`, beside its objects.
pub fn static_archive_path(library: &CLibrary) -> PathBuf {
    static_archive_of(&library.plan)
}

/// The archive of a `static_library`, from its plan: a link input §20.4 has
/// produced knows the plan, not the expanded library.
pub fn static_archive_of(plan: &crate::buildtn::CPlan) -> PathBuf {
    PathBuf::from("target")
        .join("c")
        .join(&plan.name)
        .join(format!("lib{}.a", plan.name))
}

/// The shared library of a `shared_library`, beside its objects. The extension
/// follows the target's platform convention.
pub fn shared_library_path(library: &CLibrary, triple: &str) -> PathBuf {
    shared_library_of(&library.plan, triple)
}

/// The shared library of a `shared_library`, from its plan.
pub fn shared_library_of(plan: &crate::buildtn::CPlan, triple: &str) -> PathBuf {
    let file = if is_windows_target(triple) {
        format!("{}.dll", plan.name)
    } else {
        format!("lib{}.so", plan.name)
    };
    PathBuf::from("target")
        .join("c")
        .join(&plan.name)
        .join(file)
}

/// The import library a Windows shared library leaves beside itself, so a
/// consumer links the members it imports.
pub fn import_library_path(library: &CLibrary) -> PathBuf {
    import_library_of(&library.plan)
}

/// The import library of a Windows `shared_library`, from its plan.
pub fn import_library_of(plan: &crate::buildtn::CPlan) -> PathBuf {
    PathBuf::from("target")
        .join("c")
        .join(&plan.name)
        .join(format!("{}.lib", plan.name))
}

/// Where the shared library of a TypedNative target a C host links lives,
/// package-relative. The `tn-` prefix keeps it apart from a C artifact of the
/// same name, and the directory is per target so two hosts share one build.
pub fn typednative_shared_path(target: &str, triple: &str) -> PathBuf {
    let file = if is_windows_target(triple) {
        format!("{target}.dll")
    } else if (triple.is_empty() && cfg!(target_os = "macos"))
        || triple.contains("apple")
        || triple.contains("darwin")
    {
        format!("{target}.dylib")
    } else {
        format!("{target}.so")
    };
    PathBuf::from("target")
        .join("c")
        .join(format!("tn-{target}"))
        .join(file)
}

/// The import library `tn build --shared` leaves beside a Windows shared
/// library, which is what a host links against.
pub fn typednative_import_path(target: &str) -> PathBuf {
    PathBuf::from("target")
        .join("c")
        .join(format!("tn-{target}"))
        .join(format!("{target}.lib"))
}

/// The executable of a `b.c.executable`.
pub fn executable_path(library: &CLibrary, triple: &str) -> PathBuf {
    let file = if is_windows_target(triple) {
        format!("{}.exe", library.plan.name)
    } else {
        library.plan.name.clone()
    };
    PathBuf::from("target")
        .join("c")
        .join(&library.plan.name)
        .join(file)
}

/// Whether the configured target is Windows. An unset triple means the host.
pub fn is_windows_target(triple: &str) -> bool {
    if triple.is_empty() {
        cfg!(windows)
    } else {
        triple.contains("windows")
    }
}

/// The compile actions of every declared artifact that compiles sources, grouped
/// by owning package. A `prebuilt_*` or `system_library` has none, and an
/// `object_set` stops after this step (§20.4 item 2).
pub fn compile_actions(
    libraries: &[CLibrary],
    triple: &str,
) -> HashMap<PackageId, Vec<DeclaredAction>> {
    let mut per_package: HashMap<PackageId, Vec<DeclaredAction>> = HashMap::new();
    for library in libraries {
        if !library.plan.kind.compiles_sources() {
            continue;
        }
        for source in &library.sources {
            let object = object_path(library, source);
            let depfile = depfile_path(library, source);
            let mut args = Vec::new();
            if !triple.is_empty() {
                // The action's key already carries the triple; the command has to
                // agree with it, or a cross build would produce host objects.
                args.push(ActionArg::Literal(format!("--target={triple}")));
            }
            args.extend([
                ActionArg::Literal("-c".to_string()),
                // v1 compiles with clang and C11 is the one standard the frozen
                // surface names (§20.4 item 5); it is always passed so the
                // result does not depend on clang's default.
                ActionArg::Literal("-std=c11".to_string()),
                // §20.4 item 1/3: the dependency file lists the headers the
                // compiler read; the executor records them as observed inputs.
                ActionArg::Literal("-MD".to_string()),
                ActionArg::Literal("-MF".to_string()),
                ActionArg::Literal(depfile.display().to_string()),
            ]);
            for include in &library.plan.includes {
                args.push(ActionArg::Literal("-I".to_string()));
                args.push(ActionArg::Literal(include.display().to_string()));
            }
            for (name, value) in &library.plan.defines {
                args.push(ActionArg::Literal("-D".to_string()));
                args.push(ActionArg::Literal(match value {
                    Some(value) => format!("{name}={value}"),
                    None => name.clone(),
                }));
            }
            args.push(ActionArg::Input(ActionInput::File(source.clone())));
            args.push(ActionArg::Literal("-o".to_string()));
            args.push(ActionArg::Literal(object.display().to_string()));
            per_package
                .entry(library.package)
                .or_default()
                .push(DeclaredAction {
                    span: library.plan.span,
                    tool: ToolRef::System {
                        name: "clang".to_string(),
                    },
                    // The source is the declared input; the headers arrive from
                    // the dependency file after the first run.
                    inputs: vec![ActionInput::File(source.clone())],
                    outputs: vec![object],
                    args,
                    execution: ExecutionConstraint::Host,
                    failure: Some(ActionFailure {
                        code: C_COMPILE_FAILED,
                        subject: format!(
                            "C library `{}`, file `{}`",
                            library.plan.name,
                            source.display()
                        ),
                    }),
                    observed: Some(depfile),
                });
        }
    }
    per_package
}

/// Phase 44 §20.4 item 2: one archive action (static) or one link action
/// (shared) over the objects in the expansion order. An object set stops after
/// the compile step, so it has neither here.
pub fn archive_actions(
    libraries: &[CLibrary],
    triple: &str,
) -> HashMap<PackageId, Vec<DeclaredAction>> {
    let mut per_package: HashMap<PackageId, Vec<DeclaredAction>> = HashMap::new();
    for library in libraries {
        let objects: Vec<ActionArg> = library
            .sources
            .iter()
            .map(|source| ActionArg::Input(ActionInput::File(object_path(library, source))))
            .collect();
        if objects.is_empty() {
            continue;
        }
        let action = match library.plan.kind {
            CLibraryKind::Static => {
                let archive = static_archive_path(library);
                let mut args = vec![
                    ActionArg::Literal("rcs".to_string()),
                    ActionArg::Literal(archive.display().to_string()),
                ];
                args.extend(objects);
                DeclaredAction {
                    span: library.plan.span,
                    // The archiver is part of the C toolchain the link step
                    // already requires (§20.4 item 5); LLVM ships it beside
                    // clang.
                    tool: ToolRef::System {
                        name: "llvm-ar".to_string(),
                    },
                    inputs: library
                        .sources
                        .iter()
                        .map(|source| ActionInput::File(object_path(library, source)))
                        .collect(),
                    outputs: vec![archive],
                    args,
                    execution: ExecutionConstraint::Host,
                    failure: Some(ActionFailure {
                        code: C_COMPILE_FAILED,
                        subject: format!("C library `{}`, archive step", library.plan.name),
                    }),
                    observed: None,
                }
            }
            CLibraryKind::Shared => {
                let shared = shared_library_path(library, triple);
                let mut args = Vec::new();
                if !triple.is_empty() {
                    args.push(ActionArg::Literal(format!("--target={triple}")));
                }
                args.push(ActionArg::Literal("-shared".to_string()));
                args.push(ActionArg::Literal("-o".to_string()));
                args.push(ActionArg::Literal(shared.display().to_string()));
                let mut outputs = vec![shared];
                if is_windows_target(triple) {
                    let implib = import_library_path(library);
                    args.push(ActionArg::Literal(format!(
                        "-Wl,-implib:{}",
                        implib.display()
                    )));
                    outputs.push(implib);
                }
                args.extend(objects);
                DeclaredAction {
                    span: library.plan.span,
                    tool: ToolRef::System {
                        name: "clang".to_string(),
                    },
                    inputs: library
                        .sources
                        .iter()
                        .map(|source| ActionInput::File(object_path(library, source)))
                        .collect(),
                    outputs,
                    args,
                    execution: ExecutionConstraint::Host,
                    failure: Some(ActionFailure {
                        code: C_COMPILE_FAILED,
                        subject: format!("C library `{}`, link step", library.plan.name),
                    }),
                    observed: None,
                }
            }
            // §20.4 item 2: an object set stops after the compile step, and a
            // `b.c.executable` is a host, not an artifact over these objects
            // (§20.5 item 4 owns it).
            _ => continue,
        };
        per_package.entry(library.package).or_default().push(action);
    }
    per_package
}

/// What a nested TypedNative build reads, as two digests: the **names** of every
/// source file the package owns, and their **contents**.
///
/// A source is a file whose extension a build reads - `.tn`, the C family
/// (`.c`, `.h`, ...) and `.tni`; the manifest and `build.tn` are covered because
/// they are `.json`/`.tn`. Artifacts and caches are **not** inputs: a previous
/// build leaves `target/`, `.tn-generated/`, its own runtime object and the
/// program it produced in the working directory, and hashing those would make
/// every run a miss by construction (measured: `lib.exe` and `cache-rt/*.o` did
/// exactly that).
/// The digest covers each file's **path with its bytes**, so adding, renaming
/// or editing a source all change it; a separate list of names would be a
/// comparison no test can distinguish from this one. An added module is caught
/// because the walk sees every source of the package, not only the ones the
/// previous build read - the `import c` gap the owner raised is closed by the
/// superset rather than by negative lookups.
pub struct ObservedInputs {
    pub inputs: String,
    /// `key\0hash\0size\0mtime` per source, in digest order. The next build
    /// stats each file and reuses the recorded hash when the size and mtime
    /// still match, so an unchanged source is not read (measured: reading
    /// every source of a real project cost about 1 s per build with the host
    /// filter driver, while the hashing itself was 0.1 s).
    pub witness: String,
}

impl ObservedInputs {
    pub fn inputs(&self) -> &str {
        &self.inputs
    }

    pub fn witness(&self) -> &str {
        &self.witness
    }
}

/// `None` is an **incomplete** observation: a directory or file that cannot be
/// read means the caller writes no record and never reuses an artifact, because a
/// partial list is a blind reuse (the rule the C depfile already follows).
/// An empty file set is never a hit either.
///
/// `previous` is the witness of the last record: a file whose size and mtime
/// still match it keeps its recorded hash **without being read**. Anything
/// else is read and hashed, as before; a stat that cannot be read is still an
/// incomplete observation. A content change that preserves both the size and
/// the mtime is the one thing this witness cannot see (the same trade-off the
/// action cache's observed record makes).
pub fn observe_package_roots(
    roots: &[PathBuf],
    excluded: &[PathBuf],
    previous: Option<&str>,
) -> Option<ObservedInputs> {
    fn parse_witness(text: &str) -> std::collections::HashMap<String, (String, String, String)> {
        let mut map = std::collections::HashMap::new();
        for line in text.lines() {
            let Some(rest) = line.strip_prefix("w ") else {
                continue;
            };
            let fields: Vec<&str> = rest.split('\0').collect();
            if let [key, hash, size, mtime] = fields.as_slice() {
                map.insert(
                    (*key).to_string(),
                    (
                        (*hash).to_string(),
                        (*size).to_string(),
                        (*mtime).to_string(),
                    ),
                );
            }
        }
        map
    }
    let previous = previous.map(parse_witness).unwrap_or_default();
    /// The extensions a build reads. Everything else is an artifact or a note.
    fn is_source(path: &Path) -> bool {
        matches!(
            path.extension().and_then(|extension| extension.to_str()),
            Some("tn" | "tni" | "c" | "h" | "hh" | "hpp" | "cxx" | "cc" | "cpp" | "inl")
        )
    }

    // The build's own cache may sit inside a package (a test sets
    // `TN_INCR_DIR=<package>/cache`), and the C-import action cache it holds
    // writes a generated `out.tn`; that is an output, not an input. Paths are
    // compared canonically because `pkg::resolve` canonicalizes a package root
    // (`\\?\C:\...` on Windows) while `TN_INCR_DIR` arrives as written.
    let excluded: Vec<PathBuf> = excluded
        .iter()
        .filter_map(|path| std::fs::canonicalize(path).ok())
        .collect();
    let mut files = Vec::new();
    for root in roots {
        let mut pending = vec![root.clone()];
        while let Some(directory) = pending.pop() {
            let real = std::fs::canonicalize(&directory).unwrap_or_else(|_| directory.clone());
            if excluded
                .iter()
                .any(|skip| real == *skip || real.starts_with(skip))
            {
                continue;
            }
            for entry in std::fs::read_dir(&directory).ok()? {
                let entry = entry.ok()?;
                let file_type = entry.file_type().ok()?;
                // A symlink is not followed: what it points at may be outside the
                // package, and `package_hash` makes the same choice (Phase 44 §5).
                if file_type.is_symlink() {
                    continue;
                }
                let path = entry.path();
                if file_type.is_dir() {
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    // The build's output and the generated C-import modules hold
                    // no sources, and skipping them keeps the walk cheap.
                    if name == "target" || name == ".tn-generated" {
                        continue;
                    }
                    pending.push(path);
                } else if file_type.is_file() && is_source(&path) {
                    files.push(path);
                }
            }
        }
    }
    if files.is_empty() {
        return None;
    }
    files.sort();
    let mut hasher = digest::Sha256::new();
    let mut witness = String::new();
    for path in &files {
        let key = path.to_string_lossy().replace('\\', "/");
        let metadata = std::fs::metadata(path).ok()?;
        let size = metadata.len().to_string();
        let mtime = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or_else(|| "-".to_string(), |elapsed| elapsed.as_nanos().to_string());
        let hash = match previous.get(&key) {
            Some((hash, known_size, known_mtime))
                if *known_size == size && *known_mtime == mtime =>
            {
                hash.clone()
            }
            _ => {
                let bytes = std::fs::read(path).ok()?;
                let mut file_hasher = digest::Sha256::new();
                file_hasher.update(&bytes);
                format!("sha256:{}", digest::hex(&file_hasher.finish()))
            }
        };
        hasher.update(key.as_bytes());
        hasher.update(b"\0");
        hasher.update(hash.as_bytes());
        witness.push_str("w ");
        witness.push_str(&key);
        witness.push('\0');
        witness.push_str(&hash);
        witness.push('\0');
        witness.push_str(&size);
        witness.push('\0');
        witness.push_str(&mtime);
        witness.push('\n');
    }
    Some(ObservedInputs {
        inputs: format!("sha256:{}", digest::hex(&hasher.finish())),
        witness,
    })
}

/// A `b.c.executable` that links a TypedNative library target (§20.5 item 4):
/// the shared library to build, the import library the host links, and the host
/// executable itself.
pub struct TypednativeHost<'a> {
    pub library: &'a CLibrary,
    /// The C libraries the host declares with `link_c_*` (rev 24), in call
    /// order. The link places them after the TypedNative import library.
    pub links: Vec<&'a CLibrary>,
    /// The TypedNative target's name, as `build.tn` declared it.
    pub target: String,
    /// The target's root module, package-relative.
    pub root: PathBuf,
    /// The shared library the nested `tn build --shared` produces.
    pub shared: PathBuf,
    /// What the host links: the import library on Windows, the shared object
    /// elsewhere (§20.5 item 4, Phase 53 §2.28 item 3).
    pub import: PathBuf,
    pub host: PathBuf,
}

/// Every C host that links a TypedNative library, in package order then
/// declaration order. A target whose root is not a module cannot be built as a
/// shared library, so it is refused here with the phase's "unsupported" code.
pub fn typednative_hosts<'a>(
    custom: &HashMap<PackageId, Vec<CustomTarget>>,
    libraries: &'a [CLibrary],
    triple: &str,
) -> Result<Vec<TypednativeHost<'a>>, Diagnostic> {
    let mut hosts = Vec::new();
    for library in libraries {
        if library.plan.kind != CLibraryKind::Executable {
            continue;
        }
        let Some(index) = library.plan.typednative else {
            continue;
        };
        let Some(target) = custom
            .get(&library.package)
            .and_then(|targets| targets.get(index))
        else {
            continue;
        };
        // The evaluator only records a library target here (`library_call`);
        // anything else is a broken invariant, not a user mistake.
        debug_assert_eq!(target.kind, TargetKind::Library);
        if target.root.extension().and_then(|ext| ext.to_str()) != Some("tn") {
            return Err(Diagnostic::error(
                crate::buildtn::INVALID_BUILD_TN,
                format!(
                    "`{}` links the TypedNative target `{}`, whose root `{}` is not a module; a \
                     library built as a shared library needs one root `.tn` file (Phase 44 \
                     §20.5 item 4)",
                    library.plan.name,
                    target.name,
                    target.root.display()
                ),
            )
            .with_primary(library.plan.span, "the linked target has no root module"));
        }
        // Rev 24: the host's own `link_c_*` inputs, resolved against the
        // package's slice of the expanded list (indices are package-local).
        let base = libraries
            .iter()
            .position(|candidate| candidate.package == library.package)
            .unwrap_or(0);
        let links: Vec<&CLibrary> = library
            .plan
            .links
            .iter()
            .filter_map(|index| libraries.get(base + index))
            .collect();
        hosts.push(TypednativeHost {
            library,
            links,
            target: target.name.clone(),
            root: target.root.clone(),
            shared: typednative_shared_path(&target.name, triple),
            import: if is_windows_target(triple) {
                typednative_import_path(&target.name)
            } else {
                typednative_shared_path(&target.name, triple)
            },
            host: executable_path(library, triple),
        });
    }
    Ok(hosts)
}

/// The link action of one C host: its objects and the library's import library,
/// in that order. The import library is a declared **input**, so the host links
/// again exactly when the library's bytes change.
pub fn host_link_action(host: &TypednativeHost<'_>, triple: &str) -> DeclaredAction {
    let objects: Vec<ActionInput> = host
        .library
        .sources
        .iter()
        .map(|source| ActionInput::File(object_path(host.library, source)))
        .collect();
    let mut args = vec![
        ActionArg::Literal("-o".to_string()),
        ActionArg::Literal(host.host.display().to_string()),
    ];
    args.extend(objects.iter().map(|input| ActionArg::Input(input.clone())));
    if host.import.extension().is_some_and(|ext| ext == "so")
        && (triple.contains("linux") || (triple.is_empty() && cfg!(target_os = "linux")))
    {
        // Search by exact basename so DT_NEEDED uses $ORIGIN after staging.
        // A global SONAME would also change explicit --link /path/to/lib.so.
        let parent = host
            .import
            .parent()
            .expect("generated shared library directory");
        let name = host
            .import
            .file_name()
            .expect("generated shared library name");
        args.push(ActionArg::Literal(format!("-L{}", parent.display())));
        args.push(ActionArg::Literal(format!("-l:{}", name.to_string_lossy())));
    } else {
        args.push(ActionArg::Input(ActionInput::File(host.import.clone())));
    }
    if !is_windows_target(triple) {
        // Phase 44 §20.5 item 4: the host finds the shared library beside
        // itself, so the link records a relative search path (`$ORIGIN` on ELF,
        // the loader's own spelling on a Mach-O target).
        let origin = if (triple.is_empty() && cfg!(target_os = "macos"))
            || triple.contains("apple")
            || triple.contains("darwin")
        {
            "@loader_path"
        } else {
            "$ORIGIN"
        };
        args.push(ActionArg::Literal(format!("-Wl,-rpath,{origin}")));
    }
    let mut inputs = objects;
    // The import library is a **declared input** as well as an argument: its
    // bytes decide whether the host links again, which is what §20.5 item 3 asks
    // of a linked library. Measured as a negative control: without this line the
    // build of a shrunken export set succeeds and the reused executable dies at
    // load time (`STATUS_ENTRYPOINT_NOT_FOUND`).
    inputs.push(ActionInput::File(host.import.clone()));
    // Phase 44 rev 24: the host's own C link inputs, in call order, after the
    // import library. A file is a declared input (so the archive is built and a
    // changed archive relinks); a system library is the `-l<name>` the linker
    // resolves.
    for link in &host.links {
        match host_link_input(&link.plan, triple) {
            Some(HostLinkInput::File(path)) => {
                let input = ActionInput::File(path);
                inputs.push(input.clone());
                args.push(ActionArg::Input(input));
            }
            Some(HostLinkInput::System(name)) => {
                args.push(ActionArg::Literal(name));
            }
            None => {}
        }
    }
    DeclaredAction {
        span: host.library.plan.span,
        tool: ToolRef::System {
            name: "clang".to_string(),
        },
        inputs,
        outputs: vec![host.host.clone()],
        args,
        execution: ExecutionConstraint::Host,
        failure: Some(ActionFailure {
            code: C_COMPILE_FAILED,
            subject: format!("C executable `{}`, link step", host.library.plan.name),
        }),
        observed: None,
    }
}

/// One C link input of a host (rev 24): a produced or prebuilt file, or a
/// system library the linker resolves by name.
enum HostLinkInput {
    File(PathBuf),
    System(String),
}

fn host_link_input(plan: &crate::buildtn::CPlan, triple: &str) -> Option<HostLinkInput> {
    match plan.kind {
        crate::buildtn::CLibraryKind::Static => Some(HostLinkInput::File(static_archive_of(plan))),
        crate::buildtn::CLibraryKind::Shared => {
            let path = if is_windows_target(triple) {
                import_library_of(plan)
            } else {
                shared_library_of(plan, triple)
            };
            Some(HostLinkInput::File(path))
        }
        crate::buildtn::CLibraryKind::PrebuiltStatic
        | crate::buildtn::CLibraryKind::PrebuiltShared => {
            plan.prebuilt.clone().map(HostLinkInput::File)
        }
        crate::buildtn::CLibraryKind::System => {
            Some(HostLinkInput::System(format!("-l{}", plan.name)))
        }
        crate::buildtn::CLibraryKind::ObjectSet | crate::buildtn::CLibraryKind::Executable => None,
    }
}

/// The prerequisite paths of a make-style dependency file. The target before
/// the colon is dropped: it is the object, not an observed input.
///
/// A backslash is a path separator on Windows (clang writes `c\\helper.h`) and
/// an escape elsewhere, so only the characters make itself escapes - space,
/// tab, `#`, `:` and backslash - are unescaped. Anything else keeps the
/// backslash, which is what makes the Windows form round-trip.
pub fn parse_depfile(text: &str) -> Vec<PathBuf> {
    let joined = text.replace("\\\r\n", " ").replace("\\\n", " ");
    let Some((_, deps)) = joined.split_once(':') else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut current = String::new();
    let mut chars = deps.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => match chars.peek() {
                Some(&next) if next.is_whitespace() || matches!(next, '#' | ':' | '\\') => {
                    let _ = chars.next();
                    current.push(next);
                }
                _ => current.push('\\'),
            },
            c if c.is_whitespace() => {
                if !current.is_empty() {
                    out.push(PathBuf::from(std::mem::take(&mut current)));
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        out.push(PathBuf::from(current));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minimal `b.c.executable` declaration, enough to derive its action.
    fn host_library(name: &str, source: &str) -> CLibrary {
        CLibrary {
            package: PackageId(0),
            plan: crate::buildtn::CPlan {
                span: span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0)),
                name: name.to_string(),
                kind: CLibraryKind::Executable,
                prebuilt: None,
                sources: Vec::new(),
                excluded: Vec::new(),
                includes: Vec::new(),
                defines: Vec::new(),
                standard: None,
                headers: Vec::new(),
                typednative: Some(0),
                links: Vec::new(),
            },
            sources: vec![PathBuf::from(source)],
            typednative: None,
        }
    }

    #[test]
    fn the_host_link_declares_the_library_it_links_as_an_input() {
        // §20.5 item 3/4: the bytes of what the host links decide whether it
        // links again, so the import library is a declared input, not only an
        // argument.
        let library = host_library("host", "c/host.c");
        let host = TypednativeHost {
            library: &library,
            links: Vec::new(),
            target: "lib".to_string(),
            root: PathBuf::from("src/lib.tn"),
            shared: typednative_shared_path("lib", ""),
            import: typednative_import_path("lib"),
            host: executable_path(&library, ""),
        };
        let action = host_link_action(&host, "");
        assert!(
            action
                .inputs
                .iter()
                .any(|input| input == &ActionInput::File(host.import.clone())),
            "the import library is a declared input: {:?}",
            action.inputs
        );
        assert!(
            action
                .inputs
                .iter()
                .any(|input| input == &ActionInput::File(PathBuf::from(
                    "target/c/host/c/host.c.o"
                ))),
            "the host's object is a declared input: {:?}",
            action.inputs
        );
        assert_eq!(action.outputs, vec![executable_path(&library, "")]);
    }

    #[test]
    fn a_host_links_its_declared_c_libraries_after_the_import_library() {
        // Rev 24: the host's own `link_c_*` inputs are arguments **and**
        // declared inputs, after the import library, so the archive is built
        // first and a changed archive relinks the host.
        let library = host_library("host", "c/host.c");
        let mut helpers = host_library("helpers", "c/helpers/helper.c");
        helpers.plan.kind = CLibraryKind::Static;
        let host = TypednativeHost {
            library: &library,
            links: vec![&helpers],
            target: "lib".to_string(),
            root: PathBuf::from("src/lib.tn"),
            shared: typednative_shared_path("lib", ""),
            import: typednative_import_path("lib"),
            host: executable_path(&library, ""),
        };
        let action = host_link_action(&host, "");
        let import = ActionArg::Input(ActionInput::File(host.import.clone()));
        let archive = ActionArg::Input(ActionInput::File(static_archive_of(&helpers.plan)));
        let import_at = action
            .args
            .iter()
            .position(|arg| *arg == import)
            .expect("the import library is an argument");
        let archive_at = action
            .args
            .iter()
            .position(|arg| *arg == archive)
            .expect("the archive is an argument");
        assert!(
            import_at < archive_at,
            "the import library comes first: {:?}",
            action.args
        );
        assert!(
            action
                .inputs
                .iter()
                .any(|input| input == &ActionInput::File(static_archive_of(&helpers.plan))),
            "the archive is a declared input: {:?}",
            action.inputs
        );
    }

    #[test]
    fn linux_host_stages_a_relocatable_library_without_changing_explicit_imports() {
        let triple = "x86_64-unknown-linux-gnu";
        let library = host_library("host", "c/host.c");
        let shared = typednative_shared_path("lib", triple);
        let host = TypednativeHost {
            library: &library,
            links: vec![],
            target: "lib".into(),
            root: PathBuf::from("src/lib.tn"),
            shared: shared.clone(),
            import: shared.clone(),
            host: executable_path(&library, triple),
        };
        let action = host_link_action(&host, triple);
        assert!(action.inputs.contains(&ActionInput::File(shared)));
        for arg in ["-l:lib.so", "-Wl,-rpath,$ORIGIN"] {
            assert!(action.args.contains(&ActionArg::Literal(arg.into())));
        }
    }

    #[test]
    fn a_depfile_lists_every_prerequisite_including_continuations() {
        let text = "target/c/helpers/c/answer.c.o: c/answer.c c/helper.h \\\n c/nested/deep.h\n";
        let deps = parse_depfile(text);
        assert_eq!(
            deps,
            vec![
                PathBuf::from("c/answer.c"),
                PathBuf::from("c/helper.h"),
                PathBuf::from("c/nested/deep.h"),
            ]
        );
    }

    #[test]
    fn a_windows_depfile_keeps_its_backslash_separators() {
        // Measured: clang on x86_64-pc-windows-msvc writes `c\helper.h`, and
        // reading that backslash as an escape produced `chelper.h`.
        let text = "target\\c\\helpers\\c\\answer.c.o: c\\answer.c c\\helper.h\n";
        assert_eq!(
            parse_depfile(text),
            vec![PathBuf::from("c\\answer.c"), PathBuf::from("c\\helper.h"),]
        );
    }

    #[test]
    fn a_depfile_unescapes_a_space_in_a_path() {
        let text = "obj: c/my\\ file.h\n";
        assert_eq!(parse_depfile(text), vec![PathBuf::from("c/my file.h")]);
    }

    #[test]
    fn a_depfile_without_prerequisites_is_empty() {
        assert!(parse_depfile("obj:\n").is_empty());
    }
}
