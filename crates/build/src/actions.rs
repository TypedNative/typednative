//! Phase 44 increment 5: the declared `ActionGraph` (design §40–§48, §98).
//!
//! Increment 4 evaluates `build.tn` as a straight-line sequence of builder
//! calls. Increment 5 adds the action-related surface (`b.action`, `b.env`,
//! `b.input_file`, `b.system_tool`, `b.build_dependency(...).tool(...)`) and
//! lowers the declared actions into a frozen [`ActionGraph`] alongside the
//! [`crate::buildgraph`] IR. Actions declare their `tool`, `inputs`, `outputs`,
//! `args`, `env`, and `execution` constraint **before** execution (design §40);
//! this stage never executes them (design §44, §90).
//!
//! Validation is deterministic and complete before any execution would occur:
//! action dependency cycles are **E4424**, output collisions are **E4423**,
//! undeclared environment inputs are **E4421**, and undeclared filesystem
//! inputs are **E4422**. Each action is classified `Hermetic`,
//! `HostDependent`, `NetworkDependent`, or `Unknown` (design §43); under
//! `--require-hermetic` a non-hermetic action is **E4428**. Every action gets a
//! deterministic [`ActionKey`] over its tool identity, arguments, input
//! hashes, declared environment, target/host configuration, and the build
//! semantics version (design §42). A real on-disk cache is out of scope; only
//! the cache key is computed, and `check` writes nothing.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use diag::Diagnostic;
use span::Span;
use symbol::Symbol;

use pkg::graph::{PackageData, PackageGraph, PackageId};
use pkg::manifest as digest;

/// The build-semantics version mixed into every [`ActionKey`] (design §42).
pub const ACTION_SEMANTICS_VERSION: u32 = 1;

/// Undeclared build environment input (design §45).
pub const UNDECLARED_ENV_INPUT: &str = "E4421";
/// Undeclared build filesystem input (design §46).
pub const UNDECLARED_FS_INPUT: &str = "E4422";
/// Two actions declare the same output.
pub const ACTION_OUTPUT_COLLISION: &str = "E4423";
/// Action dependency cycle.
pub const ACTION_CYCLE: &str = "E4424";
/// A non-hermetic action rejected under `--require-hermetic` (design §47).
pub const NON_HERMETIC_ACTION: &str = "E4428";
/// An invalid action declaration: no outputs, or an output that names a package
/// source (phase-44 §7, E4432 "invalid or unsupported `build.tn` … invalid
/// path"). P44.5.16: an artifact has at most one producing action, and a source
/// file's producer is its author.
pub const INVALID_ACTION: &str = "E4432";

/// Action identity inside one frozen action graph (design §33, §98).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct ActionId(pub u32);

/// The tool an action invokes (design §47–§48). `System` names a host tool and
/// is host-dependent; `BuildDependency` names a tool provided by a locked build
/// dependency, which stays reproducible when the dependency is content-addressed.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ToolRef {
    System { name: String },
    BuildDependency { package: PackageId, tool: String },
}

/// One declared action input: a package-relative file or an environment
/// variable (design §45–§46).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ActionInput {
    File(PathBuf),
    Env(Symbol),
}

/// One argument of a declared action: a literal string or a reference to a
/// declared input, which the key and dump render as the input's path or env
/// name.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ActionArg {
    Literal(String),
    Input(ActionInput),
}

/// Execution constraints (design §40). Only HOST execution exists so far.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExecutionConstraint {
    Host,
}

/// Hermeticity classification (design §43).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hermeticity {
    Hermetic,
    HostDependent,
    NetworkDependent,
    Unknown,
}

/// How a failed run is reported (Phase 44 §20.4 item 4). A C compile names
/// its library and file under **E4437**; an action without one keeps the
/// generic execution code.
#[derive(Clone, Debug)]
pub struct ActionFailure {
    pub code: &'static str,
    /// What failed, prefixed to the tool's own message ("C library `x`, file
    /// `c/x.c`").
    pub subject: String,
}

/// A declared build action before graph lowering (the restricted evaluator's
/// output). Spans point back into `build.tn` for diagnostics.
#[derive(Clone, Debug)]
pub struct DeclaredAction {
    pub span: Span,
    pub tool: ToolRef,
    pub inputs: Vec<ActionInput>,
    pub outputs: Vec<PathBuf>,
    pub args: Vec<ActionArg>,
    pub execution: ExecutionConstraint,
    /// Phase 44 §20.4 item 4: the code and subject a failed run reports.
    pub failure: Option<ActionFailure>,
    /// Phase 44 §20.4 item 3: a make-style dependency file the tool writes,
    /// listing the inputs it actually read. Its entries are recorded with the
    /// cache entry and re-hashed on a hit, so a change in a private header
    /// revalidates the action without being part of the key.
    pub observed: Option<PathBuf>,
}

/// One declared environment input (design §98).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EnvInput {
    pub name: Symbol,
}

/// The deterministic cache key of one action (design §42).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ActionKey(pub String);

/// One action of the frozen graph (design §98). `inputs` carries the declared
/// filesystem inputs, `env` the declared environment inputs, and `args` the
/// rendered arguments (literal strings plus input references).
#[derive(Clone, Debug)]
pub struct BuildAction {
    pub id: ActionId,
    pub package: PackageId,
    pub tool: ToolRef,
    pub inputs: Vec<PathBuf>,
    pub outputs: Vec<PathBuf>,
    /// The declared arguments, kept structured (CR-build-03): a literal and a
    /// reference to a declared input are different things, and only the latter
    /// is expanded from the host at execution.
    pub args: Vec<ActionArg>,
    pub env: Vec<EnvInput>,
    pub execution: ExecutionConstraint,
    pub hermeticity: Hermeticity,
    pub key: ActionKey,
    pub span: Span,
    /// Phase 44 §20.4 item 4: how a failed run is reported.
    pub failure: Option<ActionFailure>,
    /// Phase 44 §20.4 item 3: the dependency file whose entries are the
    /// action's observed inputs.
    pub observed: Option<PathBuf>,
}

/// The target/host configuration folded into every [`ActionKey`] (design §42).
#[derive(Clone, Debug, Default)]
pub struct ActionConfig {
    pub target_triple: Option<String>,
    pub target_cpu: Option<String>,
    pub target_features: Vec<(String, bool)>,
}

/// The frozen action graph (design §33).
#[derive(Clone, Debug)]
pub struct ActionGraph {
    actions: Vec<BuildAction>,
    frozen: bool,
}

impl ActionGraph {
    pub fn actions(&self) -> &[BuildAction] {
        &self.actions
    }

    pub fn is_frozen(&self) -> bool {
        self.frozen
    }

    /// The action ids in dependency order: an action runs only after the
    /// actions whose declared outputs feed its declared inputs. Independent
    /// actions keep declaration order, so the sequence is deterministic. The
    /// graph is acyclic (E4424 rejects a cycle before execution), so a total
    /// order always exists; a graph built without that validation still visits
    /// every action (the unorderable remainder falls back to declaration
    /// order), so no action is silently dropped.
    pub fn execution_order(&self) -> Vec<ActionId> {
        let count = self.actions.len();
        let deps = action_dependencies(&self.actions);
        let mut remaining: Vec<usize> = deps.iter().map(|edges| edges.len()).collect();
        let mut dependents: Vec<Vec<usize>> = vec![Vec::new(); count];
        for (index, edges) in deps.iter().enumerate() {
            for &upstream in edges {
                dependents[upstream].push(index);
            }
        }
        let mut ready: BTreeSet<usize> = (0..count).filter(|&i| remaining[i] == 0).collect();
        let mut done = vec![false; count];
        let mut order = Vec::with_capacity(count);
        while let Some(&index) = ready.iter().next() {
            ready.remove(&index);
            done[index] = true;
            order.push(self.actions[index].id);
            for &downstream in &dependents[index] {
                remaining[downstream] -= 1;
                if remaining[downstream] == 0 {
                    ready.insert(downstream);
                }
            }
        }
        for (index, action) in self.actions.iter().enumerate() {
            if !done[index] {
                order.push(action.id);
            }
        }
        order
    }

    /// Phase 49C: appends a synthetic action (the integrated C importer) and
    /// returns its id. The pre-discovery generation stage owns the action's
    /// key and records its outcome directly in the [`crate::GenerationState`],
    /// so the action is never executed by [`crate::execute`]. Ids stay
    /// deterministic: they continue the declaration-order allocation.
    ///
    /// This is the **one restricted exception** to "a frozen graph is not
    /// mutated": spec §7.4 authorizes the `import c` provider — and only it —
    /// to add graph edges before `ModuleGraph` freeze. `is_frozen()` stays
    /// `true` while this appends, so the marker records the exception.
    // SPEC-GAP: phase-49 §7.4 / P49-16 — restricted pre-discovery provider
    // mutates a frozen action graph by design.
    pub fn push(&mut self, mut action: BuildAction) -> ActionId {
        let id = ActionId(self.actions.len() as u32);
        action.id = id;
        self.actions.push(action);
        id
    }

    /// Renders the deterministic inspection dump. Actions are written in
    /// allocation order, which follows package then source order, so identical
    /// inputs render byte-identically.
    pub fn dump(&self, packages: &PackageGraph) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "action-graph actions={}", self.actions.len());
        for action in &self.actions {
            let owner = packages.get(action.package);
            let _ = writeln!(
                out,
                "action {} package={} tool={} execution={} hermeticity={} inputs={} outputs={} args={} env={} key={}",
                action.id.0,
                owner.display_name(),
                tool_name(&action.tool),
                execution_name(action.execution),
                hermeticity_name(action.hermeticity),
                path_list(&action.inputs),
                path_list(&action.outputs),
                string_list(&action.args.iter().map(render_arg).collect::<Vec<_>>()),
                env_list(&action.env),
                action.key.0
            );
        }
        out
    }
}

/// The result of lowering declared actions: the frozen graph plus diagnostics.
pub struct ActionBuild {
    pub graph: ActionGraph,
    pub diagnostics: Vec<Diagnostic>,
}

/// Lowers declared actions into a frozen [`ActionGraph`], assigning ids in
/// package then source order, classifying hermeticity, and computing each
/// [`ActionKey`]. Output collisions (**E4423**), dependency cycles (**E4424**),
/// and — under `require_hermetic` — non-hermetic actions (**E4428**) are
/// reported without executing anything.
pub fn build(
    packages: &PackageGraph,
    declared: &HashMap<PackageId, Vec<DeclaredAction>>,
    config: &ActionConfig,
    require_hermetic: bool,
) -> ActionBuild {
    let mut diagnostics = Vec::new();
    let mut actions = Vec::new();
    for package in packages.iter() {
        let Some(declared_actions) = declared.get(&package.id) else {
            continue;
        };
        for declared_action in declared_actions {
            actions.push(lower_one(package, declared_action, packages));
        }
    }
    for (index, action) in actions.iter_mut().enumerate() {
        action.id = ActionId(index as u32);
    }
    reject_output_collisions(&actions, &mut diagnostics);
    reject_invalid_declarations(&actions, &mut diagnostics);
    reject_cycles(&actions, &mut diagnostics);
    // Keys last: a consumer's key names the actions that produce its inputs, so
    // every producer must be lowered (and have an id) first.
    let mut graph = ActionGraph {
        actions,
        frozen: true,
    };
    assign_keys(&mut graph, packages, config);
    if require_hermetic {
        for action in &graph.actions {
            if action.hermeticity != Hermeticity::Hermetic {
                diagnostics.push(
                    Diagnostic::error(
                        NON_HERMETIC_ACTION,
                        format!(
                            "action {} is {} and cannot run under `--require-hermetic`",
                            action.id.0,
                            hermeticity_name(action.hermeticity)
                        ),
                    )
                    .with_primary(action.span, "non-hermetic action declared here")
                    .with_note(Diagnostic::note(
                        "declare a content-addressed build-dependency tool or drop the env input",
                    )),
                );
            }
        }
    }
    ActionBuild { graph, diagnostics }
}

fn lower_one(
    package: &PackageData,
    declared: &DeclaredAction,
    packages: &PackageGraph,
) -> BuildAction {
    let mut inputs = Vec::new();
    let mut env = Vec::new();
    for input in &declared.inputs {
        match input {
            ActionInput::File(path) => {
                if !inputs.contains(path) {
                    inputs.push(path.clone());
                }
            }
            ActionInput::Env(name) => {
                if !env.iter().any(|existing: &EnvInput| &existing.name == name) {
                    env.push(EnvInput { name: name.clone() });
                }
            }
        }
    }
    let content_addressed = match &declared.tool {
        ToolRef::System { .. } => true,
        ToolRef::BuildDependency { package: dep, .. } => packages.get(*dep).content_hash.is_some(),
    };
    let hermeticity = classify(&declared.tool, &env, content_addressed);
    let args: Vec<ActionArg> = declared.args.clone();
    BuildAction {
        id: ActionId(0),
        package: package.id,
        tool: declared.tool.clone(),
        inputs,
        outputs: declared.outputs.clone(),
        args,
        env,
        execution: declared.execution,
        hermeticity,
        // Assigned by [`assign_keys`] once every action is lowered: an input that
        // another action produces is identified by that action, not by whatever
        // the previous build left on disk (see [`compute_key`]).
        key: ActionKey(String::new()),
        span: declared.span,
        failure: declared.failure.clone(),
        observed: declared.observed.clone(),
    }
}

/// Classifies an action's hermeticity (design §43, §47–§48). A system tool is
/// host-dependent; a content-addressed build-dependency tool is hermetic unless
/// it also reads the declared environment; an unhashed build dependency is
/// `Unknown`. `NetworkDependent` is reserved until a networking builder op
/// exists.
pub fn classify(tool: &ToolRef, env: &[EnvInput], content_addressed: bool) -> Hermeticity {
    match tool {
        ToolRef::System { .. } => Hermeticity::HostDependent,
        ToolRef::BuildDependency { .. } => {
            if !content_addressed {
                Hermeticity::Unknown
            } else if env.is_empty() {
                Hermeticity::Hermetic
            } else {
                Hermeticity::HostDependent
            }
        }
    }
}

/// The cache key of one lowered action (design §42).
///
/// **A produced input is identified by its producer** (measured 2026-11-17 on
/// `projects/raylib-tn`, and reproduced by
/// `editing_one_c_source_rebuilds_the_archive`). A C archive's declared inputs
/// are its objects, and those objects are produced by other actions of the same
/// graph; at graph-build time the bytes on disk are the *previous* build's
/// product. Hashing them made the archive's key describe the old object, so it
/// matched the entry recorded while that object was current and a stale archive
/// was restored: after a C body change the program kept running the old code,
/// and after a new function was added the link failed with **E4904**. An input
/// another action produces therefore contributes that action's key, so a
/// consumer is re-run exactly when its producer is, and never because of bytes
/// some later action is about to replace. A path produced in another package is
/// not covered by `produced` (edges are same-package, as in
/// [`action_dependencies`]) and keeps the file hash.
fn compute_key(
    package: &PackageData,
    action: &BuildAction,
    packages: &PackageGraph,
    config: &ActionConfig,
    produced: &HashMap<(PackageId, String), ActionKey>,
) -> ActionKey {
    let mut hasher = digest::Sha256::new();
    hasher.update(b"typenative-action-v1\0");
    hasher.update(&ACTION_SEMANTICS_VERSION.to_le_bytes());
    // CR-build-02: the executing package is part of the key. The tool runs with
    // `package.root` as its CWD, so two members with byte-identical declared
    // inputs must not share a cache entry. `name@version` is stable across
    // checkouts and unique in a resolved graph.
    hasher.update(b"package\0");
    hasher.update(package.display_name().as_bytes());
    hasher.update(b"\0");
    hasher.update(b"tool\0");
    hasher.update(tool_identity(&action.tool, packages).as_bytes());
    hasher.update(b"\0");
    // The key distinguishes a literal from a declared input reference
    // (CR-build-03): a literal `"$FOO"` and the declared env input `FOO` render
    // alike, but they are different actions.
    for arg in &action.args {
        hasher.update(b"arg\0");
        match arg {
            ActionArg::Literal(text) => {
                hasher.update(b"literal\0");
                hasher.update(text.as_bytes());
            }
            ActionArg::Input(ActionInput::File(path)) => {
                hasher.update(b"file\0");
                hasher.update(portable(path).as_bytes());
            }
            ActionArg::Input(ActionInput::Env(name)) => {
                hasher.update(b"env\0");
                hasher.update(name.as_ref().as_bytes());
            }
        }
        hasher.update(b"\0");
    }
    for output in &action.outputs {
        hasher.update(b"output\0");
        hasher.update(portable(output).as_bytes());
        hasher.update(b"\0");
    }
    for input in &action.inputs {
        hasher.update(b"input\0");
        hasher.update(portable(input).as_bytes());
        hasher.update(b"\0");
        let hash = match produced.get(&(action.package, portable(input))) {
            Some(key) => format!("action:{}", key.0),
            None => {
                digest::file_hash(&package.root, input).unwrap_or_else(|_| "unresolved".to_string())
            }
        };
        hasher.update(hash.as_bytes());
        hasher.update(b"\0");
    }
    for env in &action.env {
        hasher.update(b"env\0");
        hasher.update(env.name.as_ref().as_bytes());
        hasher.update(b"\0");
    }
    hasher.update(b"triple\0");
    hasher.update(config.target_triple.as_deref().unwrap_or("").as_bytes());
    hasher.update(b"\0");
    hasher.update(b"cpu\0");
    hasher.update(config.target_cpu.as_deref().unwrap_or("").as_bytes());
    hasher.update(b"\0");
    for (name, enabled) in &config.target_features {
        hasher.update(b"feature\0");
        hasher.update(name.as_bytes());
        hasher.update(&[*enabled as u8]);
        hasher.update(b"\0");
    }
    ActionKey(format!("sha256:{}", digest::hex(&hasher.finish())))
}

fn tool_identity(tool: &ToolRef, packages: &PackageGraph) -> String {
    match tool {
        ToolRef::System { name } => format!("system:{name}"),
        ToolRef::BuildDependency { package, tool } => {
            let owner = packages.get(*package);
            let hash = owner
                .content_hash
                .clone()
                .unwrap_or_else(|| "unhashed".to_string());
            format!("build:{}:{}:{hash}", owner.metadata.name, tool)
        }
    }
}

/// P44.5.16 (A44-04): an action declares at least one output, and an output
/// may not name a package source file. A source's producer is its author, so an
/// action that writes `src/main.tn` would overwrite hand-written code with no
/// diagnostic. Generated source belongs under `.tn-generated/` (phase-44 §18),
/// which stays accepted, as does any non-source path (`generated/types.tn`).
fn reject_invalid_declarations(actions: &[BuildAction], diagnostics: &mut Vec<Diagnostic>) {
    for action in actions {
        if action.outputs.is_empty() {
            diagnostics.push(
                Diagnostic::error(
                    INVALID_ACTION,
                    format!(
                        "action {} declares no outputs; an action must produce at least one artifact",
                        action.id.0
                    ),
                )
                .with_primary(action.span, "declared here")
                .with_note(Diagnostic::note(
                    "an action with no output has no artifact to cache, order or check",
                )),
            );
            continue;
        }
        for output in &action.outputs {
            if is_package_source(output) {
                diagnostics.push(
                    Diagnostic::error(
                        INVALID_ACTION,
                        format!("output `{}` is a package source file", portable(output)),
                    )
                    .with_primary(action.span, "this action would overwrite a source file")
                    .with_note(Diagnostic::note(
                        "write generated source under `.tn-generated/` (phase-44 §18) or another                          non-source path",
                    )),
                );
            }
        }
    }
}

/// Whether `output` names a package source: the manifest, or anything under
/// `src/` (the default source directory). `.tn-generated/` is the documented
/// generated-source location and is never a source.
fn is_package_source(output: &Path) -> bool {
    let mut components = output.components();
    let Some(std::path::Component::Normal(first)) = components.next() else {
        return false;
    };
    if first == ".tn-generated" {
        return false;
    }
    first == "src" || (first == "package.tn.json" && components.next().is_none())
}

fn reject_output_collisions(actions: &[BuildAction], diagnostics: &mut Vec<Diagnostic>) {
    let mut producers: HashMap<(PackageId, String), usize> = HashMap::new();
    for (index, action) in actions.iter().enumerate() {
        for output in &action.outputs {
            let key = (action.package, portable(output));
            if let Some(&previous) = producers.get(&key) {
                if previous != index {
                    diagnostics.push(
                        Diagnostic::error(
                            ACTION_OUTPUT_COLLISION,
                            format!("output `{}` is produced by more than one action", key.1),
                        )
                        .with_primary(
                            action.span,
                            format!("action {} also declares this output", action.id.0),
                        )
                        .with_note(Diagnostic::note(format!(
                            "already produced by action {}; an output has at most one producing action",
                            actions[previous].id.0
                        ))),
                    );
                }
            } else {
                producers.insert(key, index);
            }
        }
    }
}

/// The dependency edges of the action graph: `deps[i]` holds the actions whose
/// declared output feeds action `i`'s declared input (same package). Used by
/// both cycle rejection (E4424) and [`ActionGraph::execution_order`].
fn action_dependencies(actions: &[BuildAction]) -> Vec<Vec<usize>> {
    let producer = producer_index(actions);
    actions
        .iter()
        .map(|action| {
            let mut edges = Vec::new();
            for input in &action.inputs {
                if let Some(&upstream) = producer.get(&(action.package, portable(input))) {
                    if !edges.contains(&upstream) {
                        edges.push(upstream);
                    }
                }
            }
            edges
        })
        .collect()
}

/// The index of the action that produces each `(package, output path)`.
fn producer_index(actions: &[BuildAction]) -> HashMap<(PackageId, String), usize> {
    let mut producer: HashMap<(PackageId, String), usize> = HashMap::new();
    for (index, action) in actions.iter().enumerate() {
        for output in &action.outputs {
            producer
                .entry((action.package, portable(output)))
                .or_insert(index);
        }
    }
    producer
}

/// Assigns every action its cache key, producers before consumers, so an input
/// another action produces contributes that action's key (see [`compute_key`]).
/// A graph with a cycle has already been reported and keeps declaration order;
/// the loop then settles on the keys it can, deterministically.
fn assign_keys(graph: &mut ActionGraph, packages: &PackageGraph, config: &ActionConfig) {
    let order = graph.execution_order();
    let mut produced: HashMap<(PackageId, String), ActionKey> = HashMap::new();
    for id in order {
        let index = id.0 as usize;
        let package = packages.get(graph.actions[index].package);
        let key = compute_key(package, &graph.actions[index], packages, config, &produced);
        for output in &graph.actions[index].outputs {
            produced.insert(
                (graph.actions[index].package, portable(output)),
                key.clone(),
            );
        }
        graph.actions[index].key = key;
    }
}

fn reject_cycles(actions: &[BuildAction], diagnostics: &mut Vec<Diagnostic>) {
    let deps = action_dependencies(actions);

    let mut state = vec![0u8; actions.len()];
    let mut reported = false;
    for start in 0..actions.len() {
        if state[start] == 0 && !reported {
            if let Some(cycle) = visit(&deps, start, &mut state) {
                let chain: Vec<String> = cycle
                    .iter()
                    .map(|&index| format!("action {}", actions[index].id.0))
                    .collect();
                let mut message = chain.join(" -> ");
                message.push_str(" -> ");
                message.push_str(&chain[0]);
                diagnostics.push(
                    Diagnostic::error(ACTION_CYCLE, format!("action dependency cycle: {message}"))
                        .with_primary(actions[cycle[0]].span, "cycle begins here")
                        .with_note(Diagnostic::note(
                            "an action output may not feed back into an upstream action input",
                        )),
                );
                reported = true;
            }
        }
    }
}

/// Depth-first search returning the actions on a back edge, in cycle order.
///
/// Iterative with an explicit frame stack (CR-build-09): the recursive version
/// consumed one call frame per edge, so a package with thousands of chained
/// actions overflowed the stack instead of reporting E4424. The heap now holds
/// the path and the frames; the visit order and the reported chain are
/// unchanged.
fn visit(deps: &[Vec<usize>], start: usize, state: &mut [u8]) -> Option<Vec<usize>> {
    // `path` mirrors the frames: the nodes on the current DFS path, in order.
    let mut path: Vec<usize> = vec![start];
    // `(node, next child index)`, so a child is visited before its siblings.
    let mut frames: Vec<(usize, usize)> = vec![(start, 0)];
    state[start] = 1;
    while let Some((node, next)) = frames.pop() {
        if next < deps[node].len() {
            let child = deps[node][next];
            frames.push((node, next + 1));
            match state[child] {
                0 => {
                    state[child] = 1;
                    path.push(child);
                    frames.push((child, 0));
                }
                1 => {
                    if let Some(position) = path.iter().position(|&entry| entry == child) {
                        return Some(path[position..].to_vec());
                    }
                }
                _ => {}
            }
        } else {
            state[node] = 2;
            path.pop();
        }
    }
    None
}

fn tool_name(tool: &ToolRef) -> String {
    match tool {
        ToolRef::System { name } => format!("system:{name}"),
        ToolRef::BuildDependency { package, tool } => format!("build:{}:{tool}", package.0),
    }
}

fn execution_name(execution: ExecutionConstraint) -> &'static str {
    match execution {
        ExecutionConstraint::Host => "host",
    }
}

fn hermeticity_name(hermeticity: Hermeticity) -> &'static str {
    match hermeticity {
        Hermeticity::Hermetic => "hermetic",
        Hermeticity::HostDependent => "host-dependent",
        Hermeticity::NetworkDependent => "network-dependent",
        Hermeticity::Unknown => "unknown",
    }
}

fn path_list(paths: &[PathBuf]) -> String {
    if paths.is_empty() {
        return "-".to_string();
    }
    paths
        .iter()
        .map(|path| portable(path))
        .collect::<Vec<_>>()
        .join(",")
}

/// The dump/key spelling of one declared argument (CR-build-03).
fn render_arg(arg: &ActionArg) -> String {
    match arg {
        ActionArg::Literal(text) => text.clone(),
        ActionArg::Input(ActionInput::File(path)) => portable(path),
        ActionArg::Input(ActionInput::Env(name)) => format!("${name}"),
    }
}

fn string_list(values: &[String]) -> String {
    if values.is_empty() {
        return "-".to_string();
    }
    values.join(",")
}

fn env_list(env: &[EnvInput]) -> String {
    if env.is_empty() {
        return "-".to_string();
    }
    env.iter()
        .map(|input| input.name.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

/// A `/`-separated relative path so dumps and keys do not depend on the host
/// separator.
pub(crate) fn portable(path: &Path) -> String {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use span::SourceMap;
    use std::fs;

    const MANIFEST: &str = r#"{ "name": "app", "version": "0.1.0" }"#;

    fn tree(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("target")
            .join("tn_tests")
            .join("phase44_actions")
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

    fn graph(name: &str, files: &[(&str, &str)]) -> PackageGraph {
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

    fn declared_action() -> DeclaredAction {
        DeclaredAction {
            span: Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0)),
            tool: ToolRef::System {
                name: "glslc".to_string(),
            },
            inputs: vec![
                ActionInput::File(PathBuf::from("schema/api.json")),
                ActionInput::Env(symbol::sym("VULKAN_SDK")),
            ],
            outputs: vec![PathBuf::from("generated/types.tn")],
            args: vec![
                ActionArg::Literal("--out".to_string()),
                ActionArg::Input(ActionInput::File(PathBuf::from("schema/api.json"))),
            ],
            execution: ExecutionConstraint::Host,
            failure: None,
            observed: None,
        }
    }

    fn graph_with_input(name: &str) -> PackageGraph {
        graph(
            name,
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                ("app/schema/api.json", "{}\n"),
            ],
        )
    }

    fn action_key_for(name: &str, action: DeclaredAction, config: &ActionConfig) -> ActionKey {
        let packages = graph_with_input(name);
        let mut declared = HashMap::new();
        declared.insert(packages.root(), vec![action]);
        let build = build(&packages, &declared, config, false);
        assert!(build.diagnostics.is_empty(), "{:?}", build.diagnostics);
        build.graph.actions()[0].key.clone()
    }

    /// P44.5.16 (A44-04): an action must produce an artifact. With no outputs
    /// there is nothing to order, cache or check for freshness.
    #[test]
    fn an_action_without_outputs_is_rejected() {
        let packages = graph_with_input("no_outputs");
        let mut action = declared_action();
        action.outputs.clear();
        let mut declared = HashMap::new();
        declared.insert(packages.root(), vec![action]);
        let build = build(&packages, &declared, &ActionConfig::default(), false);
        assert!(
            build
                .diagnostics
                .iter()
                .any(|d| d.code == INVALID_ACTION && d.message.contains("no outputs")),
            "{:?}",
            build.diagnostics
        );
    }

    /// P44.5.16 (A44-04): a declared output may not be a package source file;
    /// a source's producer is its author. `.tn-generated/` and any other path
    /// stay accepted.
    #[test]
    fn an_action_may_not_overwrite_a_package_source() {
        let packages = graph_with_input("source_output");
        let mut action = declared_action();
        action.outputs = vec![PathBuf::from("src/main.tn")];
        let mut declared = HashMap::new();
        declared.insert(packages.root(), vec![action]);
        let overwrite = build(&packages, &declared, &ActionConfig::default(), false);
        assert!(
            overwrite
                .diagnostics
                .iter()
                .any(|d| d.code == INVALID_ACTION
                    && d.message.contains("`src/main.tn` is a package source file")),
            "{:?}",
            overwrite.diagnostics
        );

        // The documented generated-source location is accepted.
        let mut action = declared_action();
        action.outputs = vec![PathBuf::from(".tn-generated/types.tn")];
        let mut declared = HashMap::new();
        declared.insert(packages.root(), vec![action]);
        let generated = build(&packages, &declared, &ActionConfig::default(), false);
        assert!(
            generated.diagnostics.is_empty(),
            "{:?}",
            generated.diagnostics
        );
    }

    #[test]
    fn action_key_is_stable_for_identical_inputs() {
        let config = ActionConfig::default();
        let first = action_key_for("key_stable_a", declared_action(), &config);
        let second = action_key_for("key_stable_b", declared_action(), &config);
        assert_eq!(first, second);
    }

    /// CR-build-09: cycle detection is bounded by the heap, not the call stack.
    /// A long chain used to recurse once per edge; it must report E4424.
    #[test]
    fn a_long_action_chain_reports_a_cycle_without_recursion() {
        let packages = graph_with_input("long_action_chain");
        let n = 5_000;
        let mut declared = Vec::with_capacity(n);
        for i in 0..n {
            let mut action = declared_action();
            action.outputs = vec![PathBuf::from(format!("generated/out{i}.tn"))];
            let upstream = if i == 0 { n - 1 } else { i - 1 };
            action.inputs = vec![ActionInput::File(PathBuf::from(format!(
                "generated/out{upstream}.tn"
            )))];
            action.args = vec![ActionArg::Literal("x".to_string())];
            declared.push(action);
        }
        let mut map = HashMap::new();
        map.insert(packages.root(), declared);
        let built = build(&packages, &map, &ActionConfig::default(), false);
        assert!(
            built
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == ACTION_CYCLE),
            "expected E4424: {:?}",
            built
                .diagnostics
                .iter()
                .map(|diagnostic| diagnostic.code.clone())
                .collect::<Vec<_>>()
        );
    }

    /// CR-build-10: the persisted generation state is keyed by the action's
    /// stable identity (package + outputs), never by its session-local
    /// `ActionId`, so declaring another action earlier cannot change it.
    #[test]
    fn generation_state_keys_are_stable_across_action_renumbering() {
        use crate::buildgraph::ProductKind;
        use crate::state::{action_identity, action_state_key, product_state_key};

        let keys = |name: &str, declared: Vec<DeclaredAction>| {
            let packages = graph_with_input(name);
            let mut map = HashMap::new();
            map.insert(packages.root(), declared);
            let built = build(&packages, &map, &ActionConfig::default(), false);
            assert!(built.diagnostics.is_empty(), "{:?}", built.diagnostics);
            let last = built.graph.actions().last().expect("an action").clone();
            let identity = action_identity(packages.get(last.package), &last);
            (
                product_state_key(ProductKind::GeneratedSource, &identity),
                action_state_key(&identity),
                last.id,
            )
        };

        // The same declared action alone, and after an unrelated one (which
        // shifts every later `ActionId`).
        let (product_a, action_a, id_a) = keys("state_keys_alone", vec![declared_action()]);
        let mut extra = declared_action();
        extra.outputs = vec![PathBuf::from("generated/other.tn")];
        let (product_b, action_b, id_b) =
            keys("state_keys_shifted", vec![extra, declared_action()]);
        assert_ne!(
            id_a, id_b,
            "the ids must renumber for this test to mean anything"
        );
        assert_eq!(product_a, product_b);
        assert_eq!(action_a, action_b);
        assert!(!action_a.contains(&format!(":{}", id_a.0)), "{action_a}");
    }

    /// CR-build-02: the action runs with the package root as its CWD, so two
    /// packages with byte-identical declared inputs must not share a key.
    #[test]
    fn action_key_includes_the_owning_package() {
        let packages = graph(
            "key_package_scope",
            &[
                (
                    "app/package.tn.json",
                    r#"{ "name": "app", "version": "0.1.0", "dependencies": { "lib": { "path": "../lib" } } }"#,
                ),
                ("app/src/main.tn", "function main(): void {}\n"),
                ("app/schema/api.json", "{}\n"),
                (
                    "lib/package.tn.json",
                    r#"{ "name": "lib", "version": "0.1.0" }"#,
                ),
                ("lib/schema/api.json", "{}\n"),
            ],
        );
        let app = packages
            .iter()
            .find(|package| package.metadata.name.as_ref() == "app")
            .expect("app package")
            .id;
        let lib = packages
            .iter()
            .find(|package| package.metadata.name.as_ref() == "lib")
            .expect("lib package")
            .id;
        let mut declared = HashMap::new();
        declared.insert(app, vec![declared_action()]);
        declared.insert(lib, vec![declared_action()]);
        let build = build(&packages, &declared, &ActionConfig::default(), false);
        assert!(build.diagnostics.is_empty(), "{:?}", build.diagnostics);
        let keys: Vec<&ActionKey> = build.graph.actions().iter().map(|a| &a.key).collect();
        assert_eq!(keys.len(), 2, "{keys:?}");
        assert_ne!(keys[0], keys[1], "packages must not share a key");
    }

    #[test]
    fn action_key_changes_with_arg_tool_env_and_input() {
        let config = ActionConfig::default();
        let baseline = action_key_for("key_base", declared_action(), &config);

        let mut changed_arg = declared_action();
        changed_arg.args[0] = ActionArg::Literal("--different".to_string());
        assert_ne!(baseline, action_key_for("key_arg", changed_arg, &config));

        let mut changed_tool = declared_action();
        changed_tool.tool = ToolRef::System {
            name: "gen".to_string(),
        };
        assert_ne!(baseline, action_key_for("key_tool", changed_tool, &config));

        let mut changed_env = declared_action();
        changed_env.inputs[1] = ActionInput::Env(symbol::sym("OTHER"));
        assert_ne!(baseline, action_key_for("key_env", changed_env, &config));

        let mut changed_input = declared_action();
        changed_input.inputs[0] = ActionInput::File(PathBuf::from("schema/other.json"));
        assert_ne!(
            baseline,
            action_key_for("key_input", changed_input, &config)
        );
    }

    /// An input another action produces is identified by that action. The bytes a
    /// previous build left at the path must not enter the key (they are about to
    /// be replaced), while a change in the producer must (measured on
    /// `projects/raylib-tn`: a C archive keyed by its object's *old* bytes was
    /// restored after the object changed, so the program kept the old code).
    #[test]
    fn an_input_produced_by_another_action_is_keyed_by_its_producer() {
        let packages = graph_with_input("producer_identity");
        let root = packages.get(packages.root()).root.clone();
        let producer = DeclaredAction {
            inputs: vec![ActionInput::File(PathBuf::from("schema/api.json"))],
            outputs: vec![PathBuf::from("generated/object")],
            args: vec![ActionArg::Literal("--compile".to_string())],
            ..declared_action()
        };
        let consumer = DeclaredAction {
            inputs: vec![ActionInput::File(PathBuf::from("generated/object"))],
            outputs: vec![PathBuf::from("generated/archive")],
            args: vec![ActionArg::Literal("rcs".to_string())],
            ..declared_action()
        };
        let keys = |producer: DeclaredAction, consumer: DeclaredAction| {
            let mut declared = HashMap::new();
            declared.insert(packages.root(), vec![producer, consumer]);
            let build = build(&packages, &declared, &ActionConfig::default(), false);
            assert!(build.diagnostics.is_empty(), "{:?}", build.diagnostics);
            let actions = build.graph.actions();
            assert_eq!(actions.len(), 2);
            (actions[0].key.clone(), actions[1].key.clone())
        };

        // The object does not exist yet: "not produced" is its identity.
        let (producer_key, consumer_key) = keys(producer.clone(), consumer.clone());
        assert!(!consumer_key.0.is_empty());

        // A file left at the produced path by an earlier build changes nothing.
        std::fs::create_dir_all(root.join("generated")).expect("generated");
        std::fs::write(root.join("generated/object"), b"stale bytes").expect("stale object");
        let (same_producer, same_consumer) = keys(producer.clone(), consumer.clone());
        assert_eq!(same_producer, producer_key);
        assert_eq!(
            same_consumer, consumer_key,
            "the previous build's bytes are not the identity of a produced input"
        );

        // A different object changes the archive, and so does a different source
        // for the object: both reach the consumer through the producer's key.
        std::fs::write(root.join("generated/object"), b"other bytes").expect("other object");
        let (_, rebuilt_consumer) = keys(producer.clone(), consumer.clone());
        assert_eq!(
            rebuilt_consumer, consumer_key,
            "a produced input is not keyed by its bytes"
        );

        let mut changed_source = producer.clone();
        changed_source.args = vec![ActionArg::Literal("--different".to_string())];
        let (changed_producer, changed_consumer) = keys(changed_source, consumer);
        assert_ne!(changed_producer, producer_key);
        assert_ne!(
            changed_consumer, consumer_key,
            "a consumer follows the action that produces its input"
        );
    }

    #[test]
    fn action_key_folds_in_target_configuration() {
        let base = action_key_for("key_cfg_base", declared_action(), &ActionConfig::default());
        let configured = ActionConfig {
            target_triple: Some("x86_64-unknown-linux-gnu".to_string()),
            target_cpu: Some("native".to_string()),
            target_features: vec![("avx2".to_string(), true)],
        };
        assert_ne!(
            base,
            action_key_for("key_cfg_set", declared_action(), &configured)
        );
    }

    #[test]
    fn hermeticity_classification() {
        let env = [EnvInput {
            name: symbol::sym("VULKAN_SDK"),
        }];
        let system = ToolRef::System {
            name: "glslc".to_string(),
        };
        let build_dep = ToolRef::BuildDependency {
            package: PackageId(1),
            tool: "shaderc".to_string(),
        };
        assert_eq!(classify(&system, &[], true), Hermeticity::HostDependent);
        assert_eq!(classify(&build_dep, &[], true), Hermeticity::Hermetic);
        assert_eq!(classify(&build_dep, &env, true), Hermeticity::HostDependent);
        assert_eq!(classify(&build_dep, &[], false), Hermeticity::Unknown);
        assert_eq!(hermeticity_name(Hermeticity::Hermetic), "hermetic");
        assert_eq!(
            hermeticity_name(Hermeticity::NetworkDependent),
            "network-dependent"
        );
    }

    #[test]
    fn duplicate_outputs_report_e4423() {
        let packages = graph_with_input("dup_output");
        let action = declared_action();
        let mut declared = HashMap::new();
        declared.insert(packages.root(), vec![action.clone(), action]);
        let build = build(&packages, &declared, &ActionConfig::default(), false);
        assert!(
            build
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == ACTION_OUTPUT_COLLISION),
            "{:?}",
            build.diagnostics
        );
    }

    #[test]
    fn self_feed_cycle_reports_e4424() {
        let packages = graph_with_input("self_cycle");
        let mut action = declared_action();
        action.outputs = vec![PathBuf::from("schema/api.json")];
        let mut declared = HashMap::new();
        declared.insert(packages.root(), vec![action]);
        let build = build(&packages, &declared, &ActionConfig::default(), false);
        assert!(
            build
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == ACTION_CYCLE),
            "{:?}",
            build.diagnostics
        );
    }

    #[test]
    fn require_hermetic_rejects_host_dependent_action() {
        let packages = graph_with_input("require_hermetic");
        let mut declared = HashMap::new();
        declared.insert(packages.root(), vec![declared_action()]);
        let build = build(&packages, &declared, &ActionConfig::default(), true);
        assert!(
            build
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == NON_HERMETIC_ACTION),
            "{:?}",
            build.diagnostics
        );
    }

    #[test]
    fn dump_is_deterministic() {
        let packages = graph_with_input("dump");
        let mut declared = HashMap::new();
        declared.insert(packages.root(), vec![declared_action()]);
        let first = build(&packages, &declared, &ActionConfig::default(), false);
        let second = build(&packages, &declared, &ActionConfig::default(), false);
        let dump = first.graph.dump(&packages);
        assert_eq!(dump, second.graph.dump(&packages));
        assert!(dump.contains("action-graph actions=1"), "{dump}");
        assert!(dump.contains("tool=system:glslc"), "{dump}");
        assert!(dump.contains("hermeticity=host-dependent"), "{dump}");
        assert!(dump.contains("key=sha256:"), "{dump}");
    }

    #[test]
    fn action_ids_follow_declaration_order() {
        let packages = graph_with_input("ids");
        let mut first = declared_action();
        first.outputs = vec![PathBuf::from("generated/a.tn")];
        let mut second = declared_action();
        second.outputs = vec![PathBuf::from("generated/b.tn")];
        let mut declared = HashMap::new();
        declared.insert(packages.root(), vec![first, second]);
        let build = build(&packages, &declared, &ActionConfig::default(), false);
        assert!(build.diagnostics.is_empty(), "{:?}", build.diagnostics);
        assert_eq!(build.graph.actions()[0].id, ActionId(0));
        assert_eq!(build.graph.actions()[1].id, ActionId(1));
        let dump = build.graph.dump(&packages);
        assert!(dump.contains("action 0 "), "{dump}");
        assert!(dump.contains("action 1 "), "{dump}");
    }
}
