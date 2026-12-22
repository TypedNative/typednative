//! Phase 44 increment 9: build-action execution and the local action cache.
//!
//! Increment 5 froze the `ActionGraph`, its `ActionKey`, and its
//! hermeticity classification without executing anything (design §44, §90).
//! This module performs the **execution** half for `tn build`/`tn run` only:
//! each declared action is either reused from a content-addressed local cache
//! keyed by its deterministic [`ActionKey`](crate::actions::ActionKey) or run
//! through an [`ActionExecutor`]. `tn check` never reaches this code, so it
//! still executes nothing and writes nothing.
//!
//! A successful action records `(product, action, key)` in the
//! [`GenerationState`] for every `GeneratedSource` product the action produces,
//! so the next [`crate::roots`] finalization marks the generated namespace root
//! visible (design §67.1). Cache IO is best-effort: a miss re-runs the action,
//! and no cache failure can fail a build. HOST `build.tn` compilation and
//! build-dependency tools are still deferred: a build-dependency tool reports
//! **E4410** rather than being invoked.

use std::path::{Path, PathBuf};
use std::process::Command;

use diag::Diagnostic;

use pkg::graph::{PackageData, PackageGraph};

use crate::actions::{ActionArg, ActionGraph, ActionId, ActionInput, BuildAction, ToolRef};
use crate::buildgraph::BuildGraph;
use crate::state::{action_identity, action_state_key, product_state_key, GenerationState};

/// A build action failed to execute (tool missing, nonzero exit, or a declared
/// output was not produced). Added to the frozen E44xx table by Phase 44 §17.
pub const ACTION_EXECUTION_FAILED: &str = "E4433";
/// A build-dependency tool cannot be invoked yet (HOST `build.tn` compilation
/// is deferred).
pub const BUILD_DEPENDENCY_UNAVAILABLE: &str = "E4410";

/// An action declared by a **dependency** package's `build.tn` was not run
/// because dependency actions are disabled unless explicitly allowed
/// (`--allow-dependency-actions`). Added to the E44xx table by Phase 44 §17
/// rev 13.
pub const DEPENDENCY_ACTION_DENIED: &str = "E4434";

/// The cache entry's record of the inputs the tool reported reading
/// (Phase 44 §20.4 item 3). One `path\0hash` line per entry; a hit re-hashes
/// them, so a change in a header the tool actually included invalidates the
/// entry without being part of the `ActionKey`.
const OBSERVED_RECORD: &str = "observed";

/// What an execution pass is permitted to run.
#[derive(Clone, Copy, Debug, Default)]
pub struct ExecutionPolicy {
    /// Run the actions declared by dependency packages (not the root).
    /// Default `false`: a dependency's `build.tn` is code from another party,
    /// and a `system_tool` action is a host process.
    pub allow_dependency_actions: bool,
}

/// The only host variables a child action process receives besides its
/// declared environment inputs: enough to locate and start a tool, nothing that
/// carries credentials or user configuration.
const BASELINE_ENV: &[&str] = &[
    "PATH",
    "PATHEXT",
    "SystemRoot",
    "SYSTEMROOT",
    "ComSpec",
    "COMSPEC",
    "TEMP",
    "TMP",
    "TMPDIR",
    // Phase 44 §20.4 item 5, measured: the `clang` driver finds the MSVC
    // toolchain through `vswhere.exe` under `%ProgramFiles(x86)%`. Without
    // these, a `-shared` link emits `-libpath:lib\amd64` and fails to open
    // `libcmt.lib`; with them it emits the real Visual Studio lib paths. They
    // only locate the host toolchain, which the action's host record already
    // covers, so the environment stays reduced.
    "ProgramFiles",
    "ProgramFiles(x86)",
    "ProgramData",
];

/// The marker written once an action's outputs are fully cached.
const DONE_MARKER: &str = "done";

/// `<digest> <output>` per cached output (A44-09): a hit requires every cached
/// file to still hash to its recorded digest, so a truncated or edited cache
/// entry is a miss instead of a bogus restore.
const OUTPUT_MANIFEST: &str = "outputs";

/// The host state the entry was produced under (A44-03): declared environment
/// values and the system tool's identity. Neither enters the `ActionKey`
/// (design §42), so a hit also requires the recorded state to still match.
const HOST_RECORD: &str = "host";

/// The process arguments of one action (CR-build-03).
///
/// Only a *declared input reference* is expanded: an env input becomes its
/// value (an error when unset) and a file input its package-relative path. A
/// literal argument is passed through verbatim, so a `$`-prefixed literal can
/// never turn into an undeclared host-environment read.
fn expand_args(action: &BuildAction) -> Result<Vec<std::ffi::OsString>, String> {
    let mut out = Vec::with_capacity(action.args.len());
    for arg in &action.args {
        match arg {
            ActionArg::Literal(text) => out.push(text.into()),
            ActionArg::Input(ActionInput::File(path)) => out.push(path.as_os_str().to_os_string()),
            ActionArg::Input(ActionInput::Env(name)) => {
                // The key never embeds the value (design §42), but the process
                // needs it; the child only receives the declared inputs (see
                // the baseline env above).
                match std::env::var_os(name.as_ref() as &str) {
                    Some(value) => out.push(value),
                    None => {
                        return Err(format!(
                            "declared environment input `{}` is not set",
                            name.as_ref()
                        ))
                    }
                }
            }
        }
    }
    Ok(out)
}

/// What one execution pass did, plus any diagnostics.
#[derive(Default)]
pub struct ExecuteResult {
    /// Actions whose tool ran this pass.
    pub executed: Vec<ActionId>,
    /// Actions satisfied from the local cache this pass.
    pub reused: Vec<ActionId>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Runs one action against the host. Implementations own tool resolution and
/// process invocation; the orchestration in [`run`] owns the cache and the
/// generation state, so a test double can cover those without a real tool.
pub trait ActionExecutor {
    fn run(&mut self, action: &BuildAction, package: &PackageData) -> Result<(), String>;
}

/// The default executor: a `System` tool is resolved from `PATH` and run with
/// the package root as its working directory. A `BuildDependency` tool is
/// deferred (**E4410**).
pub struct ProcessExecutor;

impl ActionExecutor for ProcessExecutor {
    fn run(&mut self, action: &BuildAction, package: &PackageData) -> Result<(), String> {
        let ToolRef::System { name } = &action.tool else {
            // SPEC-GAP: phase-44 §17 rev 10 — the spec requires `build.tn` to be
            // compiled/evaluated for HOST before a build-dependency tool can be
            // invoked. That compilation is still deferred, so the conservative
            // interpretation is an explicit E4410 rather than invoking an
            // unbuilt tool. (delivery report G11.)
            return Err(
                "build-dependency tools require HOST build.tn compilation, which is not \
                 implemented yet (E4410)"
                    .to_string(),
            );
        };
        let mut command = Command::new(name);
        command.current_dir(&package.root);
        // Hermeticity (Phase 44 §17 rev 13): the child sees the baseline needed
        // to start a tool plus the environment inputs the action declared with
        // `b.env(...)` — not the whole host environment.
        command.env_clear();
        for variable in BASELINE_ENV {
            if let Some(value) = std::env::var_os(variable) {
                command.env(variable, value);
            }
        }
        for input in &action.env {
            if let Some(value) = std::env::var_os(input.name.as_ref() as &str) {
                command.env(input.name.as_ref() as &str, value);
            }
        }
        command.args(expand_args(action)?);
        let output = command
            .output()
            .map_err(|error| format!("cannot run system tool `{name}`: {error}"))?;
        if output.status.success() {
            Ok(())
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            Err(format!(
                "system tool `{name}` exited with {}: {}",
                output.status,
                stderr.trim()
            ))
        }
    }
}

/// Executes every action of `actions`, reusing `cache` where the key matches
/// and recording produced products in `state`. Returns the executed/reused ids
/// and any diagnostics; state is only recorded for actions that succeeded.
pub fn run(
    packages: &PackageGraph,
    build_graph: &BuildGraph,
    actions: &ActionGraph,
    cache: &Path,
    state: &mut GenerationState,
    executor: &mut dyn ActionExecutor,
    policy: &ExecutionPolicy,
) -> ExecuteResult {
    let mut result = ExecuteResult::default();
    if actions.actions().is_empty() {
        return result;
    }
    let _ = std::fs::create_dir_all(cache);
    // Actions run in dependency order (an action whose declared input is another
    // action's declared output runs after its producer), so a consumer never
    // folds an `unresolved` input into its key or caches a bogus output before
    // the producer exists (design §42/§101, invariant 3). Independent actions
    // keep declaration order.
    let order = actions.execution_order();
    for id in order {
        let action = &actions.actions()[id.0 as usize];
        let package = packages.get(action.package);
        // A dependency's action is a host process declared by another party.
        // It is never run (not even from cache) unless explicitly allowed.
        if action.package != packages.root() && !policy.allow_dependency_actions {
            result
                .diagnostics
                .push(dependency_action_denied(action, package));
            continue;
        }
        let dir = cache.join(key_hex(action));
        if dir.join(DONE_MARKER).is_file()
            && outputs_cached(&dir, &action.outputs)
            && host_state_matches(&dir, action)
            && observed_state_matches(&dir, action, package)
        {
            if let Err(message) = restore_outputs(package, &dir, &action.outputs) {
                result.diagnostics.push(execution_error(action, message));
                continue;
            }
            record(build_graph, packages, state, action);
            result.reused.push(action.id);
            continue;
        }
        // A declared output's directory is the executor's to prepare: the tool
        // is handed paths, not a directory tree. A C compile writes its object
        // under `target/c/<library>/...`, which may not exist yet
        // (Phase 44 §20.4 item 1).
        for output in &action.outputs {
            if let Some(parent) = package.root.join(output).parent() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        match executor.run(action, package) {
            Ok(()) => {
                // The marker is removed first: a re-run replaces an entry that
                // missed because the host changed, and a half-written entry must
                // never look complete.
                let _ = std::fs::remove_file(dir.join(DONE_MARKER));
                if let Err(message) = store_outputs(package, &dir, &action.outputs) {
                    result.diagnostics.push(execution_error(action, message));
                    continue;
                }
                let _ = std::fs::create_dir_all(&dir);
                record_observed(&dir, action, package);
                let _ = std::fs::write(dir.join(HOST_RECORD), host_state(action));
                let _ = std::fs::write(dir.join(DONE_MARKER), b"");
                record(build_graph, packages, state, action);
                result.executed.push(action.id);
            }
            Err(message) => {
                let code = if matches!(action.tool, ToolRef::BuildDependency { .. }) {
                    BUILD_DEPENDENCY_UNAVAILABLE
                } else {
                    ACTION_EXECUTION_FAILED
                };
                // Phase 44 §20.4 item 4: a C compile names its library and file
                // under E4437 and carries the compiler's own text.
                let (code, message) = match &action.failure {
                    Some(failure) => (failure.code, format!("{}: {message}", failure.subject)),
                    None => (code, message),
                };
                result
                    .diagnostics
                    .push(execution_error_code(code, action, message));
            }
        }
    }
    result
}

/// Records every `GeneratedSource` product the action produces as current.
fn record(
    build_graph: &BuildGraph,
    packages: &PackageGraph,
    state: &mut GenerationState,
    action: &BuildAction,
) {
    let identity = action_identity(packages.get(action.package), action);
    for product in build_graph.products() {
        if product.produced_by == Some(action.id) {
            state.record(
                &product_state_key(product.kind, &identity),
                &action_state_key(&identity),
                &action.key.0,
            );
        }
    }
}

/// The cache directory name for one action: its key without the `sha256:`
/// domain prefix.
fn key_hex(action: &BuildAction) -> &str {
    action
        .key
        .0
        .strip_prefix("sha256:")
        .unwrap_or(&action.key.0)
}

fn cached_output_path(dir: &Path, output: &Path) -> PathBuf {
    dir.join("out").join(portable(output))
}

fn outputs_cached(dir: &Path, outputs: &[PathBuf]) -> bool {
    let Ok(manifest) = std::fs::read_to_string(dir.join(OUTPUT_MANIFEST)) else {
        return false;
    };
    outputs.iter().all(|output| {
        let Some(digest) = manifest
            .lines()
            .find_map(|line| line.strip_suffix(&format!(" {}", portable(output))))
        else {
            return false;
        };
        std::fs::read(cached_output_path(dir, output))
            .is_ok_and(|bytes| span::hash::file_hash(&bytes) == digest)
    })
}

fn store_outputs(package: &PackageData, dir: &Path, outputs: &[PathBuf]) -> Result<(), String> {
    let mut manifest = String::new();
    for output in outputs {
        let source = package.root.join(output);
        let bytes = std::fs::read(&source)
            .map_err(|error| format!("action did not produce `{}`: {error}", output.display()))?;
        let cached = cached_output_path(dir, output);
        if let Some(parent) = cached.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        std::fs::write(&cached, &bytes).map_err(|error| error.to_string())?;
        manifest.push_str(&format!(
            "{} {}
",
            span::hash::file_hash(&bytes),
            portable(output)
        ));
    }
    std::fs::write(dir.join(OUTPUT_MANIFEST), manifest).map_err(|error| error.to_string())
}

/// Whether the entry's recorded host state is the current one (A44-03). An
/// entry without a record (written before it existed) does not match.
/// Whether the inputs the tool reported reading still have the bytes they had
/// when the entry was recorded (Phase 44 §20.4 item 3). An action that declares
/// no dependency file has no observed inputs, so it matches trivially; one that
/// does matches only when the record exists and every entry still hashes the
/// same, so a missing or unreadable dependency file is a permanent miss rather
/// than a blind reuse.
///
/// **The stat witness (2026-11-17, measured).** Re-reading and hashing every
/// observed header on every build cost 1.9 s of a 3.7 s warm build on the
/// raylib project (420 files, each open paying the host's filter-driver cost),
/// while hashing the same bytes took 0.1 s. Each record line therefore also
/// carries the length and modification time the file had when its hash was
/// recorded: a file whose size and mtime still match is accepted **without
/// being read**, and anything else is hashed as before. The trade-off is the
/// one every stat-based build system makes: a content change that preserves
/// both the size and the modification time is not detected. A record without
/// the witness (an older entry) simply misses once and is rewritten.
fn observed_state_matches(dir: &Path, action: &BuildAction, package: &PackageData) -> bool {
    if action.observed.is_none() {
        return true;
    }
    let Ok(record) = std::fs::read_to_string(dir.join(OBSERVED_RECORD)) else {
        return false;
    };
    if record.is_empty() {
        // Only `record_observed` writes this file, and it never writes an empty
        // one: an empty record would claim "no observed inputs" for an action
        // whose tool does report them.
        return false;
    }
    for line in record.lines() {
        let mut fields = line.split('\0');
        let (Some(path), Some(hash), Some(size), Some(mtime), None) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        ) else {
            return false;
        };
        let absolute = package.root.join(path);
        let Ok(metadata) = std::fs::metadata(&absolute) else {
            return false;
        };
        if metadata.len().to_string() == size && mtime == mtime_nanos(&metadata) {
            continue;
        }
        let Ok(bytes) = std::fs::read(&absolute) else {
            return false;
        };
        if span::hash::file_hash(&bytes) != hash {
            return false;
        }
    }
    true
}

/// The modification time the observed record carries, as nanoseconds since the
/// Unix epoch, or `-` when the host does not report one (then the entry never
/// takes the stat fast path and is hashed).
fn mtime_nanos(metadata: &std::fs::Metadata) -> String {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or_else(|| "-".to_string(), |elapsed| elapsed.as_nanos().to_string())
}

/// Records the inputs the tool reported reading, from its dependency file. No
/// record is written when the file is absent, so the entry cannot be reused
/// blindly (see `observed_state_matches`).
fn record_observed(dir: &Path, action: &BuildAction, package: &PackageData) {
    let Some(depfile) = &action.observed else {
        return;
    };
    let Ok(text) = std::fs::read_to_string(package.root.join(depfile)) else {
        let _ = std::fs::remove_file(dir.join(OBSERVED_RECORD));
        return;
    };
    let mut record = String::new();
    for path in crate::cbuild::parse_depfile(&text) {
        // Every prerequisite must be hashable. If one is not (deleted, or a
        // path that does not resolve), no record is written and the entry is a
        // permanent miss rather than a blind reuse.
        let absolute = package.root.join(&path);
        let Ok(bytes) = std::fs::read(&absolute) else {
            let _ = std::fs::remove_file(dir.join(OBSERVED_RECORD));
            return;
        };
        let Ok(metadata) = std::fs::metadata(&absolute) else {
            let _ = std::fs::remove_file(dir.join(OBSERVED_RECORD));
            return;
        };
        record.push_str(&portable(&path));
        record.push('\0');
        record.push_str(&span::hash::file_hash(&bytes));
        record.push('\0');
        record.push_str(&metadata.len().to_string());
        record.push('\0');
        record.push_str(&mtime_nanos(&metadata));
        record.push('\n');
    }
    let _ = std::fs::write(dir.join(OBSERVED_RECORD), record);
}

fn host_state_matches(dir: &Path, action: &BuildAction) -> bool {
    std::fs::read_to_string(dir.join(HOST_RECORD)).is_ok_and(|text| text == host_state(action))
}

/// A digest of the host state the action's result depends on but its key does
/// not carry: each declared environment input's value (hashed, so a secret is
/// never written to the cache) and a system tool's resolved file.
fn host_state(action: &BuildAction) -> String {
    let mut state = String::new();
    for input in &action.env {
        let name = input.name.as_ref() as &str;
        let value = std::env::var_os(name)
            .map(|value| span::hash::file_hash(value.to_string_lossy().as_bytes()))
            .unwrap_or_else(|| "unset".to_string());
        state.push_str(&format!(
            "env {name}={value}
"
        ));
    }
    if let ToolRef::System { name } = &action.tool {
        state.push_str(&format!(
            "tool {name}={}
",
            tool_identity(name)
        ));
    }
    span::hash::file_hash(state.as_bytes())
}

/// The resolved path, size and modification time of a system tool, the same
/// lookup `Command` performs.
///
/// shortcut: size + mtime, not a content hash, so a tool replaced in place by a
/// same-size file with the same timestamp is not noticed; hash the file if that
/// ever matters.
fn tool_identity(name: &str) -> String {
    let mut candidates = Vec::new();
    let has_separator = name.contains(['/', '\\']);
    let extensions: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".EXE;.CMD;.BAT".to_string())
            .split(';')
            .map(str::to_string)
            .collect()
    } else {
        Vec::new()
    };
    let mut push = |base: PathBuf| {
        candidates.push(base.clone());
        for extension in &extensions {
            let mut with = base.clone().into_os_string();
            with.push(extension);
            candidates.push(PathBuf::from(with));
        }
    };
    if has_separator {
        push(PathBuf::from(name));
    } else if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            push(dir.join(name));
        }
    }
    for candidate in candidates {
        if let Ok(meta) = std::fs::metadata(&candidate) {
            if meta.is_file() {
                let modified = meta
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |elapsed| elapsed.as_nanos());
                return format!("{}|{}|{modified}", candidate.display(), meta.len());
            }
        }
    }
    "unresolved".to_string()
}

fn restore_outputs(package: &PackageData, dir: &Path, outputs: &[PathBuf]) -> Result<(), String> {
    for output in outputs {
        let cached = cached_output_path(dir, output);
        let bytes = std::fs::read(&cached).map_err(|error| {
            format!(
                "cached output `{}` is unreadable: {error}",
                output.display()
            )
        })?;
        let target = package.root.join(output);
        let same = std::fs::read(&target)
            .map(|existing| existing == bytes)
            .unwrap_or(false);
        if !same {
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
            }
            std::fs::write(&target, bytes).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

fn execution_error(action: &BuildAction, message: impl Into<String>) -> Diagnostic {
    execution_error_code(ACTION_EXECUTION_FAILED, action, message)
}

fn dependency_action_denied(action: &BuildAction, package: &PackageData) -> Diagnostic {
    let tool = match &action.tool {
        ToolRef::System { name } => format!("system tool `{name}`"),
        _ => "a build-dependency tool".to_string(),
    };
    Diagnostic::error(
        DEPENDENCY_ACTION_DENIED,
        format!(
            "build action {} of dependency `{}` would run {tool}, but actions declared by \
             dependencies are not run by default",
            action.id.0, package.metadata.name
        ),
    )
    .with_primary(action.span, "declared by the dependency's build.tn")
    .with_note(Diagnostic::note(
        "pass --allow-dependency-actions to `tn build`/`tn run` to trust and run it",
    ))
}

fn execution_error_code(
    code: &str,
    action: &BuildAction,
    message: impl Into<String>,
) -> Diagnostic {
    Diagnostic::error(
        code,
        format!("build action {} failed: {}", action.id.0, message.into()),
    )
    .with_primary(action.span, "action declared here")
    .with_note(Diagnostic::note(
        "actions run only for `tn build`/`tn run`; `tn check` executes nothing",
    ))
}

/// A `/`-separated relative path so cache entries do not depend on the host
/// separator.
fn portable(path: &Path) -> String {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::{ActionConfig, ActionInput, DeclaredAction, ExecutionConstraint};
    use crate::buildgraph::{CustomNamespaceRoot, CustomRootProvider, CustomTarget, TargetKind};
    use span::{SourceId, SourceMap, Span};
    use std::collections::HashMap;
    use std::fs;

    const MANIFEST: &str = r#"{ "name": "app", "version": "0.1.0" }"#;

    fn tree(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("target")
            .join("tn_tests")
            .join("phase44_execute")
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
        actions: ActionGraph,
        build_graph: BuildGraph,
        cache: PathBuf,
    }

    fn fixture(name: &str) -> Fixture {
        fixture_with(name, Vec::new())
    }

    fn fixture_with(name: &str, extra_inputs: Vec<ActionInput>) -> Fixture {
        let dir = tree(
            name,
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                ("app/schema/api.json", "{}\n"),
            ],
        );
        let root_file = dir.join("app").join("src").join("main.tn");
        let mut sm = SourceMap::new();
        let packages = pkg::resolve(&mut sm, &root_file.to_string_lossy(), false).graph;
        let declared = DeclaredAction {
            span: Span::new(SourceId(0), span::BytePos(0), span::BytePos(0)),
            tool: ToolRef::System {
                name: "gen".to_string(),
            },
            inputs: std::iter::once(crate::actions::ActionInput::File(PathBuf::from(
                "schema/api.json",
            )))
            .chain(extra_inputs)
            .collect(),
            outputs: vec![PathBuf::from("generated/types.tn")],
            args: Vec::new(),
            execution: ExecutionConstraint::Host,
            failure: None,
            observed: None,
        };
        let mut declared_actions = HashMap::new();
        declared_actions.insert(packages.root(), vec![declared]);
        let actions = crate::actions::build(
            &packages,
            &declared_actions,
            &ActionConfig::default(),
            false,
        )
        .graph;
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
        let build_graph = crate::buildgraph::lower_with(&packages, &custom, &actions);
        let cache = dir.join("cache");
        Fixture {
            packages,
            actions,
            build_graph,
            cache,
        }
    }

    /// Writes each declared output; counts invocations.
    #[derive(Default)]
    struct FakeExecutor {
        runs: usize,
        fail: bool,
    }

    impl ActionExecutor for FakeExecutor {
        fn run(&mut self, action: &BuildAction, package: &PackageData) -> Result<(), String> {
            self.runs += 1;
            if self.fail {
                return Err("fake tool failed".to_string());
            }
            for output in &action.outputs {
                let path = package.root.join(output);
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent).unwrap();
                }
                fs::write(&path, format!("generated by action {}", action.id.0)).unwrap();
            }
            Ok(())
        }
    }

    #[test]
    fn execution_records_state_and_writes_outputs() {
        let fixture = fixture("run");
        let mut executor = FakeExecutor::default();
        let mut state = GenerationState::new();
        let result = run(
            &fixture.packages,
            &fixture.build_graph,
            &fixture.actions,
            &fixture.cache,
            &mut state,
            &mut executor,
            &ExecutionPolicy::default(),
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        assert_eq!(result.executed, vec![ActionId(0)]);
        assert_eq!(executor.runs, 1);
        let action = &fixture.actions.actions()[0];
        let identity = crate::state::action_identity(fixture.packages.get(action.package), action);
        assert!(state.is_current(
            &product_state_key(crate::buildgraph::ProductKind::GeneratedSource, &identity),
            &action_state_key(&identity),
            &action.key.0
        ));
        assert!(fixture
            .packages
            .get(fixture.packages.root())
            .root
            .join("generated/types.tn")
            .is_file());
    }

    #[test]
    fn second_pass_reuses_the_cache_without_running() {
        let fixture = fixture("hit");
        let mut first = FakeExecutor::default();
        let mut state = GenerationState::new();
        run(
            &fixture.packages,
            &fixture.build_graph,
            &fixture.actions,
            &fixture.cache,
            &mut state,
            &mut first,
            &ExecutionPolicy::default(),
        );
        assert_eq!(first.runs, 1);

        let mut second = FakeExecutor::default();
        let mut state = GenerationState::new();
        let result = run(
            &fixture.packages,
            &fixture.build_graph,
            &fixture.actions,
            &fixture.cache,
            &mut state,
            &mut second,
            &ExecutionPolicy::default(),
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        assert_eq!(result.reused, vec![ActionId(0)]);
        assert_eq!(second.runs, 0, "a cache hit must not run the tool");
    }

    fn pass(fixture: &Fixture, executor: &mut FakeExecutor) -> ExecuteResult {
        run(
            &fixture.packages,
            &fixture.build_graph,
            &fixture.actions,
            &fixture.cache,
            &mut GenerationState::new(),
            executor,
            &ExecutionPolicy::default(),
        )
    }

    fn cached_output(fixture: &Fixture) -> PathBuf {
        let hex = key_hex(&fixture.actions.actions()[0]).to_string();
        fixture
            .cache
            .join(hex)
            .join("out")
            .join("generated")
            .join("types.tn")
    }

    /// A44-09: a cache entry whose file no longer hashes to its recorded digest
    /// is a miss, not a restore of the damaged bytes.
    #[test]
    fn a_corrupted_cache_entry_is_a_miss() {
        let fixture = fixture("corrupt");
        pass(&fixture, &mut FakeExecutor::default());
        let cached = cached_output(&fixture);
        fs::write(&cached, "tampered").unwrap();

        let mut second = FakeExecutor::default();
        let result = pass(&fixture, &mut second);
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        assert_eq!(second.runs, 1, "the damaged entry re-runs the action");
        assert_eq!(result.executed, vec![ActionId(0)]);
        assert_ne!(fs::read_to_string(&cached).unwrap(), "tampered");

        let mut third = FakeExecutor::default();
        pass(&fixture, &mut third);
        assert_eq!(third.runs, 0, "the rewritten entry is a hit again");
    }

    /// A44-09: an entry written before digests existed has no manifest and
    /// cannot be trusted.
    #[test]
    fn an_entry_without_a_manifest_is_a_miss() {
        let fixture = fixture("no_manifest");
        pass(&fixture, &mut FakeExecutor::default());
        let manifest = cached_output(&fixture)
            .ancestors()
            .find(|dir| dir.join(OUTPUT_MANIFEST).is_file())
            .unwrap()
            .join(OUTPUT_MANIFEST);
        fs::remove_file(manifest).unwrap();
        let mut second = FakeExecutor::default();
        pass(&fixture, &mut second);
        assert_eq!(second.runs, 1);
    }

    /// A44-03: the key never carries an environment value (design §42), so the
    /// entry's recorded host state is what notices the change.
    #[test]
    fn a_changed_environment_value_is_a_miss() {
        let var = "TN_TEST_A44_03_ENV";
        let fixture = fixture_with("env_value", vec![ActionInput::Env(symbol::sym(var))]);
        std::env::set_var(var, "one");
        let mut first = FakeExecutor::default();
        pass(&fixture, &mut first);
        assert_eq!(first.runs, 1);

        let mut same = FakeExecutor::default();
        pass(&fixture, &mut same);
        assert_eq!(same.runs, 0, "an unchanged value is still a hit");

        std::env::set_var(var, "two");
        let mut changed = FakeExecutor::default();
        pass(&fixture, &mut changed);
        assert_eq!(changed.runs, 1, "a new value re-runs the action");

        std::env::remove_var(var);
        let mut unset = FakeExecutor::default();
        pass(&fixture, &mut unset);
        assert_eq!(unset.runs, 1, "an unset variable is a different state");
    }

    /// A44-03: the record holds a digest, so the value itself never reaches the cache.
    #[test]
    fn the_host_record_never_holds_an_environment_value() {
        let var = "TN_TEST_A44_03_SECRET";
        let fixture = fixture_with("env_secret", vec![ActionInput::Env(symbol::sym(var))]);
        std::env::set_var(var, "hunter2-secret-value");
        pass(&fixture, &mut FakeExecutor::default());
        let dir = key_hex(&fixture.actions.actions()[0]).to_string();
        let record = fs::read_to_string(fixture.cache.join(dir).join(HOST_RECORD)).unwrap();
        assert!(!record.contains("hunter2"), "{record}");
        std::env::remove_var(var);
    }

    /// A44-03: a system tool's identity is its resolved file, so replacing the
    /// tool on `PATH` changes the host state.
    #[test]
    fn a_system_tool_replaced_on_path_changes_the_host_state() {
        let dir = tree("tool_identity", &[("bin/probe-tool", "one")]);
        let tool = dir.join("bin").join("probe-tool");
        let name = tool.to_string_lossy().into_owned();
        let before = tool_identity(&name);
        assert!(before.contains("probe-tool"), "{before}");
        fs::write(&tool, "a longer replacement").unwrap();
        assert_ne!(tool_identity(&name), before);
        assert_eq!(tool_identity("tn-no-such-tool-anywhere"), "unresolved");
    }

    #[test]
    fn cache_hit_restores_a_deleted_output() {
        let fixture = fixture("restore");
        let mut first = FakeExecutor::default();
        let mut state = GenerationState::new();
        run(
            &fixture.packages,
            &fixture.build_graph,
            &fixture.actions,
            &fixture.cache,
            &mut state,
            &mut first,
            &ExecutionPolicy::default(),
        );
        let output = fixture
            .packages
            .get(fixture.packages.root())
            .root
            .join("generated/types.tn");
        fs::remove_file(&output).unwrap();

        let mut second = FakeExecutor::default();
        let result = run(
            &fixture.packages,
            &fixture.build_graph,
            &fixture.actions,
            &fixture.cache,
            &mut state,
            &mut second,
            &ExecutionPolicy::default(),
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        assert_eq!(second.runs, 0);
        assert!(output.is_file(), "the cached output is restored");
    }

    #[test]
    fn changed_input_content_invalidates_the_key_and_reruns() {
        let fixture = fixture("invalidate");
        let mut first = FakeExecutor::default();
        let mut state = GenerationState::new();
        run(
            &fixture.packages,
            &fixture.build_graph,
            &fixture.actions,
            &fixture.cache,
            &mut state,
            &mut first,
            &ExecutionPolicy::default(),
        );
        assert_eq!(first.runs, 1);

        // Rewrite the declared input, re-resolve, and rebuild the graph so the
        // ActionKey folds in the new content hash.
        let package = fixture.packages.get(fixture.packages.root());
        fs::write(package.root.join("schema/api.json"), "{ \"v\": 2 }\n").unwrap();
        let mut sm = SourceMap::new();
        let packages = pkg::resolve(
            &mut sm,
            &package.root.join("src/main.tn").to_string_lossy(),
            false,
        )
        .graph;
        let declared = DeclaredAction {
            span: Span::new(SourceId(0), span::BytePos(0), span::BytePos(0)),
            tool: ToolRef::System {
                name: "gen".to_string(),
            },
            inputs: vec![crate::actions::ActionInput::File(PathBuf::from(
                "schema/api.json",
            ))],
            outputs: vec![PathBuf::from("generated/types.tn")],
            args: Vec::new(),
            execution: ExecutionConstraint::Host,
            failure: None,
            observed: None,
        };
        let mut declared_actions = HashMap::new();
        declared_actions.insert(packages.root(), vec![declared]);
        let actions = crate::actions::build(
            &packages,
            &declared_actions,
            &ActionConfig::default(),
            false,
        )
        .graph;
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
        let build_graph = crate::buildgraph::lower_with(&packages, &custom, &actions);
        assert_ne!(fixture.actions.actions()[0].key, actions.actions()[0].key);

        let mut second = FakeExecutor::default();
        let mut state = GenerationState::new();
        let result = run(
            &packages,
            &build_graph,
            &actions,
            &fixture.cache,
            &mut state,
            &mut second,
            &ExecutionPolicy::default(),
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        assert_eq!(second.runs, 1, "a changed input must re-run the action");
    }

    #[test]
    fn failed_execution_reports_e4433_and_records_nothing() {
        let fixture = fixture("failure");
        let mut executor = FakeExecutor {
            fail: true,
            runs: 0,
        };
        let mut state = GenerationState::new();
        let result = run(
            &fixture.packages,
            &fixture.build_graph,
            &fixture.actions,
            &fixture.cache,
            &mut state,
            &mut executor,
            &ExecutionPolicy::default(),
        );
        assert_eq!(result.diagnostics.len(), 1);
        assert_eq!(result.diagnostics[0].code, ACTION_EXECUTION_FAILED);
        assert!(result.executed.is_empty());
        let action = &fixture.actions.actions()[0];
        let identity = crate::state::action_identity(fixture.packages.get(action.package), action);
        assert!(state
            .key_of(
                &product_state_key(crate::buildgraph::ProductKind::GeneratedSource, &identity),
                &action_state_key(&identity)
            )
            .is_none());
    }

    /// CR-build-03: a literal `$NAME` argument is *not* rewritten from the
    /// host environment; only a declared `b.env(...)` input is expanded, and an
    /// unset declared input is an error.
    #[test]
    fn literal_dollar_arguments_are_not_expanded() {
        std::env::set_var("TN_BUILD03_PROBE", "leaked");
        let mut action = BuildAction {
            id: ActionId(0),
            package: pkg::graph::PackageId(0),
            tool: ToolRef::System {
                name: "gen".to_string(),
            },
            inputs: Vec::new(),
            outputs: Vec::new(),
            args: vec![
                // Exactly `$NAME` is the case the old executor rewrote; a
                // literal that merely starts with `$` was already safe.
                ActionArg::Literal("$TN_BUILD03_PROBE".to_string()),
                ActionArg::Literal("$TN_BUILD03_PROBE/x".to_string()),
                ActionArg::Input(ActionInput::Env(symbol::sym("TN_BUILD03_PROBE"))),
                ActionArg::Input(ActionInput::File(PathBuf::from("schema/api.json"))),
            ],
            env: Vec::new(),
            execution: ExecutionConstraint::Host,
            hermeticity: crate::actions::Hermeticity::Hermetic,
            key: crate::actions::ActionKey("sha256:test".to_string()),
            span: Span::new(SourceId(0), span::BytePos(0), span::BytePos(0)),
            failure: None,
            observed: None,
        };
        let args = expand_args(&action).expect("expand");
        assert_eq!(
            args,
            vec![
                std::ffi::OsString::from("$TN_BUILD03_PROBE"),
                std::ffi::OsString::from("$TN_BUILD03_PROBE/x"),
                std::ffi::OsString::from("leaked"),
                std::ffi::OsString::from("schema/api.json"),
            ]
        );

        std::env::remove_var("TN_BUILD03_MISSING");
        action.args = vec![ActionArg::Input(ActionInput::Env(symbol::sym(
            "TN_BUILD03_MISSING",
        )))];
        let error = expand_args(&action).expect_err("unset declared input");
        assert!(error.contains("not set"), "{error}");
        std::env::remove_var("TN_BUILD03_PROBE");
    }

    #[test]
    fn process_executor_defers_build_dependency_tools_with_e4410() {
        let fixture = fixture("build_dep");
        let package = fixture.packages.get(fixture.packages.root());
        let action = BuildAction {
            id: ActionId(0),
            package: fixture.packages.root(),
            tool: ToolRef::BuildDependency {
                package: fixture.packages.root(),
                tool: "shaderc".to_string(),
            },
            inputs: Vec::new(),
            outputs: Vec::new(),
            args: Vec::new(),
            env: Vec::new(),
            execution: ExecutionConstraint::Host,
            hermeticity: crate::actions::Hermeticity::Hermetic,
            key: crate::actions::ActionKey("sha256:test".to_string()),
            span: Span::new(SourceId(0), span::BytePos(0), span::BytePos(0)),
            failure: None,
            observed: None,
        };
        let error = ProcessExecutor.run(&action, package).unwrap_err();
        assert!(error.contains("E4410"), "{error}");
    }

    /// Two declared actions in one package: the consumer (declared first, id 0)
    /// declares the producer's output (`generated/a.tn`) as its input, so the
    /// declared order contradicts the dependency order.
    fn chained_fixture(name: &str) -> Fixture {
        let dir = tree(
            name,
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                ("app/schema/api.json", "{}\n"),
            ],
        );
        let root_file = dir.join("app").join("src").join("main.tn");
        let mut sm = SourceMap::new();
        let packages = pkg::resolve(&mut sm, &root_file.to_string_lossy(), false).graph;
        let span = Span::new(SourceId(0), span::BytePos(0), span::BytePos(0));
        let tool = ToolRef::System {
            name: "gen".to_string(),
        };
        // id 0: consumes the producer's output.
        let consumer = DeclaredAction {
            span,
            tool: tool.clone(),
            inputs: vec![ActionInput::File(PathBuf::from("generated/a.tn"))],
            outputs: vec![PathBuf::from("generated/b.tn")],
            args: Vec::new(),
            execution: ExecutionConstraint::Host,
            failure: None,
            observed: None,
        };
        // id 1: produces the consumer's input.
        let producer = DeclaredAction {
            span,
            tool,
            inputs: vec![ActionInput::File(PathBuf::from("schema/api.json"))],
            outputs: vec![PathBuf::from("generated/a.tn")],
            args: Vec::new(),
            execution: ExecutionConstraint::Host,
            failure: None,
            observed: None,
        };
        let mut declared_actions = HashMap::new();
        declared_actions.insert(packages.root(), vec![consumer, producer]);
        let actions = crate::actions::build(
            &packages,
            &declared_actions,
            &ActionConfig::default(),
            false,
        )
        .graph;
        let build_graph = crate::buildgraph::lower(&packages);
        let cache = dir.join("cache");
        Fixture {
            packages,
            actions,
            build_graph,
            cache,
        }
    }

    /// Records the ids of the actions whose tool ran, in run order.
    #[derive(Default)]
    struct OrderExecutor {
        order: Vec<ActionId>,
    }

    impl ActionExecutor for OrderExecutor {
        fn run(&mut self, action: &BuildAction, package: &PackageData) -> Result<(), String> {
            self.order.push(action.id);
            for output in &action.outputs {
                let path = package.root.join(output);
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent).unwrap();
                }
                fs::write(&path, format!("generated by action {}", action.id.0)).unwrap();
            }
            Ok(())
        }
    }

    /// An executor that also writes the action's dependency file, as a C
    /// compile does. The header it reports (`c/helper.h`) is **not** a declared
    /// input, so only the observed record can invalidate the entry.
    struct DepfileExecutor {
        runs: usize,
    }

    impl ActionExecutor for DepfileExecutor {
        fn run(&mut self, action: &BuildAction, package: &PackageData) -> Result<(), String> {
            self.runs += 1;
            for output in &action.outputs {
                let path = package.root.join(output);
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent).unwrap();
                }
                fs::write(&path, format!("generated by action {}", action.id.0)).unwrap();
            }
            if let Some(depfile) = &action.observed {
                let path = package.root.join(depfile);
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent).unwrap();
                }
                fs::write(&path, "target/c/helper.o: c/helper.h\n").unwrap();
            }
            Ok(())
        }
    }

    fn observed_fixture(name: &str) -> Fixture {
        let dir = tree(
            name,
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                ("app/c/helper.h", "int helper(void);\n"),
            ],
        );
        let root_file = dir.join("app").join("src").join("main.tn");
        let mut sm = SourceMap::new();
        let packages = pkg::resolve(&mut sm, &root_file.to_string_lossy(), false).graph;
        let declared = DeclaredAction {
            span: Span::new(SourceId(0), span::BytePos(0), span::BytePos(0)),
            tool: ToolRef::System {
                name: "gen".to_string(),
            },
            inputs: vec![ActionInput::File(PathBuf::from("src/main.tn"))],
            outputs: vec![PathBuf::from("target/c/helper.o")],
            args: Vec::new(),
            execution: ExecutionConstraint::Host,
            failure: None,
            observed: Some(PathBuf::from("target/c/helper.o.d")),
        };
        let mut declared_actions = HashMap::new();
        declared_actions.insert(packages.root(), vec![declared]);
        let actions = crate::actions::build(
            &packages,
            &declared_actions,
            &ActionConfig::default(),
            false,
        )
        .graph;
        let build_graph = crate::buildgraph::lower(&packages);
        let cache = dir.join("cache");
        Fixture {
            packages,
            actions,
            build_graph,
            cache,
        }
    }

    #[test]
    fn the_observed_record_carries_a_stat_witness_and_a_second_run_is_a_hit() {
        let fixture = observed_fixture("observed_record");
        let mut executor = DepfileExecutor { runs: 0 };
        let mut state = GenerationState::new();
        let result = run(
            &fixture.packages,
            &fixture.build_graph,
            &fixture.actions,
            &fixture.cache,
            &mut state,
            &mut executor,
            &ExecutionPolicy::default(),
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        assert_eq!(executor.runs, 1);
        let action = &fixture.actions.actions()[0];
        let record = fixture.cache.join(key_hex(action)).join(OBSERVED_RECORD);
        let text = fs::read_to_string(&record).expect("the record is written");
        let fields: Vec<&str> = text
            .lines()
            .next()
            .expect("one entry")
            .split('\0')
            .collect();
        assert_eq!(fields.len(), 4, "path, hash, size, mtime: {text}");
        assert_eq!(fields[0], "c/helper.h");
        assert_eq!(fields[2], "18", "the size of `int helper(void);\n`: {text}");

        let mut again = DepfileExecutor { runs: 0 };
        let mut state = GenerationState::new();
        let result = run(
            &fixture.packages,
            &fixture.build_graph,
            &fixture.actions,
            &fixture.cache,
            &mut state,
            &mut again,
            &ExecutionPolicy::default(),
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        assert_eq!(again.runs, 0, "nothing changed, so the entry is reused");
    }

    #[test]
    fn a_same_size_header_change_still_invalidates_the_entry() {
        let fixture = observed_fixture("observed_same_size");
        let mut executor = DepfileExecutor { runs: 0 };
        let mut state = GenerationState::new();
        let result = run(
            &fixture.packages,
            &fixture.build_graph,
            &fixture.actions,
            &fixture.cache,
            &mut state,
            &mut executor,
            &ExecutionPolicy::default(),
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        assert_eq!(executor.runs, 1);
        // A coarse file-system clock can give the rewrite the same mtime, so the
        // stat witness is made stale on purpose: the point here is that a
        // same-size change is decided by the hash, not by the size.
        let action = &fixture.actions.actions()[0];
        let record_path = fixture.cache.join(key_hex(action)).join(OBSERVED_RECORD);
        let record = fs::read_to_string(&record_path).expect("the record");
        let mut rewritten = String::new();
        for line in record.lines() {
            let mut fields: Vec<&str> = line.split('\0').collect();
            if fields.first() == Some(&"c/helper.h") && fields.len() == 4 {
                fields[3] = "1";
            }
            rewritten.push_str(&fields.join("\0"));
            rewritten.push('\n');
        }
        fs::write(&record_path, rewritten).expect("stale witness");
        // Same length (18), different bytes: the size witness alone is not
        // enough, the hash decides once the stat does not match.
        let header = fixture
            .packages
            .get(fixture.packages.root())
            .root
            .join("c/helper.h");
        fs::write(&header, "int helpei(void);\n").unwrap();
        let mut again = DepfileExecutor { runs: 0 };
        let mut state = GenerationState::new();
        let result = run(
            &fixture.packages,
            &fixture.build_graph,
            &fixture.actions,
            &fixture.cache,
            &mut state,
            &mut again,
            &ExecutionPolicy::default(),
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        assert_eq!(
            again.runs, 1,
            "the changed bytes are re-hashed and rejected"
        );
    }

    /// The measured optimization: an unchanged observed file is not read, so a
    /// file the host locks against reading still matches on its stat witness.
    #[cfg(windows)]
    #[test]
    fn an_unchanged_observed_file_is_not_read() {
        use std::os::windows::fs::OpenOptionsExt;
        let fixture = observed_fixture("observed_unreadable");
        let mut executor = DepfileExecutor { runs: 0 };
        let mut state = GenerationState::new();
        let result = run(
            &fixture.packages,
            &fixture.build_graph,
            &fixture.actions,
            &fixture.cache,
            &mut state,
            &mut executor,
            &ExecutionPolicy::default(),
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        assert_eq!(executor.runs, 1);
        let header = fixture
            .packages
            .get(fixture.packages.root())
            .root
            .join("c/helper.h");
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&header)
            .expect("lock the header");
        let mut again = DepfileExecutor { runs: 0 };
        let mut state = GenerationState::new();
        let result = run(
            &fixture.packages,
            &fixture.build_graph,
            &fixture.actions,
            &fixture.cache,
            &mut state,
            &mut again,
            &ExecutionPolicy::default(),
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        assert_eq!(
            again.runs, 0,
            "a matching stat witness must not read the file"
        );
        drop(lock);
    }

    #[test]
    fn actions_execute_in_dependency_order_not_declaration_order() {
        let fixture = chained_fixture("order");
        let mut executor = OrderExecutor::default();
        let mut state = GenerationState::new();
        let result = run(
            &fixture.packages,
            &fixture.build_graph,
            &fixture.actions,
            &fixture.cache,
            &mut state,
            &mut executor,
            &ExecutionPolicy::default(),
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        // The consumer is declared first (id 0) but consumes the producer's
        // output (id 1), so the producer must run first (design §42/§101,
        // invariant 3). Declaration order would run id 0 first.
        assert_eq!(executor.order, vec![ActionId(1), ActionId(0)]);
        assert_eq!(result.executed, vec![ActionId(1), ActionId(0)]);
    }
}
