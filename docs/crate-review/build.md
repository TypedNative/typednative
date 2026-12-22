# Crate review — `build`

## 1. Scope and metrics

| File | Lines | of which `#[cfg(test)]` | Role |
|---|---:|---:|---|
| `crates/build/src/lib.rs` | 9 | 0 | Module list + `pub use state::GenerationState` |
| `crates/build/src/state.rs` | 90 | 17 | `GenerationState`: `(product, action) -> ActionKey` records, sorted `entries()`/`restore()` for the `session.json` snapshot |
| `crates/build/src/native.rs` | 50 | 0 | Phase 49A §5.3/§5.4 pre-execution `NativeAbiKey` compatibility check over referenced provider artifacts (E4913/E4914) |
| `crates/build/src/execute.rs` | 622 | 353 | Increment 9 executor: `ActionExecutor`/`ProcessExecutor`, content-addressed local action cache (`store_outputs`/`restore_outputs`), `GenerationState` recording, E4433/E4410 |
| `crates/build/src/actions.rs` | 806 | 236 | Frozen `ActionGraph`: `DeclaredAction` → `BuildAction` lowering, `ActionConfig`, `ActionKey` computation, hermeticity classification, E4421/E4422/E4423/E4424/E4428 validation, dump |
| `crates/build/src/buildgraph.rs` | 947 | 246 | Frozen `BuildGraph` IR (targets/products/artifacts/namespace roots), default `src/`+`src/main.tn` convention, `CustomTarget` lowering, `add_generated_root`/`stamp_native_abi`, dump |
| `crates/build/src/roots.rs` | 1181 | 560 | Per-target `NamespaceRootTable` finalization: providers, `RootValidity`, E4413/E4414/E4420/E4429, `source_directories` bridge for Phase 43 discovery, dump |
| `crates/build/src/buildtn.rs` | 1368 | 382 | Restricted static evaluator for `build.tn`: entry-point discovery, builder surface, actions/env/input_file/system_tool/build_dependency, path containment, E4432/E4410/E4411/E4412/E4414/E4427 |
| `crates/build/src/cimport.rs` | 1543 | 773 | Phase 49C restricted pre-discovery `import c` stage: header resolution, capability check (E4209), request/action keys, on-disk Layer C cache, transactional commit, stale-dir pruning |
| **Total** | **6616** | **2567** | `lib.rs` + 8 modules |

`PROJECT_STRUCTURE.md:66` lists six modules for `build` (`lib.rs`, `buildtn.rs`, `buildgraph.rs`, `actions.rs`, `roots.rs`, `state.rs`) and omits `cimport.rs`, `execute.rs`, and `native.rs`. The same omission appears in the workspace tree of `docs/IMPLEMENTATION_PLAN.md:106` (`build/ # Phase 44: buildtn / buildgraph / actions / roots / state`). `cimport.rs` is the largest file in the crate and is Phase 49C-owned; `execute.rs` is the whole increment-9 executor. Both omissions are stale: increment 9 (rev 10) landed `execute.rs`+`state.rs`, and Phase 49 rev 6 landed `cimport.rs`. The `Owns` column text ("`ActionGraph` (keys/hermeticity), per-target namespace roots, product-aware `GenerationState`") does not mention the executor either.

## 2. Responsibility and API surface

Ownership splits cleanly along the spec's stage order, and each stage is a pure data/analysis step except `execute`:

- **`buildtn`** — the only module that reads `build.tn`. `analyze(packages, sm)` (buildtn.rs:63) walks `PackageGraph` order, parses each package root's `build.tn` with the ordinary parser (buildtn.rs:97), validates the `export function build(write b: build.Context)` signature (buildtn.rs:173-199), checks imports against declared dependency classes (buildtn.rs:223-286), and runs a straight-line evaluator (buildtn.rs:335-932) that emits `CustomTarget`s and `DeclaredAction`s. It never executes user code, reads the environment, or invokes a tool — the only filesystem reads are `build.tn` itself (buildtn.rs:83) and the `src/main.tn`-style existence checks done indirectly by `buildgraph`.
- **`buildgraph`** — lowers `PackageGraph` (+ optional custom targets + the `ActionGraph`) into the frozen IR (buildgraph.rs:445-462). Owns identity allocation (`TargetId`/`ProductId`/`ArtifactId`/`NamespaceRootId`) and the default convention (`src/main.tn` → Executable, else any `.tn` under `src/` → Library, else empty build; buildgraph.rs:495-512). `lower()` is a convenience wrapper that builds an empty action graph (buildgraph.rs:432-436).
- **`actions`** — freezes declared actions, assigns ids, classifies hermeticity, and computes `ActionKey` (actions.rs:213-261, 335-387). Also owns the two mutation exceptions (`ActionGraph::push`, actions.rs:168, and `BuildGraph::add_generated_root`, buildgraph.rs:235), both documented as the Phase 49 §7.4 pre-discovery provider carve-out.
- **`roots`** — finalizes the flat root list into per-target tables (roots.rs:237-303), classifying generated validity from `GenerationState` (roots.rs:382-410) and exposing `source_directories` (roots.rs:150-174) as the single bridge into Phase 43 discovery.
- **`execute`** — the only side-effecting module: resolves a `system_tool` from `PATH` with the package root as CWD, or reports E4410 for a build-dependency tool; maintains the local cache under `<workspace>/target/tn_incr/actions/<hex>/` (executor invoked with `link::cache::action_dir()` at `crates/driver/src/pipeline.rs:430`); records `(product, action, key)` triples.

Where driver logic leaks in: the driver still owns **stage ordering and gating** that arguably belongs in this crate — it decides that actions run only for `Build`/`Run` (`crates/driver/src/pipeline.rs:327`), chooses the cache directory (`pipeline.rs:430`), finalizes the root table twice around the 49C stage (`pipeline.rs:470` and `pipeline.rs:527`), and selects which target owns the input (`pipeline.rs:128-153`). That is acceptable per the documented layering rule ("driver orchestrates"), but the *ordering* of action execution — a build-system invariant — is not enforced anywhere in `build` either (see finding 1).

## 3. Architecture and design assessment

**Determinism.** Dumps are byte-stable: every list is emitted in allocation order, which follows `PackageGraph` order, and paths are rendered through a local `portable()` that joins components with `/` (actions.rs:564, buildgraph.rs:695, roots.rs:615). `ActionKey` is a domain-separated SHA-256 over tool identity, args, outputs, input path+content hashes, env *names*, and the target config (actions.rs:335-387), so the key never embeds a host env value — matching §17. `GenerationState::entries()` sorts before snapshotting (state.rs:53-61), so `session.json` is reproducible. Two exceptions: the persisted `(product, action)` keys encode allocation indices (finding 10), and `ActionKey` omits the owning package (finding 2).

**Sandbox / hermeticity of action execution.** The declared-input discipline is enforced at *analysis* time (E4421/E4422 in buildtn.rs:669-767) and the classification table matches design §43 (actions.rs:320-333). At *execution* time the guarantee evaporates: `ProcessExecutor` inherits the full parent environment, takes the tool name from `build.tn` verbatim, and runs with the package root as CWD (execute.rs:76-104). The choice is recorded as a SPEC-GAP (execute.rs:81-85) but has no mitigation, and `--require-hermetic` is only consulted during lowering. `cimport.rs` is the counter-example done right: it resolves the primary header only inside declared roots (cimport.rs:517-533), rejects any observed include outside them with E4209 (cimport.rs:539-575), and hashes every observed header into the key (cimport.rs:585-626). Path handling is otherwise conservative: `buildtn.relative_path` rejects `..`, root-dir, and prefix components (buildtn.rs:909-931); `package.root.join(output)` is therefore always contained.

**Cycle detection and error reporting.** `reject_cycles` builds a producer map and runs a DFS with a three-color marking, reporting the first cycle with a readable chain (actions.rs:432-481); the package-level equivalent is `pkg::graph::detect_cycles` (graph.rs:914-978). Both report only the first cycle found, which is a deliberate readability trade-off. Note that the action edge map is computed and thrown away — it is exactly the topological order the executor needs (finding 1).

**Transactionality.** `cimport` is the strongest part of the crate: planning is separated from commit, every file is written before any graph mutation, failures roll back the files this run created, and the graph/state commit phase is infallible (cimport.rs:229-331, rollback at 335-346). `execute` has no transactionality story: a mid-sequence failure leaves earlier outputs on disk and earlier products recorded in `GenerationState`, and the driver aborts on the first error (`pipeline.rs:445-447`), so a later `tn check` restores state from `session.json` only after a successful run.

**Incremental correctness.** The action cache is keyed by the deterministic `ActionKey`; a hit restores every declared output and records the generation state without re-running the tool (execute.rs:137-145). Invalidation is content-based for declared inputs and target-config-based. What is *not* invalidated: the tool binary itself (identity is literally `system:<name>`, actions.rs:391), the package that runs it (finding 2), and the ambient CWD (finding 2). The Layer C cache re-hashes every observed include on a hit and misses on any change (cimport.rs:703-720), which is the correct shape.

## 4. Findings

`[P1]` **Actions execute in declaration order, never in dependency order** — `crates/build/src/execute.rs:134`
`run` iterates `actions.actions()` in frozen-graph order and never uses the producer→consumer edges that `reject_cycles` already computes (crates/build/src/actions.rs:433-455) — they are discarded after cycle detection. Because `pkg` allocates `PackageId(0)` to the root and dependencies after it (crates/pkg/src/graph.rs:896), a root-package action whose declared input is a dependency package's generated output *always* runs before its producer. Scenario: `lib/build.tn` declares the action producing `generated/types.tn` and `app/build.tn` declares a consumer action with `b.input_file("generated/types.tn")`; on a clean build the consumer runs first, `file_hash` fails so the `unresolved` marker is folded into its key (crates/build/src/actions.rs:364-367), the tool writes a bogus output, and `store_outputs` caches it under that unresolved key (crates/build/src/execute.rs:148). A later build recomputes a different key (the input now exists) and re-runs, but if the producer's output is ever absent again — a cleaned `target/`, a re-resolved dependency — the poisoned entry is restored verbatim. Fix: reuse the producer map to topologically order the loop before execution, breaking ties by action id so the order stays deterministic.

`[P2]` **`ActionKey` omits the package that executes the action** — `crates/build/src/actions.rs:335`
`compute_key` hashes tool identity, args, outputs, input contents, env names, and target configuration, but nothing identifying the owning package, while `ProcessExecutor` runs the tool with `package.root` as its working directory (crates/build/src/execute.rs:77). Two packages whose declared inputs are byte-identical therefore share one cache directory (`cache.join(key_hex(action))`, crates/build/src/execute.rs:136) and the first build's output is restored into the second package's tree. Scenario: two workspace members each declare `b.input_file("schema/api.json")` with identical bytes plus the same `system_tool`, args, and output path, and the tool also reads a sibling header from its CWD (undeclared, hence unclassified); the second member silently receives the first member's cached bytes. Fix: fold a package-scoped but checkout-path-independent identity — the package content digest or `PackageInstanceId` — into the domain-separated framing.

`[P2]` **Literal `$…` action arguments are silently rewritten from the host environment** — `crates/build/src/execute.rs:86`
`buildtn` accepts any string literal as an action argument (crates/build/src/buildtn.rs:727) and rejects a `$`-prefixed literal only inside the *inputs* array (crates/build/src/buildtn.rs:686-693), while lowering renders a declared env input as `$NAME` (crates/build/src/actions.rs:296). At execution the two are indistinguishable: any argument starting with `$` is replaced by `std::env::var` (crates/build/src/execute.rs:86-95). So `b.action(glslc, [schema], ["out.tn"], ["$PREFIX/shaders"])` — an undeclared environment read — executes without E4421 and is classified `Hermetic` because no env input was declared (crates/build/src/actions.rs:320-333). Fix: carry `ActionArg::Input` through to the executor (or require an escape such as `$$`) so only declared inputs are substituted.

`[P2]` **No execution-side hermeticity enforcement and an unbounded child process** — `crates/build/src/execute.rs:76`
The child inherits the entire parent environment, so any action may read `PATH`, `HOME`, or credentials regardless of classification; the SPEC-GAP comment at lines 81-85 records the ambiguity but no mitigation exists, and `--require-hermetic` is consulted only during lowering (crates/build/src/actions.rs:234-253, driver `crates/driver/src/pipeline.rs:386-391`). `command.output()` (line 102) has no timeout and buffers all stdout/stderr, so a hung or chatty host tool blocks `tn build` indefinitely and can exhaust memory. Fix: construct the child environment from the declared inputs unless the action is `HostDependent`, and bound the wait.

`[P2]` **The 49C stage writes into the source tree during `tn check`** — `crates/build/src/cimport.rs:252`
`generate_with_cache` writes `.tn-generated/<hex>/<alias>.tn` into the package root (cimport.rs:255-263, path built at 508-513) and prunes directories (cimport.rs:326, 351-375), and the driver invokes it for every command with no `Build`/`Run` guard (crates/driver/src/pipeline.rs:464-521). Phase 44 §17 (rev 10) states that "`tn check` never executes or writes"; phase-49 §7.4 requires the pre-discovery stage but does not exempt `check`. Beyond the cross-phase conflict, this is what makes a `tn check` mutate the package content digest (see the `pkg` review's P1). Fix: either gate the stage's filesystem work on the command, or record explicitly in phase-44 §17/phase-49 §7.4 that the 49C provider writes during `check` and what that means for `tn.lock`.

`[P3]` **A generated root whose action cannot be resolved is dropped with no diagnostic** — `crates/build/src/buildgraph.rs:575`
`CustomRootProvider::Generated { package, action }` is resolved through `action_id_for` (buildgraph.rs:486-493); when it does not resolve, the root is skipped with `continue` and nothing is reported (buildgraph.rs:580-582). The comment argues this is unreachable because `buildtn` only emits handles it just created, which holds today — but it is the exact path the deferred `build_dep.generate(...).namespace()` spelling will extend, and a silent drop produces a namespace root that never becomes visible with no diagnostic (ENG-2.8). Fix: emit E4414 or E4432 instead of dropping.

`[P3]` **A missing target yields `RootValidity::Missing` without the E4414 the spec requires** — `crates/build/src/roots.rs:351`
`classify` reports E4414 when the product is absent (roots.rs:341-350) but returns `RootValidity::Missing` silently when the product's target is absent (roots.rs:351-353). Phase 44 §18 specifies that `Missing` means "the provider names a package/product absent from the frozen graph (also E4414)". The case is unreachable in the current IR (products and targets are allocated together, buildgraph.rs:544-558), so this is a latent spec disagreement rather than a live defect. Fix: push the same `escape_diagnostic` before returning.

`[P3]` **`cimport` prunes directories this run did not create** — `crates/build/src/cimport.rs:351`
`prune_stale_generated_dirs` removes every directory under the package's `.tn-generated/` that this run's imports do not reference, with the only ownership test being "not in the keep-list" (cimport.rs:370). A concurrent or interrupted build, or a second target's generation in the same workspace, can therefore delete a generated module another run still depends on, and it does so during commands that are supposed to be read-only. Fix: attribute prunable entries to superseded keys recorded in the cache manifest, and skip pruning when the command must not write.

`[P3]` **Cycle detection is unbounded recursion** — `crates/build/src/actions.rs:484`
`visit` recurses once per edge with no depth bound and no explicit stack, so a package with thousands of chained actions overflows the stack instead of reporting E4424 (the package-graph equivalent, crates/pkg/src/graph.rs:939-978, has the same shape). The JSON reader already demonstrates the intended pattern with `MAX_DEPTH` (crates/pkg/src/manifest.rs:682). Fix: iterative DFS with an explicit stack.

`[P3]` **Persisted generation-state keys encode allocation indices** — `crates/build/src/state.rs:9`
`product_state_key`/`action_state_key` render raw `ProductId`/`ActionId` integers into the strings persisted in `session.json`. These are session-local allocation indices, not stable identities: inserting one target or action into `build.tn` renumbers every later product and action, so a restored `("product:3", "action:5")` triple may refer to a different pair on the next run. It fails safe today only because validity also compares the content-derived `ActionKey` (roots.rs:403), but the pattern contradicts the workspace rule that incremental keys must derive from stable paths/identity, never allocation indices (docs/PROJECT_STRUCTURE.md:44-46). Fix: key the state by the product's stable identity (package instance + generated output path) or store the key alongside a graph fingerprint.

## 5. Spec conformance

Governing documents: `docs/plans/phase-44-build-packages.md` §13 (lockfile-side), §14 (default `BuildGraph`), §16 (`build.tn` analysis), §17 (`ActionGraph`, execution, `ActionKey`, hermeticity), §18 (`NamespaceRootTable`, generated-root validity), and `docs/plans/phase-49-ffi-native-abi.md` §7 for `cimport.rs`.

Conformant:

- Default convention and empty builds — buildgraph.rs:495-512 vs §14 (including `src/main.tn` precedence and the "empty build is not an error" rule).
- `ActionKey` framing — actions.rs:335-387 vs §17 ("tool identity … rendered `args`, in order … declared `outputs`, in order … each declared file input's path and content hash … each declared environment input's name (never its value) … target/host configuration … build semantics version"). `NetworkDependent` is unreachable by design (actions.rs:328, §17 "reserved").
- Hermeticity table — actions.rs:320-333 vs design §43 as frozen in §17.
- Namespace providers and validity states — roots.rs:306-410 vs §18; reserved `std` ids allocated after every declared root (roots.rs:248) matches §18.
- E4433 for a failed action and E4410 for a build-dependency tool — execute.rs:32-35, 158-165 vs §17/§16 deferral.
- `action(...).namespace()` spelling — buildtn.rs:453-460 vs the rev-10 banner (the `build_dep.generate(...)` helper form stays deferred).

Disagreements:

- **§17 execution gate vs the 49C write path** — §17 (rev 10) says `tn check` never executes or writes; the 49C stage writes into the package tree on every command (finding 4). phase-49 §7.4 is silent on the command, so this is an unresolved cross-phase conflict, not a code slip.
- **§18 `Missing` "also E4414"** — roots.rs:351-353 returns `Missing` without a diagnostic (finding 7).
- **§17 hermeticity** — the spec classifies non-hermetic actions and rejects them only under `--require-hermetic`; the code adds no execution-side containment, and the recorded SPEC-GAP (execute.rs:81-85) is the only artifact of that ambiguity (finding 3).
- **§13 digest selection vs rev 10/11 generated sources** — the frozen selection rule (every `.tn` below the package root, skipping only `target`/`.git`) now includes generated modules; see the `pkg` review's P1. The code matches the frozen text, so the fix is a phase-document change (CHANGELOG entry + revision bump) per the repo's spec-change rules.

## 6. Test coverage

In-crate unit tests: `actions.rs` 9, `buildgraph.rs` 9, `buildtn.rs` 11, `cimport.rs` 15, `execute.rs` 6, `roots.rs` 11, `state.rs` 1, `native.rs` 0 — 62 total, 2567 of 6616 lines. `native.rs` has no tests of its own but is exercised through `buildgraph.rs`'s `native_abi_link_check_rejects_absent_and_mismatched` (buildgraph.rs:903), which also pins the "unmarked artifacts are never reported" rule.

Driver integration coverage of this crate's surface: `crates/driver/tests/actions.rs` 11 tests, `buildgraph.rs` 10, `namespace_roots.rs` 7, `c_import.rs` 10. These cover the dumps, the E4421-E4424/E4428/E4413/E4420/E4429/E4432/E4923/E4209 matrix, `check`-never-executes, the generated-root spelling, and the Layer C cache across processes.

Important behaviour with no test:

1. **Chained actions** — every `execute.rs` fixture has exactly one action, and no driver test declares an action consuming another action's output. Finding 1 is entirely untested.
2. **Multi-output actions** — `store_outputs`/`restore_outputs` and `outputs_cached` (execute.rs:199-240) are loops; no fixture declares more than one output, so partial-output restore/rollback is unexercised.
3. **Cross-package action execution** — no fixture has actions in two packages, which is precisely the case where the ordering bug bites.
4. **Literal `$`-prefixed arguments** — no test asserts substitution vs. pass-through (finding 3).
5. **`--require-hermetic` at execution time** — no test asserts that a classified action's child environment is or is not constrained.
6. **E4414 ownership escapes for `PackageProduct`/`GeneratedSource` providers** — covered only by the unit test `provider_escaping_package_reports_e4414` (roots.rs:1053), which exercises the `LocalSourceTree` arm; the product arms (roots.rs:339-363) have no direct test.
7. **`GenerationState` round-trip** — tested in the driver (`crates/driver/src/session.rs:359`), not in `build`.

## 7. Risks and technical debt

1. **Action execution ordering (P1, no owner in the docs).** Phase 44 §17 freezes the ActionGraph and its cache but says nothing about execution order; increment 9 landed the executor without an ordering rule or a test. Trigger for a fix: any `build.tn` that chains actions, or any workspace where a root-package action consumes a dependency's generated output.
2. **Executor-level deferral: HOST `build.tn` compilation and build-dependency invocation (E4410).** Owner Phase 44 build; trigger a frozen HOST build API/toolchain ABI after Phase 49A (phase-44 banner). Until then `execute` refuses rather than guesses — correct, but it means the "hermetic build-dependency tool" classification is aspirational.
3. **`build_dep.generate(...).namespace()` helper spelling.** Owner Phase 44 build; trigger Phase 49C (the direct `action(...).namespace()` form is landed). The silent-drop path at buildgraph.rs:580 is the surface this will extend.
4. **Registry/git sources and the remote cache.** Owner Phase 44 packages; trigger a registry-protocol specification. `ActionKey` is already shaped for a content-addressed remote cache, which is the deferral's upside.
5. **Workspace build/test selection and `workspace: true` sources (still E4405).** Owner Phase 44 workspaces; trigger multi-target build orchestration — which is also what would force the executor to order and parallelize actions.
6. **Phase 49C code living in `build`.** `cimport.rs` (1543 lines, ~50% of the crate's non-test body) implements a Phase 49 obligation inside the Phase 44 crate; its remaining deferral (E4210/E4424 generated-import cycle reuse, unreachable from the bounded 49B frontend) is owned by 49C. This is intentional per the crate docs and the layering rule, but it makes `build`'s size and ownership map misleading — and is one reason PROJECT_STRUCTURE.md is stale.
7. **S5 boundary.** Phase 44's executor, cache, and `GenerationState` are build/package foundations, not the S5 compiler runtime utilities; Phase 44 completion does not close S5 (docs/plans/self-hosting-s2-s6-subplan.md:192-195, blocker BLK-7). Any plan that treats these crates as S5 progress is wrong.

## 8. Recommendations

1. **Topologically order action execution** from the producer map `reject_cycles` already builds, then add a driver test with two chained actions in two packages (fixes the P1; smallest coherent change: one sort in `execute::run`).
2. **Make the action cache key package-aware** by folding the package content digest (or `PackageInstanceId`) into `compute_key`, and add a two-member fixture that asserts the second member's output is not the first's cached bytes.
3. **Stop substituting undeclared `$` arguments**: keep `ActionArg::Input` on the executed action so only declared env inputs are expanded, and assert it with a `"$LITERAL"` argument test.
4. **Close the execution-side hermeticity gap** minimally: build the child environment from declared inputs (plus `PATH` for tool resolution) unless the action is `HostDependent`, and add a wait timeout.
5. **Refresh `docs/PROJECT_STRUCTURE.md:66` and `docs/IMPLEMENTATION_PLAN.md:106`** to list `execute.rs`, `cimport.rs`, and `native.rs`, and note that `build` now also carries the Phase 49C provider — the single cheapest way to stop the module map from misleading the next agent.
