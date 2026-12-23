# Phase 44 — Build Graph, Packages & Namespace Roots

> **Revision:** 38 · **Spec:** frozen
> **Implementation status:** Partial (rev38 single-file retained native tests/measured line coverage implemented/verified 2026-11-29; executor-level deferrals; rev 37: `install_dir` (§27) implemented; rev 36: the resource base falls back to the executable's directory (§26 item 6) - implemented; rev 35: `scope_path` (§26) implemented; rev 34: native test parameters (`ProcessContext`/`TestEnv`); rev 33: `tests.root_dir` keeps the package's module root; rev 32: the `tests` block of `package.tn.json` and the per-test clock that starts at the start marker are implemented; rev 31: the native tests of section 25 are implemented for a file and for a package; OPEN-44-T3 and OPEN-44-T4 remain open) — detalhes e histórico: [`docs/status/phase-44.md`](../status/phase-44.md)

<!-- revision-notes -->
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 37 (frozen) - rev 37 (2026-11-25, spec change; **implemented**): §27 adds `target.install_dir(relative)` for an executable: `tn build` copies the executable and each declared scope directory into it, producing the layout of §26 item 6. New codes E4442 and E4443.

> **Revision:** 36 (frozen) - rev 36 (2026-11-25, spec change; **implemented**): §26 item 6: without `TN_PACKAGE_ROOT` the resource base is the directory containing the running executable, so an installed program finds the scope directories placed beside it; the variable stays the development override. No new code.

> **Revision:** 35 (frozen) - rev 35 (2026-11-25, spec change; **implemented**): §26 adds `target.scope_path(name, relative)` in `build.tn`: a named, package-relative directory of an executable or test target, plus the implicit scope `project` (the package root). The scope table is compilation data; at run time a scope resolves against the resource base (`TN_PACKAGE_ROOT` in development). New codes E4440 and E4441; E4435/E4436 also cover a scope directory. Closes OS-Q1 of the Phase 51 design.
>
> **Revision:** 34 (frozen) - rev 34 (2026-11-24, spec change; **implemented**): §25 item 1 states that a test may declare the recognized parameters of Phase 51 §2.15; the generated harness constructs a `std.context.ProcessContext` (the same value `main` receives) and a `std.testing.TestEnv` (the per-test scratch root and package root already exported as `TN_NATIVE_TEST_DIR`/`TN_TEST_PACKAGE_ROOT`) and passes them in declaration order. A test without parameters is unchanged. Tests in `crates/driver/tests/native_tests.rs` cover the single-file and package dispatchers and the E3208 misuse cases.
>
> **Revision:** 33 (frozen) - rev 33 (2026-11-21, spec change; **implemented**): `tests.root_dir` chooses where native test modules are looked for and no longer moves the module root: the module root stays `src` (or the package root), so a test module outside it can import the package's modules; such a module is staged as `<last component of root_dir>.<path>`. A staging name that collides with a module of the root is a report error. CHANGELOG 2026-11-21.
>
> **Revision:** 32 (frozen) - rev 32 (2026-11-21, spec change; **implemented**): the per-test timeout of section 25 starts at the **start marker**, with a separate fixed start-up limit of 60 s from `spawn` (a process slow to start is no longer reported as a test that ran too long); the default per-test timeout is 60 s (OPEN-44-T2 settled); and `package.tn.json` accepts an optional `tests` object (`root_dir`, `timeout`, `max_threads`, `test_mode`) that configures the package runner, **E4401** for an unknown key or a bad value. Precedence: flag, environment variable, manifest, default. CHANGELOG 2026-11-21.
>
> **Revision:** 31 (frozen) - rev 31 (2026-11-20, spec change; **specified, not implemented**): §25 specifies **native tests**: test mode, package-local discovery, one binary per package and one process per test,
> the start marker, the abort classification against the `Pass | Abort` expectation, the timeout, output capture, the
> flags (`--list`, `--filter`, `--exact`, `--skip`, `--test-jobs`, `--test-timeout`, `--no-capture`, `--no-run`), the
> report and the combined native + file summary. The file tests of §21 are unchanged. Open and recorded: the default
> timeout (OPEN-44-T2), the zero-test rule (OPEN-44-T3), native tests with C link inputs (OPEN-44-T4). Nothing is
> implemented; the class moves **Done (with recorded deferrals) -> Partial**.
>
> **Revision:** 30 (frozen) - rev 30 (2026-11-20, spec change; **implemented**): §24 item 4 states the forwarding as built: the declaration is resolved at compile time, and `DefaultAllocator` reaches it through the declared allocator's static `ThreadSafeAllocator` table (the context and table are emitted once per module from the declaration), not by a name lookup. The declaration and its rules (E4439), the `@global_allocator` attribute (Phase 32 §5.5, E3207), the root-only restriction and the `GcAllocator` E2005 are implemented.
>
> **Revision:** 29 (frozen) - rev 29 (2026-11-20, spec change; **implemented**): §24 states the rules of the **global allocator** declaration (`@global_allocator` on a top-level `let` of the root package: exactly one, `ThreadSafeAllocator`, no destructor, foldable initializer) and adds **E4439**. `semantics.no_gc` stays a boolean; naming a type in `semantics` would be E4401. Implemented: the `semantics.no_gc` key (E4401 for an unknown key or a non-boolean), the declaration and its validation, and the `DefaultAllocator` forwarding (rev 30).
>
> **Revision:** 28 (frozen) - rev 28 (2026-11-20, spec change; **specified, not implemented**): the `semantics` object of §2 accepts `no_gc` (boolean), the Phase 20 §13 no-GC mode; an unknown key or a non-boolean value stays **E4401**. No other rule changes.
>
> **Revision:** 27 (frozen) - rev 27 (2026-11-19, spec change; **implemented**): §23 adds `target.abi_baseline("path")` for a TypedNative target, the declared baseline manifest of Phase 53 §2.29 (the major-bump check). It reads nothing at the call and changes no rule of §2-§22.
>
> **Revision:** 26 (frozen) - rev 26 (2026-11-19, spec change; **implemented**): §22 adds the subcommand `tn init`, which writes a minimal package (`package.tn.json` and `src/main.tn`, or `src/lib.tn` with `--lib`) into a directory and never overwrites. It reads and writes no package state beyond those two files, so no rule of §2-§21 changes. Closes gap A44-14 (G44-13). Implemented 2026-11-19 in `crates/driver/src/init_tool.rs` (dispatched in `main.rs` before the shared parser); tests `crates/driver/tests/init.rs`.
>
> **Revision:** 25 (frozen) - rev 25 (2026-11-17, spec change): a declared file input that another action of
> the same package **produces** contributes that action’s `ActionKey` (`action:<sha256:...>`) instead of the
> file content hash (P44.5.12), because at graph-build time the bytes at a produced path are the previous
> build’s product: a C archive keyed that way matched the entry recorded while the old object was current and
> the stale archive was restored (the old code ran; a newly added symbol failed the link with **E4904**). Keys
> are assigned in P44.5.23’s execution order so every producer’s key is final before a consumer’s. rev 24 (2026-11-17, spec change): a `b.c.executable` declares its own C link inputs with `link_c_static`/`link_c_shared`/`link_c_system` (§20.1): a real host links the C libraries it uses, after its TypedNative import library (§20.5 item 4). rev 23 (2026-11-17, spec change): a `b.c.executable` without `link_typednative_library` is **E4432** (Section 20.1); C is a complement of TypedNative and a standalone C executable is refused until a genuine use appears. rev 22 (2026-11-14, spec change; **specified, not implemented**): §21
> (increment 11) declares tests in `build.tn`: `b.test` and `b.test_suite`, with C configuration on the
> suite and never on a test file. Phase 00's directive set is unchanged. The executing runner is **OPEN-44-T1**
> and needs its own design note before code.
>
> **Revision:** 21 (frozen) - rev 21 (2026-11-14, spec change; **specified, not implemented**): §20
> (increment 10) adds the `b.c` group to `build.tn` - C static and shared libraries, object sets, C
> executables, prebuilt and system libraries - with whole-directory sources (`add_source_dir`,
> `add_source_tree`), package-relative paths, link inputs on the `BuildGraph`, and a compile-time `if`
> over the target facts of Phase 33 §13. Directory expansion happens in the stage that freezes the graph,
> so the evaluator of §16 still never reads the file system. Four errors (**E4435**-**E4438**) and two
> warnings (**W4435**, **W4436**) are added to §7. §16's "Deferred" list is updated. Toolchain in v1: clang.
> Design: `docs/design/c-interop-build-design.md`.
>
> **Revision:** 20 (frozen) — rev 20 (Phase 55 rev 15): the Phase 42 `build generator` was retired
> (a declaration of it is **E5508** at parsing), so P44.3.u5's v1 producer is the **build action**
> alone; the parentheticals that named a generator as a second producer, and the `build.tn`
> admission list, are corrected. **E4311**, which rev 19 cited, is retired (Phase 43 rev 14). No
> other rule changes.
> **Revision:** 19 (frozen) — rev 19 (A44-08): the scope of the generated-source validity rule (P44.3.u5) is recorded. In v1 a Phase 42 Layer C generator (`build generator`) is an in-process syntactic expansion (`resolve::loader::expand_generators`) that runs on every compilation, never produces a `Product`, is never persisted, and cannot generate a module, import or export (**E4311**), so it cannot provide a `NamespaceRootProvider::Generated`: no stale generator result can reach module resolution, and there is nothing to record in the `GenerationState`. The rule therefore binds the build-action producers only. It extends to Phase 42 generators when one of two things happens: generated output is persisted across builds (the semantic cache and transactional commit of Phase 42 §13.1) or a generator may provide a namespace root. At that point the generator registers its product in the `GenerationState` under the same `product:`/`action:` keys, so the validity rule stays single and transitive. No behaviour change.
>
> **Revision:** 18 (frozen) — rev 18 aligns §7 and §8 with what the compiler emits and offers; no behaviour changed (A44-05, A44-06, A44-07). (1) **E4415**, **E4425**, **E4426** and **E4430** are *reserved*: no check emits them. A target using a dependency it did not declare fails earlier as the discovery error **E4301** (not E4415); the analysis phase never executes an action and the graph is built once per run, so E4425/E4426 cannot arise by construction; there is no versioned build API to mismatch yet (E4430). (2) **E4420** covers only the reserved `std` root; a custom namespace root named `core` or `alloc` is accepted by the root table and an `import core.x` that resolves to it fails later with Phase 43's **E4313**. (3) The determinism check of §8 is realized by `--emit-build-graph` and `--emit-namespace-roots`; the `tn.explain`/`tn.graph` commands are not provided. (4) **E4411** and **E4427** now have tests (`crates/build/src/buildtn.rs`). CHANGELOG 2026-11-06.
>
> **Revision:** 17 (frozen) — rev 17 makes a local action-cache **hit** conditional on
> two checks the `ActionKey` cannot carry (P44.5.14): every cached output still hashes to
> the digest recorded when it was stored (A44-09), and the host state the entry was
> produced under — declared environment values and the system tool's resolved file —
> still matches (A44-03). The `ActionKey` itself (P44.5.12) is unchanged; a failed check
> re-runs the action and replaces the entry.
>
> **Revision:** 16 (frozen) — rev 16 scopes P44.5.14's "`tn check` never
> executes or writes": the Phase 49C pre-discovery generation (`import c`)
> materializes its translated module under the package's `.tn-generated/<hex>/`
> directory on every command, because that is how a generated root becomes
> visible to Phase 43 discovery (§18). `check` still executes no action and
> writes nothing outside that output directory, which §13 excludes from the
> package content digest, so `check` does not change the package identity.
>
> **Revision:** 15 (frozen) — rev 15 states the **execution order** of declared
> actions (P44.5.23, §17): a topological order of the producer→consumer edges the
> graph derives from each action's declared inputs and outputs, ties keeping
> declaration order; a cycle is already **E4424**. The order was previously only
> entailed (by invariant 3 and the `ActionKey` rule), which let a consumer run
> before its producer and cache a bogus output.
>
> **Revision:** 12 (frozen — from `docs/design/typednative_phase_44_build_packages_design.md` rev 2; rev 12 adds the optional manifest **`layer`** key: a package declares its Phase 50 §2.1 layer (`"core"`/`"alloc"`/`"std"`), validated with the metadata (**E4401** for an unknown value) and taking precedence over the name-derived assignment; no other rule changes)

</details>
> **Dependencies:** Phase 43, Phase 42, Phase 40, current driver/target configuration
> **Inputs:** `package.tn.json` (declarative), optional typed `build.tn`, workspace layout, `tn.lock`
> **Outputs:** `PackageGraph`, frozen `BuildGraph`, `ActionGraph`, `NamespaceRootTable` feeding Phase 43, artifacts, `tn.lock`
> **Estimated effort:** 8–12 weeks (increments 1–8)

---

## 1. Objective

Define the package/build layer above the Phase-43 module system: declarative package metadata, deterministic dependency resolution with a lockfile, optional typed build configuration constructing a frozen `BuildGraph`, target-scoped namespace roots, workspaces, and a diamond-dependency disambiguation rule — **without creating a second module model**. Phase 43 stays authoritative for file→namespace, import binding, `ModuleId`/`DefId` identity, and export visibility.

---

## 2. Scope

**In scope**
<a id="P44.2.u1"></a>
<a id="P44.2.u2"></a>
- `package.tn.json` declarative metadata (data, not code): name/version/deps/classes/files/layer; no lifecycle scripts. A declared `layer` (`"core"`/`"alloc"`/`"std"`, **E4401** for an unknown value) is the package's Phase 50 §2.1 assignment and takes precedence over the name-derived convention; the field is read during metadata validation and changes no execution. An optional `semantics` object (`{ "partial_moves": bool, "strict_memory": bool, "no_gc": bool }`, rev 22; `no_gc` rev 28) declares the package's language-semantics switches; spelling and meaning belong to Phases 20 and 28, and an unknown key or non-boolean value is **E4401** at validation. An optional `tests` object (`{ "root_dir": string, "timeout": integer, "max_threads": integer, "test_mode": "sequential" | "parallel" }`, rev 32) configures the native test runner of §25 (`root_dir` says where test modules are looked for; imports still resolve against the package's module root, rev 33); every key is optional, and an unknown key, a wrong type, a number below 1, an unknown mode or a `root_dir` that is absolute or contains `..` is **E4401**.
<a id="P44.2.u3"></a>
<a id="P44.2.u4"></a>
- Dependency classes: normal / dev / build; path + workspace resolution; `tn.lock`; `--locked` drift rejection.
- Identity lattice: `PackageId → PackageInstanceId → CompilationInstanceId → ActionKey` (nominal identity never varies by target/mode; layout/A1 property queries do).
- `build.tn` (HOST): typed `std.build` / `build.Context` builder API; analysis/execution split; `ActionGraph` with declared inputs/outputs/tools/env; hermeticity classification.
- `NamespaceRootTable` per target as the bridge `PackageGraph/BuildGraph → Phase 43 ModuleGraph`.
- `internal` visibility (Module < Package < Public); public API leak validation.
- Workspaces: shared lockfile, independent member packages.
- Single-file and multi-file no-manifest synthetic-package modes.

**Out of scope**
<a id="P44.2.u5"></a>
- Registry service, publishing, remote cache, remote execution, full sandbox, watch mode, peer/optional dependencies, feature unification, target-conditional package blocks, shell lifecycle scripts, re-export maps, stable binary ABI.

---

## 3. Data model

<a id="P44.3.u1"></a>
<a id="P44.3.u2"></a>
<a id="P44.3.u3"></a>
<a id="P44.3.u4"></a>
```text
PackageId(u32) · PackageInstanceId(u32) · CompilationInstanceId(u32)
TargetId · ProductId · ArtifactId · ActionId · NamespaceRootId

PackageData      { id, instance, name, version, dependencies: [PackageDependency{local_name, class: Normal|Dev|Build, requirement, resolved}] }
NamespaceRoot    { id, name, provider: sum { StandardLibrary | LocalSourceTree{package, source_root} | LocalSubtree{..relative} | PackageProduct(pid) | GeneratedSource(pid) } }
BuildAction      { tool: ToolRef, inputs: [ArtifactId], outputs: [ArtifactId], args, env: [EnvInput], execution: ExecutionConstraint }
Visibility       = sum { Module | Package | Public }        // Module < Package < Public
ByProduct(t)     { executable, library, test targets }
```

- **Nominal declaration identity** (`PackageInstanceId + ModuleId + DefId + substitutions`) is independent of `CompilationInstanceId`; only physical/codegen identity (layout, ABI, TypeInfo representation, Phase-35 A1 property queries such as `T.Size`/`T.Align`) depends on the instantiated `CompilationInstanceId`. Phase-42 meta-cache keys unify onto CIID.
<a id="P44.3.u5"></a>
- A generated `NamespaceRootProvider::Generated` is valid iff its producing `Product` is valid; a stale/invalidated generation result is never visible to module resolution, regardless of producer (Phase-42 Layer C generator or Phase-44 BuildAction — one transitive rule). (Rev 20: in v1 only build actions produce a `Product`. The Phase 42 generator that rev 19 named was retired - a `build generator` declaration is **E5508** at parsing (Phase 55 §2.4) - so nothing else has a validity state to record until a future producer persists generated sources.)

---

## 4. Interfaces

- **To Phase 43:** `NamespaceRootTable` finalized **before** module discovery; namespace aliases preserve `ModuleId`/`DefId`/`TypeId`; local aliased roots replace any need for `../../`; source imports unchanged.
- **To Phase 42:** generation runs after build/module structure is fixed; CIID unification; generated-source validity rule (§3).
- **To target/backend config:** HOST tools vs TARGET artifacts are distinct; build configurer compiled/cached for HOST; target code follows TARGET configuration.
- **To Phase 45:** `static`/global identity composes with CIID (see phase-45 §Dependencies).

---

## 5. Algorithm (by increment, preserving build order)

<a id="P44.5.1"></a>
1. **Package metadata** — parse/validate `package.tn.json`; `PackageId`; dependency classes; path deps; `PackageGraph`; cycle diagnostics (E4407).
<a id="P44.5.2"></a>
2. **Lockfile** — `tn.lock` exact resolution (version + source + hash);
   `--locked` rejects drift (E4408); content-hash mismatch (E4409); syntax,
   digest algorithm, `--locked` semantics, and `--write-lock` writing in §13.
3. **Default BuildGraph** — no `build.tn` required; default executable/library/test convention lowers to the same IR as custom builds.
4. **Custom `build.tn`** — compiled for HOST; `import std.build`; `build.Context` builder API (`b.executable/library/dependency/namespace/namespace_path/action/env/input_file`); target-scoped dependency exposure (`game.namespace("physics", physics.namespace())`). Increment 4 statically analyzes the `build` entry point and freezes the executable/library/dependency/source/namespace/namespace_path subset (§16); HOST compilation, `action`/`env`/`input_file`, and execution are deferred.
5. **ActionGraph** — `BuildAction` declares inputs/outputs/tools/env **before** execution; action cycles (E4424) and output collisions (E4423) rejected; local cache keyed by deterministic `ActionKey`; undeclared env/fs inputs rejected (E4421/E4422). Increment 5 freezes the declaration/validation/`ActionKey` surface without execution or an on-disk cache (§17); hermeticity enforcement is behind `--require-hermetic` (E4428).
6. **Generated namespace roots** — `GeneratedSource/GeneratedNamespace`
   attached to targets (E4429 collisions). Increment 6 finalizes the
   per-target `NamespaceRootTable` (reserved `std`, explicit roots, generated
   visibility, E4413/E4414/E4420/E4429) and models generated validity from the
   producing action's `ActionKey` (§18); the `build.tn` spelling that attaches
   a generated source product is landed (increment 9) and the finalized table
   is consumed by Phase 43 discovery (rev 11, §18).
<a id="P44.5.20"></a>
7. **Package visibility** — `internal` valid iff `caller.PackageId == declaration.PackageId` (filesystem/workspace proximity never qualifies); public API may not expose lower-visibility types (E4417).
<a id="P44.5.21"></a>
8. **Workspaces** — member discovery; shared lockfile; workspace build/test; members remain independent `PackageId`s (E4418/E4419). Increment 8 implements literal + trailing-`*` directory-pattern discovery, independent member packages, the shared root `tn.lock`, and member-path invocations (§19); `workspace: true` dependency sources stay deferred.

<a id="P44.5.24"></a>
9. **C libraries** (increment 10, rev 21, specified, not implemented) - the `b.c` group, whole-directory sources, link inputs on the `BuildGraph` and `if` over target facts in `build.tn` (§20).
<a id="P44.5.25"></a>
10. **Tests** (increment 11, rev 22, specified, not implemented) - `b.test` and `b.test_suite` (§21).

<a id="P44.5.22"></a>
Edge cases: package dependency cycles; diamond dependencies of same display name (diagnostic disambiguates canonical name + resolved version, then source/content identity); `build.tn` cannot import target source as a build dependency (E4411); undeclared package requested (E4412); HOST/TARGET tool misuse (E4427); non-hermetic actions rejected under `--require-hermetic` (E4428).

---

## 6. Invariants

Core invariants (design §90/§109, frozen verbatim in intent):
1. `PackageGraph` frozen before `build.tn` evaluation; `build.tn` sees only declared build dependencies.
<a id="P44.6.2"></a>
2. Build analysis does not execute actions; actions declare dependencies before execution.
<a id="P44.6.3"></a>
<a id="P44.5.16"></a>
3. An artifact has at most one producing action; package and action graphs are acyclic.
4. Namespace roots finalize before `ModuleGraph` discovery; aliases (namespace and package) never change `ModuleId`/`DefId`/`TypeId`/package identity.
5. Target dependency visibility is explicit per target; source imports cannot access missing roots.
6. HOST/TARGET separation; package visibility keys on `PackageId`; workspace membership never weakens encapsulation.
7. `std` reserved. Default and custom builds share one `BuildGraph` IR.
<a id="P44.5.15"></a>
8. Package metadata is data (no execution, env reads, network, hooks); build customization is typed TypedNative.
<a id="P44.6.9"></a>
9. `PackageInstanceId` never varies by target/host/feature/mode; only `CompilationInstanceId` does.
10. No `../../` semantics, no re-export map, no lifecycle scripts; registry/sandbox/remote-cache remain compatible extensions.

---

## 7. Diagnostics — reserve `E44xx`

| Code | Meaning |
|---|---|
| E4401 | invalid/missing package metadata |
| E4402 | invalid package name |
| E4403 | invalid package version |
| E4404 | incompatible compiler version |
| E4405 | dependency resolution failed |
| E4406 | dependency source unavailable |
| E4407 | package dependency cycle |
| E4408 | lockfile out of date (`--locked`) |
| E4409 | content hash mismatch |
| E4410 | build dependency unavailable |
| E4411 | build.tn cannot import target source |
| E4412 | undeclared package requested by build.tn |
| E4413 | namespace root collision |
| E4414 | namespace root escapes package ownership |
| E4415 (reserved, no emitter) | target uses unavailable dependency |
| E4416 | package-internal item used across PackageId |
| E4417 | public API leaks package-internal declaration |
| E4418 | invalid workspace member |
| E4419 | duplicate workspace package |
| E4420 | reserved `std` root collision |
| E4421 | undeclared build environment input |
| E4422 | undeclared build filesystem input |
| E4423 | action output collision |
| E4424 | action dependency cycle |
| E4425 (reserved, no emitter) | BuildGraph mutation after freeze |
| E4426 (reserved, no emitter) | action executed during analysis |
| E4427 | invalid HOST/TARGET tool usage |
| E4428 | non-hermetic action rejected |
| E4429 | generated namespace collision |
| E4430 (reserved, no emitter) | build API version mismatch |
| E4431 | conflicting/invalid visibility modifier (`internal export`, `internal import`) |
| E4432 | invalid or unsupported `build.tn` (malformed signature, unsupported construct, unknown builder operation, invalid path) |
| E4433 | build action execution failed (tool missing, nonzero exit, or a declared output was not produced; action execution is rev-10 increment 9) |
| E4434 | an action declared by a dependency package was not run because dependency actions are disabled unless `--allow-dependency-actions` is given (rev 13) |
| E4435 | a declared C source file, C source directory, include directory, test directory or `scope_path` directory does not exist (rev 21, §20.2, §21; rev 35, §26) |
| E4436 | a C source operation was given the wrong kind of path: a directory to `add_source_file`, a file to `add_source_dir`/`add_source_tree`, or a file that is not `.c` (rev 21, §20.2); a `scope_path` that names a file (rev 35, §26) |
| E4437 | a C compilation failed; carries the compiler's text and names the library and file (rev 21, §20.7) |
| E4438 | a `link_c_*` call was given a library of the wrong kind (rev 21, §20.1) |
| E4440 | an invalid `scope_path` name: empty, with whitespace or a path separator, repeated in one target, or the reserved name `project` (rev 35, §26) |
| E4441 | a string-literal scope name that the target does not declare, passed to `open_scope` (rev 35, §26; reported when a program is built, run, tested or checked (`tn check` of an input that names `open_scope` resolves the owning target's table through the build graph); Phase 51 §2.21) |
| E4442 | the `install_dir` of a target equals, contains or lies inside one of its `scope_path` directories (rev 37, §27) |
| E4443 | copying the executable or a scope directory into the `install_dir` failed (rev 37, §27) |
| W4435 | `exclude_source` named a path the expansion did not produce (rev 21, §20.2) |
| W4436 | a target fact was compared with a string the compiler does not recognize as a value of that fact (rev 21; Phase 33 §13 item 5) |

---

## 8. Test plan

- Workspace fixtures under `tests/packages/`: simple package (metadata only); custom `build.tn` (shader/proto generation examples §93/§95); target-scoped deps (§94 editor-game); workspace multi-member; single-file and no-manifest multi-file modes.
- Lockfile fixture `tests/packages/chain/app/tn.lock`: the committed lockfile must equal the canonical rendering of the resolved chain; CLI `--locked` checks cover a match, drift (**E4408**), a tampered hash (**E4409**), and a malformed lockfile (**E4401**).
- `mir-check`/compile-fail: the E4401–E4430 matrix from §7.
<a id="P44.8.u1"></a>
- Determinism: identical inputs → identical `BuildGraph` inspection dump; the inspection dumps (`--emit-build-graph`, `--emit-namespace-roots`) are stable. (**Rev 18:** the `tn.explain package|dependencies|build` and `tn.graph *` commands are not provided.)
<a id="P44.8.u2"></a>
- Incremental: input change → `ActionKey` change → affected actions only.
<a id="P44.8.u3"></a>
- Backend differential: default vs custom builds produce functionally equivalent artifacts.

## 9. Acceptance (DoD)

All 28 DoD items of design §107 must hold (declarative metadata; `PackageId` identity; three dependency classes; deterministic path/workspace resolution; `tn.lock` + `--locked`; cycle diagnostics; optional `build.tn`; default→BuildGraph; HOST configurer; build-dep isolation; analysis/execution split; declared actions; executable/library/test targets; per-target `NamespaceRootTable`; selective per-target exposure; local aliases; identity-preserving aliases; reserved `std`; generated roots attached; Phase-43 discovery from finalized roots; Phase-42 generation after structure; `internal` within `PackageId` only; no public-internal leakage; independent workspace members; alias-invariant identity; deterministic graph inspection).

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| `build.tn` API churn (naming explicitly provisional) | freeze *semantics* of builder ops, not spellings; doc Open item; version-key caches (E4430) |
| Incremental/caching bugs | ActionKey determinism tests; content-addressed artifacts from day one |
| Hermeticity gaps | classification first, enforcement behind `--require-hermetic`; E4428 at declaration time |
| Two build models drift | one `BuildGraph` IR — default convention lowers through the same path; differential tests |
| Identity lattice confusion (CIID vs PIID) | unit tests pinning nominal-invariance (same PIID across targets → same defs; different CIID → re-layout only) |

## 11. Frozen decisions

1. Package metadata is data, not code; no lifecycle scripts/hooks.
2. `build.tn` optional; analysis/execution split; actions declare inputs/outputs/tools/env before execution.
3. Identity lattice: PIID target-independent, CIID layout-scoped; nominal vs physical identity separation.
4. Visibility `Module < Package < Public` via `internal`; no workspace-based visibility beyond that.
5. Namespace roots explicit per target; finalized before module discovery; aliases identity-preserving.
6. `std` reserved; default/custom builds share one BuildGraph IR.
7. Generated source enters only through explicit graph products; one validity rule for all producers.
8. Path/workspace dependencies suffice for MVP; abstractions stay registry-compatible.
9. No `exports` map / re-export; no shell lifecycle scripts.

## 12. Open decisions

- `@must_acknowledge`-style naming is not applicable here; specifically: **builder API spellings** (`std.build`, `build.Context`, method names; design §83–§95 examples remain provisional), **package metadata filename** (`package.tn.json` provisional), **friend-package / package-group visibility** (design §71.1 — later phase), **full sandbox** and **remote cache/watch** implementations (models stay compatible), and **registry protocol** details.

## 13. Lockfile format, content hash, and `--locked` (increment 2)

The lockfile model, parser, and verification live in the driver's
`packages::lockfile` submodule (with the SHA-256 digest in
`packages::digest`), sharing the existing dependency-free JSON reader and its
nesting limit rather than growing `packages.rs` further.

`tn.lock` lives beside the root package's `package.tn.json` and records the
exact resolution of the frozen `PackageGraph` (design §20–§23). It is UTF-8
JSON with a deterministic shape:

```json
{
  "version": 1,
  "packages": [
    {
      "name": "app",
      "version": "0.2.0",
      "source": "path+.",
      "hash": "sha256:4561…0dc9",
      "dependencies": [
        { "name": "lib", "version": "0.1.0", "source": "path+../lib" }
      ]
    }
  ]
}
```

- `version` is the lockfile format version; currently the number `1`. A
  different value is malformed (**E4401**).
- `packages` lists every package of the graph (the root package included),
  sorted by canonical name, then semantic version, then source, so identical
  graphs render byte-identical lockfiles. Duplicate entries, unknown fields,
  missing fields, invalid names/versions, and invalid hashes are **E4401**.
- `source` is `path+<relative>` — the package directory relative to the
  lockfile's directory (`.` is the root package) — or `workspace`, reserved
  until workspace resolution lands. Paths use `/` separators on every host.
- `hash` is `sha256:<64 lowercase hex digits>` (see below).
- `dependencies` records every resolved edge as canonical name + exact
  version + source, deduplicated and sorted the same way; dependency classes
  are not part of lockfile identity.

<a id="P44.5.3"></a>
### Content hash

The digest is a dependency-free SHA-256 over a domain-separated framing of the
package's source:

- prefix `typenative-package-v1\0`;
- then, for each selected file in sorted `/`-separated relative-path order:
  the bytes `file\0`, the relative path, `\0`, the file length as a
  little-endian `u64`, and the file bytes after `\r\n` → `\n` normalization.

Selected files are the package's own `package.tn.json` plus every `.tn` file
below the package root, recursively; the **root** `target/` directory, every
`.git` directory, the generator's `.tn-generated/` directory, and all symlinks
are skipped — a *nested* directory named `target` is an ordinary source
directory and is hashed (rev 13). The digest is content-only, newline-normalized, and
timestamp-free, so identical trees hash identically on every run and platform
(including checkouts with `core.autocrlf`); a missing or unreadable source
reports the existing **E4406** for dependencies and **E4401** for the root
package.

### `--locked`

`tn build|check|test --locked` requires `tn.lock` to match the resolved graph:

- absent lockfile → **E4408**;
- a package that is missing, extra, or whose version, source, or resolved
  dependencies differ → **E4408**;
- a structurally matching package whose recorded hash differs from the
  current source digest → **E4409**;
- a malformed lockfile → **E4401** regardless of `--locked`.

Without `--locked` the lockfile is still parsed when present (so corruption is
reported as **E4401**), but no drift or hash diagnostics are emitted and
nothing is written unless `--write-lock` is given. `check` never modifies the
filesystem.

<a id="P44.5.4"></a>
### Writing `tn.lock` (rev 11)

`tn build|run --write-lock` writes/refreshes the canonical rendering of the
resolved `PackageGraph` to `tn.lock` beside the root manifest (the workspace
root manifest for a workspace; a member invocation writes the shared root
lockfile). Writing happens only after package resolution succeeds, so a graph
with metadata/dependency diagnostics writes nothing; `--write-lock --locked`
verifies before writing, so an out-of-date lockfile still fails **E4408**/
**E4409** rather than being silently refreshed. `--write-lock` on `check` (and
on `fmt`/`lint`/`test`) is rejected at argument parsing, because those commands
must not write. Single-file and no-manifest synthetic modes have no lockfile
involvement. A write failure (unwritable directory, IO error) is reported as
**E4401** with the target path; this code choice is recorded as a spec gap in
the delivery report because the frozen E44xx table has no lockfile-write code.
The file content is byte-identical to §13's canonical rendering, so a second
`--write-lock` run produces no changes.

Single-file and no-manifest multi-file modes have no
lockfile involvement, and the `tn test` runner honors `--locked` both on the
command line and via `//@ compile-flags: --locked`.

## 14. Default `BuildGraph` (increment 3)

A package without `build.tn` is lowered to the frozen `BuildGraph` (design
§25–§33, §79) by the driver's `buildgraph` module, deterministically from the
`PackageGraph`; default and custom builds share this one IR. The graph models
`targets`, `products`, `artifacts`, and `namespace_roots` (design §33);
`actions` arrive with increment 5. This is a data/analysis stage: nothing in
the graph changes codegen today.

<a id="P44.5.5"></a>
**Default convention.** For each package, in `PackageGraph` order (so
`TargetId`/`ProductId`/`ArtifactId`/`NamespaceRootId` are stable for identical
inputs):

- the default source root is `src/` (design §26);
- a package with `src/main.tn` yields one `Executable` target rooted at
  `src/main.tn` (design §27), with one executable product, one executable
  artifact, and one local-tree namespace root for `src/`;
- otherwise, a package with at least one `.tn` file below `src/` (recursively,
  skipping `target`/`.git` directories and symlinks) yields one `Library`
  target rooted at `src/`, with one library product, one library artifact, and
  one local-tree namespace root for `src/`;
- `src/main.tn` takes precedence over library modules;
- a package with neither is an **empty build** (no targets, no diagnostics).
  The frozen diagnostic table has no code for "package with no source", and the
  design treats a `src/`-only package as a complete library, so an empty
  package is not an error.

`TargetKind::Test` is modeled in the IR but no default test target is
synthesized yet; default test construction arrives with later increments.
Target roots and namespace-root source roots are portable paths relative to the
owning package root, so the inspection dump never embeds absolute paths.

**Debug surface.** `tn check|build|run --emit-build-graph` prints the
deterministic dump on stdout (`build-graph targets=…` followed by one line per
target, product, artifact, and namespace root). Identical inputs render
byte-identically. The flag does not alter any other compile behavior;
single-file and no-manifest synthetic modes are unchanged (a synthetic package
without `src/` is an empty build).

## 15. Package visibility: `internal` (increment 7)

Visibility is a three-level order (design §72–§74):

| Modifier | Level | Visible from |
|---|---|---|
| (none) | `Module` | the defining module only |
| `internal` | `Package` | any module whose `PackageId` equals the declaration's |
| `export` | `Public` | any module |

`internal` is a top-level, contextual modifier written before a declaration
(`internal struct CompilerArena { … }`, `internal function …`). It is modelled
as a transparent `Item::Internal` wrapper around the wrapped item, exactly like
the Phase 43 `Item::Export` wrapper; resolution records the wrapped `DefId` in
`Resolution::internal` (public wrappers go to `Resolution::exported`). The
parser rejects `internal export`/`export internal` and `internal import` with
**E4431** (`internal` and `export` are mutually exclusive, and visibility does
not apply to imports). `tn fmt` round-trips both wrappers.

Package membership comes from the frozen `PackageGraph`, not from the
filesystem: `PackageGraph::package_for_path` returns the **deepest** package
root that is a prefix of a module's source file, so a dependency package nested
inside the root package's tree is still a distinct `PackageId`. Filesystem
proximity and workspace membership never grant access (design §71, §73).

- **E4416** — using an `internal` declaration from a different `PackageId`, at
  the use site (import, qualified path, or type/value reference); the
  diagnostic names the defining package.
- **E4417** — an exported (`Public`) API whose surface names a declaration that
  is only package-internal. This extends Phase 43's `check_export_leaks`
  mechanism rather than adding a parallel one.

### E4307 / E4417 partition

Both diagnostics validate an exported API's surface (signature types,
predicates, const references, and overload-group members; function bodies are
excluded):

- **E4307** (Phase 43 §33, unchanged) — the exported API exposes a
  **module-private** declaration, i.e. one with no visibility modifier owned by
  the same module.
- **E4417** (Phase 44) — the exported API exposes a **package-internal**
  (`internal`) declaration, whether it is owned by the same module or imported
  from another module of the same package.

An `internal` API is not leak-checked: only `export` produces a public surface
(`Module < Package < Public` means a package API may expose module-private
declarations, and Phase 43 never validated non-exported surfaces).

### No-manifest / single-package mode

With no manifest, or with a manifest whose graph has one package, every module
shares package `0`, so `internal` is visible graph-wide and programs without
`internal` are unchanged. `import` still governs module visibility; `internal`
only adds package visibility, and the two are never conflated.

## 16. Typed `build.tn` analysis (increment 4)

A package root may contain an optional `build.tn` (design §28–§32). When one is
present, it replaces the default `src/`/`src/main.tn` convention for that
package; the custom targets are lowered through the **same** [`BuildGraph`] IR
as the default, so the two share products, artifacts, namespace roots, and the
`--emit-build-graph` dump. A package without `build.tn` is unchanged.

`build.tn` is ordinary TypedNative parsed by the ordinary parser. Its entry point
is:

```tn
import std.build;

export function build(write b: build.Context) {
    ...
}
```

The `build` entry point takes exactly one `build.Context` parameter; the return
type is optional and the body returns nothing. `build` is a contextual keyword
(Phase 42 `build input`; `build generator` is retired, Phase 55 §2.4), so increment 4 admits it wherever an
ordinary identifier is expected in a name or path position — required for
`std.build`, `build.Context`, and `function build`. Other declarations in
`build.tn` are permitted but not evaluated.

<a id="P44.5.8"></a>
### Frozen `std.build` surface

`std.build` is a synthetic built-in module (its source is embedded in the
driver, not read from disk), so `import std.build;` resolves instead of the
reserved-root **E4313** or missing-module **E4301**. The design's builder
spellings are explicitly provisional (design §83–§95); increment 4 freezes this
subset, using positional arguments rather than the design's provisional
struct-literal form:

| Call | Result |
|---|---|
| `b.source(relative: string)` | `build.Source` — a package-relative source file or directory |
| `b.dependency(name: string)` | `build.Dependency` — a declared normal/dev dependency |
| `b.executable(name: string, root: build.Source)` | `build.Target` (`Executable`) |
| `b.library(name: string, root: build.Source)` | `build.Target` (`Library`) |
| `dep.namespace()` | `build.Namespace` — the dependency package's `src/` tree |
| `target.namespace(name: string, provider: build.Namespace)` | adds a named root for a dependency namespace |
| `target.namespace_path(name: string, relative: string)` | adds a named subtree root of the package's own tree |

<a id="P44.5.9"></a>
`build.Context` (with `build.Source`, `build.Dependency`, `build.Namespace`,
and `build.Target`) is the only surface; the module type-checks `build.tn`
against it. Each custom target also receives an implicit local-tree namespace
root for the package's own source tree (the directory owning the target root),
matching the default convention; explicit roots follow in source order. Target
names and namespace names must be non-empty and free of whitespace and path
separators.

<a id="P44.5.6"></a>
### Analysis, not execution

Evaluation is a **restricted static evaluator**, not an interpreter: it walks
the `build` body as a straight-line sequence of builder calls and `let`
bindings, constructing graph nodes (design §32). It never executes build
actions, invokes user code, or reads the host filesystem, environment, or
network. Supported statements are `let <name> = <builder-call>;`, expression
statements that are builder calls, and a bare `return;`. Supported expressions
are string literals, in-scope bindings, and builder method calls; nothing else
(branches, loops, arithmetic, closures, user functions) is evaluated.

Diagnostics (all deterministic, none of which executes user code):

- **E4432** — malformed `build.tn`: a missing/duplicate/unexported `build`
  entry point, a signature that is not one `build.Context` parameter, an
  unsupported construct, an unknown builder operation, a non-literal argument,
  or an invalid target/namespace name.
- **E4412** — `b.dependency(...)` or an `import` naming an undeclared package.
- **E4411** — `build.tn` importing a normal/dev (target) dependency.
- **E4410** — invoking a declared build dependency (deferred).
- **E4414** — a `source`/`namespace_path` that escapes the package root.
- **E4427** — using a `buildDependencies` entry as a target dependency.

<a id="P44.5.7"></a>
Build analysis runs after the frozen `PackageGraph` and before module discovery;
`build.tn` sees only declared build dependencies (design §29, invariant 1). The
stage is a data/analysis stage: it has no codegen effect, and no `ActionGraph`,
generated source, or `NamespaceRootTable` is produced yet.

### Deferred

`build.tn` is not compiled for HOST or executed. System-tool actions execute at
`tn build`/`tn run` time (increment 9, §17), but there is no HOST
`build.tn` compilation, no build-dependency invocation/execution
(`build_dep.generate(...)`; an invoked build-dependency tool reports **E4410**),
no `b.install`/`b.run`/`b.input_dir`, and no target-scoped `use`; `b.test`, `b.test_suite` (§21, rev 22) and the `b.c` group (§20, rev 21) are specified and not implemented.
Generated namespace roots can be declared and are validated (increment 9, §18),
and the finalized `NamespaceRootTable` is consumed by Phase 43 module discovery
(rev 11, §18). The evaluator's surface validation is self-contained rather than
routed through the general `ty` pipeline; full type-checking and HOST
compilation remain later increments.

## 17. `ActionGraph`: declared actions (increment 5)

A package's `build.tn` may declare build **actions** (design §40–§48). Actions
are lowered into a frozen `ActionGraph` alongside the `BuildGraph`; lowering is
a data/analysis stage with no codegen effect and no execution (design §44,
§90). The graph is exposed by `--emit-build-graph`, which prints the
`BuildGraph` dump followed by an `action-graph actions=<N>` dump.

<a id="P44.5.14"></a>
**Execution (increment 9, rev 10).** `tn build`/`tn run` execute the frozen
actions; `tn check` executes no action and writes nothing outside the
generator's output directory. Each action is satisfied from a
content-addressed local cache keyed by its deterministic `ActionKey` under
`<workspace>/target/tn_incr/actions/<hex>/`, or run through a `system_tool`
resolved from `PATH` with the package root as its working directory. Declared
environment inputs are substituted from the host at execution (their values
never enter the key). A cache **hit** (rev 17) requires more than the key: the
entry's recorded per-output digests must match the cached files (A44-09), and its
recorded host state — a digest of each declared environment input's value and of
the system tool's resolved path, size and modification time — must match the
current host (A44-03); otherwise the action re-runs and replaces the entry. On success every `GeneratedSource` product the action
produces is recorded as current in `GenerationState`, so the next
`NamespaceRootTable` finalization marks its root visible (§18). A failure —
tool missing, nonzero exit, or a declared output not produced — is **E4433**.

**The generated-source exception (rev 16, P44.5.14).** One stage writes on every
command, including `check`: the Phase 49C restricted pre-discovery generation for
`import c` writes each translated module to the package's
`.tn-generated/<ActionKey-hex>/<alias>.tn` before Phase 43 discovery, because
that directory is the generated root discovery reads. The rule above is
therefore scoped to *actions* and to every path outside that directory:
`check` executes no action, writes no artifact, and leaves the package digest
unchanged — §13 excludes `.tn-generated/` from the content digest, so the
generator's output can never alter package identity or satisfy an unrelated
build. A stage that could write anywhere else during `check` remains forbidden.

**Whose actions run (rev 13).** Only the **root** package's actions execute by
default. An action declared by a dependency package's `build.tn` is a host
process specified by another party, so it is **not run** — not even when its
`ActionKey` is in the local cache — and is reported as **E4434**, naming the
dependency, the action and the tool. `tn build`/`tn run` accept
`--allow-dependency-actions` to trust and run dependency actions; `tn check`
executes nothing in either case. **Environment (rev 13).** The child process
does not inherit the host environment: it receives the baseline needed to start
a tool (`PATH`, `PATHEXT`, `SystemRoot`, `ComSpec`, `TEMP`, `TMP`, `TMPDIR`)
and the environment inputs the action declared with `b.env(...)`. A
build-dependency tool is not invoked and reports **E4410** (HOST compilation is
deferred).

<a id="P44.5.23"></a>
**Execution order (rev 15).** Actions execute in a **topological order** of the
producer→consumer edges the graph derives from each action's declared inputs and
outputs: an action whose declared input is another action's declared output runs
after that producer. Actions with no ordering constraint between them keep
declaration order (a stable topological sort). The order is total because a
cycle is already rejected as **E4424** at graph validation. The order is what
makes the content-addressed cache sound: a consumer that ran before its producer
would fold an `unresolved` input into its `ActionKey` and cache a bogus output.

### Frozen action builder spelling

The design's `b.action({ … })` struct-literal form (design §41) is explicitly
provisional and is **not** TypedNative syntax (brace expressions are blocks), so
increment 5 freezes a positional form on the same `build.Context` surface:

| Call | Result |
|---|---|
| `b.system_tool(name: string)` | `build.Tool` — a host tool (`HostDependent`) |
| `b.build_dependency(name: string)` | `build.Dependency` — a declared `buildDependencies` entry |
| `dep.tool(name: string)` | `build.Tool` — a tool provided by that locked build dependency |
| `b.env(name: string)` | `build.Input` — a declared environment input |
| `b.input_file(relative: string)` | `build.Input` — a declared package-relative file input |
| `b.action(tool, inputs, outputs, args)` | declares one action; `inputs`/`outputs`/`args` are arrays |

`outputs` and `args` are string literals; `args` may also reference declared
input values (which render as the input path or `$NAME`). `b.action` returns a
value that may be bound with `let` but carries no methods yet (generated
namespace roots are deferred). The restricted evaluator accepts array
expressions only as `b.action` arguments; any other construct is **E4432**.
`b.input_file` paths stay inside the package root (**E4414**); tool and env
names must be non-empty and free of whitespace/separators (**E4432**).

<a id="P44.5.11"></a>
### Validation

All validation runs during analysis; it never executes a tool or reads the
host environment/network.

- **E4421** — an action argument references an environment input that was not
  declared with `b.env(...)` and passed in the action's `inputs`.
- **E4422** — an action argument references a filesystem input that was not
  declared with `b.input_file(...)` and passed in `inputs` (a `b.source(...)`
  is target source, never a declared build input).
- **E4423** — two actions declare the same output path (per package). An
  artifact has at most one producing action (invariant 3).
- **E4424** — action dependency cycles: an action output feeds an upstream
  action input, reported with the readable action chain. Package and action
  graphs are acyclic (invariant 3).
- **E4428** — under `--require-hermetic`, a non-hermetic action is rejected.
  The flag defaults off; without it, non-hermetic actions are only classified.

<a id="P44.5.13"></a>
### Hermeticity (design §43)

| Classification | Cause |
|---|---|
| `Hermetic` | a content-addressed build-dependency tool with no environment inputs |
| `HostDependent` | a system tool, or any declared environment input |
| `Unknown` | a build-dependency tool whose package is not content-addressed |
| `NetworkDependent` | reserved; no networking builder op exists yet |

<a id="P44.5.12"></a>
### `ActionKey` (design §42)

Every action gets a deterministic `ActionKey` (`sha256:<hex>`) over a
domain-separated framing of:

- tool identity — `system:<name>`, or a build dependency's canonical name and
  package content hash plus the tool name;
- the rendered `args`, in order;
- the declared `outputs`, in order;
- each declared file input’s path and **identity** (rev 25): the content hash of
  a file the package owns (newline-normalized, like the package digest), or the
  `ActionKey` of the action that produces it when another action of the same
  package declares that path as an output — at graph-build time the bytes there
  are the previous build’s product — and each declared environment input’s name
  (never its value);
- the target/host configuration (`--target-triple`, `--target-cpu`,
  `--target-feature`);
- the build semantics version (`typenative-action-v1`, version `1`).

Keys are assigned after the graph is lowered, in the execution order of
P44.5.23, because a consumer’s key names the actions that produce its inputs.
Identical inputs therefore produce byte-identical keys across runs and hosts.
Increment 9 keys the local action cache (§17) by this `ActionKey` for
`tn build`/`tn run`; `check` still computes the key without writing files. A
missing input file is folded in as an `unresolved` marker so the key stays
deterministic.

## 18. `NamespaceRootTable` and generated-root validity (increment 6)

The flat `BuildGraph::namespace_roots` list is finalized into the per-target
`NamespaceRootTable` (design §49–§51, §67.1, §68) by the driver's
`namespaceroots` module. Finalization runs after the `BuildGraph` freezes and
after the `ActionGraph`, but **before** Phase 43 module discovery; it is a
data/analysis stage with no codegen effect and never executes an action.

### Table and providers

Each normal target owns a `TargetRootTable { target, package, roots }` where
`roots` is the deterministic `name -> NamespaceRootId` binding sorted by name:
the names are the first import segments the target may use. Every target
receives the reserved `std` root (`NamespaceRootProvider::StandardLibrary`,
design §51). Outputting a table id per declared root keeps ids globally unique;
the reserved `std` ids are allocated after every declared root.

The provider model (design §50) is:

| Provider | Meaning |
|---|---|
| `StandardLibrary` | the reserved `std` root every target receives |
| `LocalSourceTree { package, source_root }` | a package's own or bound dependency's source tree |
| `LocalSubtree { package, source_root, relative }` | a `namespace_path` subtree alias |
| `PackageProduct(ProductId)` | a dependency target's product |
| `GeneratedSource(ProductId)` | a generated source product |

The inherited default-root dump token is `local-source-tree` (renamed from
`local-tree` when the design variant name landed); `local-subtree` is
unchanged.

<a id="P44.5.18"></a>
### Generated-root validity (design §67.1)

A `GeneratedSource(product)` root is visible to module resolution iff a
**recorded generation result** `{ action: ActionId, key: ActionKey }` exists for
the product **and** that action is present in the frozen `ActionGraph` with a
key equal to the current `ActionKey`. Otherwise the root is classified and
excluded from the visible table:

- `NotGenerated` — no recorded result (the producing action has not run);
- `Stale` — a result exists but its action is gone or its key no longer
  matches;
- `Missing` — the provider names a package/product absent from the frozen
  graph (also **E4414**);
- `Valid` — visible; every non-generated root is `Valid`.

`GenerationState` is the executor seam. Increment 9's executor records
`(ProductId, ActionId, ActionKey)` after a successful run (or cache hit); on the
next build a generated root is valid iff its product's recorded producing
action is still present with a matching key. `tn check` passes the restored
state without executing, so a generated root built by an earlier `tn build` is
visible to a later `tn check` while its key stays current. A generated source
produced by a build action is the only producer in v1 (the Phase 42 generator was
retired, Phase 55 rev 15), so there is one producer to revalidate. The
`build_dep.generate(...).namespace()` helper spelling remains deferred, but the
direct `action(...).namespace()` spelling lowers to the same product (increment
9).

<a id="P44.5.17"></a>
### Diagnostics

All validation is deterministic and per target; the table is frozen even when
diagnostics are reported.

- **E4413** — two non-generated roots claim the same first import segment.
- **E4429** — a generated root collides with another root (generated or not).
<a id="P44.5.10"></a>
- **E4420** — a custom root claims the reserved `std` root. (**Rev 18:** only `std`; a custom root named `core` or `alloc` is accepted by the root table and fails later at `import` with Phase 43's E4313.)
- **E4414** — a provider references a package/product its target neither owns
  nor depends on (only resolved normal/dev dependencies are bindable), or a
  product absent from the frozen graph.

<a id="P44.5.19"></a>
### Debug surface and deferrals

`tn check|build|run --emit-namespace-roots` prints the deterministic
`namespace-root-table` dump (one `target-roots` line per target, one
`root-binding` line per candidate with `provider=…` and `validity=…`).
Identical inputs render byte-identically. `--emit-build-graph` is unchanged.
The package chain (`Name` → `roots`) is **consumed** by Phase 43 module
discovery (rev 11; phase-43 §13): the visible roots of the target owning the
compiled root file are supplied to discovery as `(name, source-directory)`
aliases, so a logical root redirects the first import segment. `std`
(`StandardLibrary`) is synthetic and excluded from the aliases; a
`GeneratedSource` root redirects to the directory of the producing action's
declared outputs and is supplied only while it is `Valid`. The
generated-source builder spelling (`action(...).namespace()`) and the
execution/cache that populate `GenerationState` are landed (increment 9); the
`build_dep.generate(...)` helper spelling is not. No-manifest, single-file, and
Phase 43 multi-file behavior are unchanged when no alias applies.

---

## 19. Workspaces (increment 8)

A manifest whose `workspaces` list is non-empty is a **workspace root** (design
§70–§71). Its members are discovered, loaded as packages, and validated as one
graph; a single root `tn.lock` covers the workspace. Workspace membership never
grants visibility: members remain independent `PackageId`s and `internal`
still keys only on `PackageId` (§15).

### Member discovery

The root manifest's `workspaces` entries are patterns, resolved relative to the
workspace root directory:

- a **literal path** (`compiler`, `runtime`, `./tools/tool-a`) names exactly one
  member directory;
- a **simple directory glob** is a pattern whose final segment is `*`
  (`tools/*`); `*` matches one directory level and expands to every direct
  child directory of the literal prefix in sorted order.

`*` may not appear mid-segment (`tools/tool-*`), twice, or anywhere but the
final segment; `..`-escaping patterns are rejected. An unsupported pattern is
**E4418**. Members are allocated in a deterministic order — sorted by the
member directory's portable path relative to the workspace root, then by the
pattern text — so `PackageId`/`PackageInstanceId` allocation is stable for
identical inputs. A glob that matches no directory is not an error.

Each discovered member must be a directory containing `package.tn.json`. A
member that does not exist, is not a directory, or lacks a manifest is
**E4418**. A directory claimed by two patterns (a literal listed twice, `x` and
`./x`, or a literal overlapping a glob) is **E4419**; the workspace root
directory itself cannot be a member. Two members in different directories with
the same canonical name and version are distinct packages (their source
identity differs) and are allowed.

Every member is an ordinary package node: it has its own canonical
name/version, directory, content digest, and dependency closure, and no
implicit dependency edges to the root or to its siblings. A member that is also
a root path dependency reuses the same `PackageInstanceId` rather than being
duplicated. The workspace root package itself follows §13, so its digest covers
its subtree (including member `.tn` sources); each member's digest covers only
its own subtree.

### Shared lockfile

The workspace root owns one `tn.lock`; there is no per-member lockfile. The
lockfile layout is unchanged from §13: one flat `packages` array, keyed by
canonical name, then semantic version, then source, with each `source` rendered
relative to the workspace root (`.` for the root package, `app` and
`tools/tool_a` for members, `../lib` for external path dependencies). The
reserved `workspace` source keyword stays unused. Because the workspace graph
contains every member, `--locked` verification reports workspace drift
(**E4408**/**E4409**) once at the root.

### Bulk semantics

Resolving a file whose nearest manifest is the workspace root builds the whole
workspace graph and validates every member. Resolving a file inside a member
locates the owning workspace root (an ancestor manifest whose patterns match
the member directory) and builds the same graph, so a member invocation uses
the shared root lockfile. No `--workspace` flag is required; a package that is
not part of any workspace keeps the single-package behavior.

### Deferred

`workspace: true` dependency sources remain **E4405** (member-name dependency
resolution is a later increment), and there is no `--workspace` build/test
selection flag: a workspace invocation compiles the single input root file
while validating the whole member graph. Owner: Phase 44 workspaces; trigger:
multi-target build orchestration (building/testing every member), which also
supplies the member-name lookup `workspace: true` needs. The shared `tn.lock` is
written by `tn build|run --write-lock` at the workspace root (rev 11, §13);
members and generated roots produce their own build/naming roots as usual.

---

## 20. C libraries in `build.tn` (increment 10, rev 21)

**Status: specified, not implemented.** Design (non-normative): `docs/design/c-interop-build-design.md`.
Spellings below are provisional like every `build.tn` operation (§10 risks); what is frozen is the
**semantics**: one group for everything C, the artifact kind explicit in each name, declarative calls,
package-relative paths, whole-directory sources, and selection by target facts.

<a id="P44.20.1"></a>
### 20.1 The `b.c` group

`b.c` is a value of type `build.CToolchain`. Every C operation is a method of it; nothing C-specific is a
method of `build.Context`. Like every builder call (§16) these **declare**: nothing is compiled or run at
the call. Each name states the kind of artifact.

| Call | Result |
|---|---|
| `b.c.static_library(name)` | `build.CStaticLibrary` - a C static library |
| `b.c.shared_library(name)` | `build.CSharedLibrary` - a C shared library |
| `b.c.object_set(name)` | `build.CObjectSet` - C sources compiled to objects, not archived |
| `b.c.executable(name)` | `build.CExecutable` - a C program (a host that calls a TypedNative library) |
| `b.c.prebuilt_static_library(path)` | `build.CStaticLibrary` - an already built static library |
| `b.c.prebuilt_shared_library(path)` | `build.CSharedLibrary` - an already built shared library |
| `b.c.system_library(name)` | `build.CSystemLibrary` - a library the platform linker finds (`m`, `ws2_32`) |

On a library, object set or executable that has sources:

| Call | Effect |
|---|---|
| `x.add_source_file(path)` | one `.c` file |
| `x.add_source_dir(path)` | the `.c` files directly in a directory |
| `x.add_source_tree(path)` | the `.c` files in a directory and all its subdirectories |
| `x.exclude_source(path)` | removes one expanded file |
| `x.add_include_dir(path)` | a header search directory (`-I`) |
| `x.add_define(name, value)` | a preprocessor definition |
| `x.set_standard("c11")` | the C standard to compile with |
| `x.export_header(path)` | a header importers may use with `import c` (Phase 49 §7.9); returns `build.CHeader` |

On a target (executable, library, test or test suite):

| Call | Effect |
|---|---|
| `t.link_c_static(lib)` | link a `build.CStaticLibrary` |
| `t.link_c_shared(lib)` | link a `build.CSharedLibrary` |
| `t.link_c_system(lib)` | link a `build.CSystemLibrary` |
| `exe.link_typednative_library(target)` | give a `build.CExecutable` a TypedNative library target |
| `exe.link_c_static(lib)` / `link_c_shared(lib)` / `link_c_system(lib)` | a `build.CExecutable` declares the C libraries **it** links, after its TypedNative import library (rev 24) |

A `link_c_*` call given the wrong kind of library is **E4438**. The three `link_c_*` calls are also accepted on a `build.CExecutable` (rev 24): a C host links the C libraries it uses, in call order, after the TypedNative import library.

A `b.c.executable` that never receives `link_typednative_library` is **E4432** at its declaration (rev 23): a C executable exists to host a TypedNative library, and the build system is not a standalone C builder. The check runs after the whole `build` function is evaluated, so the call may follow the declaration.

<a id="P44.20.2"></a>
### 20.2 Paths and expansion

1. Every path is **package-relative** - relative to the directory holding `build.tn`, like `b.source`
   and `b.input_file` - and may not leave the package root (**E4414**).
2. `add_source_dir` and `add_source_tree` match files with the extension `.c` only; headers and other
   files are ignored. `add_source_file` of a file that is not `.c`, a directory given to
   `add_source_file`, or a file given to `add_source_dir`/`add_source_tree` is **E4436**.
3. The expansion order is the normalized path compared byte by byte, ignoring case on a case-insensitive
   file system, and never the directory enumeration order.
4. `target/` and `.tn-generated/` are never expanded. A symbolic link that resolves outside the package
   root is rejected (**E4414**).
5. A declared source file, source directory or include directory that does not exist is **E4435**.
   `exclude_source` of a path the expansion did not produce is the warning **W4435**.

<a id="P44.20.3"></a>
### 20.3 Where the expansion happens

The evaluator of §16 never reads the file system. It only **records** `add_source_dir("c")` and the other
declarations. The stage that freezes the `BuildGraph` - which already reads the package tree to discover
modules - expands them into the file list. The expanded list is part of each action's `ActionKey` (§17)
and is printed by `--emit-build-graph`.

<a id="P44.20.4"></a>
### 20.4 Lowering to actions

A library lowers to the existing `ActionGraph` (§17); there is no second execution engine.

1. **One compile action per source file**: the C compiler with `-c`, a dependency-file option, the
   standard, the include directories and the defines, producing one object.
2. **One archive action** (static) or **one link action** (shared) over the objects in the expansion
   order. An object set stops after step 1.
3. The headers the compiler reports in the dependency file are **observed inputs** of the compile action
   and revalidate it, the same mechanism `import c` uses for transitive includes (Phase 49 §7.5). A change
   in a private header therefore invalidates the object.
4. The `ActionKey` includes the target configuration (§17), the compiler identity (resolved path and
   version), the standard, the defines, the include directories and the expanded file list.
5. **Toolchain (v1).** The C toolchain is **clang**, the compiler the link step already requires. MSVC
   `cl` is not supported. The host measured for this revision is Windows with clang and `lld-link`;
   other hosts are not claimed until measured.
6. Editing one `.c` recompiles that object and re-runs the archive or link action only.

<a id="P44.20.5"></a>
### 20.5 Link inputs

1. The frozen `BuildGraph` carries an ordered list of **link inputs** per target (objects, archives,
   shared libraries, system libraries), filled by the `link_c_*` calls in call order. A `build.CExecutable` carries its own list too (rev 24), which its link action uses.
2. The driver builds the link inputs of a compilation from that list, then appends the `--link` options
   of the command line (Phase 53 §2.28). A target without C libraries is unchanged.
3. The program cache key covers each linked library's `ActionKey` in addition to what it already hashes,
   so a change in any C source or included header invalidates the program.
4. `link_typednative_library(target)` builds `target` as a shared library (Phase 53 `--shared`) and links
   the host against its import library (Windows) or shared object (elsewhere). The host declares the
   public symbols itself in v1; no generated header is required. The host also links its own `link_c_*` inputs, in call order, after the import library; a file a `link_c_*` names is a declared input of the host's link, so a changed archive relinks the host (rev 24).

<a id="P44.20.6"></a>
### 20.6 `if` in `build.tn`

1. The evaluator accepts `if (cond) { ... } else if (cond) { ... } else { ... }` where every condition
   **folds** under Phase 03 §5.12 item 1 using only literals and the target facts of Phase 33 §13
   (`target.os`, `target.arch`, `target.abi`, `target.pointer_bits`, `target.endian`), `==`, `!=`, `&&`,
   `||`, `!` and parentheses.
2. It evaluates only the statements of the selected arm. The other arms are parsed and every builder call
   in them is validated against the builder surface (operation, arity, literal argument types), but they
   are not evaluated and their paths are not checked.
3. A condition that does not fold is **E4432**. A `let` inside an arm is scoped to that arm.
4. The evaluator still has no loops, no arithmetic, no user functions, and reads no file system.
5. The graph therefore depends on the target. `--emit-build-graph` prints it for the configured triple,
   and the triple is already part of every `ActionKey`.

```tn
let helpers = b.c.static_library("ffi_helpers");
helpers.add_source_tree("c/common");
helpers.add_include_dir("c/include");
helpers.export_header("c/include/helpers.h");

if (target.os == "windows") {
    helpers.add_source_tree("c/windows");
    helpers.add_define("WIN32_LEAN_AND_MEAN", "1");
} else if (target.os == "linux" || target.os == "ps5") {
    helpers.add_source_tree("c/posix");
} else {
    helpers.add_source_tree("c/generic");
}

let app = b.executable("app", b.source("src/main.tn"));
app.link_c_static(helpers);
```

<a id="P44.20.7"></a>
### 20.7 Execution and authority

1. The C actions execute at `tn build`, `tn run` and `tn test`. `tn check` executes none and writes
   nothing outside the generated-source directory (§17).
2. Only the root package's C libraries are compiled by default. A dependency's `b.c` actions are not run
   unless `--allow-dependency-actions` is given (**E4434**).
3. The compiler runs with the reduced environment of §17.
4. A failed C compilation is **E4437**: it carries the compiler's own text and names the library and the
   file. A symbol missing at link is **E4904** (Phase 49), with a note naming the declared libraries.

<a id="P44.20.8"></a>
### 20.8 Diagnostics

Added to §7: **E4435**, **E4436**, **E4437**, **E4438**, **W4435**, **W4436**. An `if` condition that does not
fold in `build.tn` is the existing **E4432**; a path leaving the package is **E4414**; a dependency action
that is not run is **E4434**.

<a id="P44.20.9"></a>
### 20.9 Deferred and not specified

- `target.has_feature(...)` and `host.*` (Phase 33 §13 item 7).
- A generated header for `extern(public)` (`tn gen-c-header` selects no declaration of a public library
  today); a C host declares the symbols itself.
- MSVC `cl`, Linux and macOS as measured hosts.
- A generic `b.input_dir`; only the C source operations above take directories.
- A C library supplied by a dependency package's `build.tn` for `import c` in the root package.

<a id="P44.20.10"></a>
### 20.10 Conformance scenarios (to be written with the implementation)

Fixtures under `tests/packages/`: a package with a C static library linked into an executable that calls
it; `add_source_dir` against `add_source_tree` and `exclude_source`; a declared file that does not exist
(**E4435**); a directory given to `add_source_file` (**E4436**); a C syntax error (**E4437**); the wrong
library kind (**E4438**); an `if` on `target.os` under two triples with different expanded lists; a
private header edit that rebuilds the object; `import c` resolving a header through `export_header`.


---

## 21. Tests in `build.tn` (increment 11, rev 22)

**Status: implemented (increment 11, 2026-11-17).** The executing runner was **OPEN-44-T1** (item 5); its design note is [`docs/design/phase44-tests-runner.md`](../design/phase44-tests-runner.md). The fixtures that pin the section are in
`crates/driver/tests/test_runner_package.rs` and `crates/driver/tests/packages.rs`; no rule here changed.

<a id="P44.21.1"></a>
1. **Test targets.** `b.test(name, root)` declares a test target (`build.Target`, kind test) and lowers to
   the same IR as the default test convention (§14). `b.test_suite(name, directory)` declares a
   `build.TestSuite`: every `.tn` file of the directory (package-relative, §20.2) that begins with a
   Phase 00 §5.4 directive header is one test of the suite. The directory is expanded in the stage that
   freezes the graph (§20.3), in the order of §20.2 item 3. A missing directory is **E4435**.

<a id="P44.21.2"></a>
2. **Configuration lives on the suite, never on a file.** `link_c_static`, `link_c_shared`,
   `link_c_system` and the link inputs of §20.5 apply to every test of the suite. A test that needs
   different C code is a directory with its own `package.tn.json` and `build.tn`, the shape the directory
   fixtures already have. The expected output stays a sidecar `.expected` (data, not configuration).

<a id="P44.21.3"></a>
3. **Phase 00 is unchanged.** No directive configures C. A `.tn` file carries no C source name, flag or
   library.

<a id="P44.21.4"></a>
4. **Observable requirements.** A test program is built from its target's link inputs exactly as
   `tn build` would build it; a `run-pass` test is executed and its output compared as Phase 00 §5.4
   requires; a failure names the suite and the file; the C actions of §20.4 are cached by `ActionKey`.

<a id="P44.21.5"></a>
5. **OPEN-44-T1 - the executing runner.** Today `tn test` only checks, and execution of `run-pass`
   programs is done by a separate sidecar suite. The runner that executes a package's test targets in
   parallel, under the scratch directory of `AGENTS.md`, and how it relates to the existing sidecar
   execution, needs its own design note before implementation. Until then this section constrains only
   the declaration and the observable requirements above.

<a id="P44.21.6"></a>
6. **Conformance scenarios (to be written with the implementation).** A suite whose tests call a C
   helper (the four fixtures that today are `check-only` for want of a C provider); the same suite built
   with the helper removed (**E4904** with the library note); a suite directory that does not exist
   (**E4435**); a fixture that is its own package with its own `build.tn`.

---

## 22. `tn init` (rev 26, updated by Phase 66 I2 and I8)

<a id="P44.22.1"></a>
1. **Surface.** `tn init [--lib | --template ID] [--minimal] [--name NAME] [DIR]` is a standalone command like `tn abi` (its own
   argument grammar, dispatched before the shared `tn <COMMAND>` parser). `DIR` defaults to the current
   directory and is created when absent. `tn init --list-templates` is a separate
   read-only invocation. Each stdout line contains the ID, title and description,
   separated by tabs. `app` is the default and `lib` is equivalent to `--lib`.
   Unknown IDs and multiple selectors fail before creating the destination.
<a id="P44.22.2"></a>
2. **What it writes.** For `app` and `lib`, the minimal layout (`--minimal`) contains two files and the `src/` directory:
   - `package.tn.json`: `{ "name": NAME, "version": "0.1.0" }`;
   - `src/main.tn`, a program whose `main` prints a line (the default `Executable` of §14), or, with
     `--lib`, `src/lib.tn`, one `export function` (the default `Library` of §14).
   The default also creates `tests/main_test.tn`, sets `tests.root_dir` to `tests`
   in the manifest, and adds README.md and .gitignore when absent. A conflicting
   test file aborts initialization before any files are written.
   The built-in `cli`, `json` and `vectors` examples include `src/logic.tn`
   even with `--minimal`. Their non-minimal layout places `main_test.tn`
   beside `logic.tn` and uses the default `src` test scan. This keeps the
   same imports available in package tests and single-file tests. All layouts
   omit build.tn and the lockfile. Print next commands after the created paths.
<a id="P44.22.3"></a>
3. **The name.** `NAME` is `--name` when given, else the final component of the resolved `DIR`,
   lowercased, with every character outside `a-z`, `0-9`, `-`, `_` replaced by `-`. The result must satisfy
   the package-name rule of §3 (**E4402**'s rule); when it does not (a leading `-` or `_`, an empty result), the
   command fails and asks for `--name`.
<a id="P44.22.4"></a>
4. **No overwrite, all or nothing.** If `package.tn.json` or any planned source file already exists in
   `DIR`, the command fails before writing anything. A failure to write any file removes the files this
   run created.
<a id="P44.22.5"></a>
5. **Result.** The package it writes is valid input of `tn check`, `tn build` and `tn run` with no further
   edit (`tn run src/main.tn`, run from `DIR`, prints the line; a directory is not an input of `tn run`). Exit codes: 0 on success (one line per created file on stdout), 2
   for a usage error, an invalid name or an existing file. Its errors are invocation errors in the style of
   `tn abi`: `error: <message>` on stderr, no diagnostic code (the command reads no source).

Tests: a minimal run in an empty directory creates the two files and the result builds and runs; `--lib` creates a
library that checks; a second run fails and changes nothing; an invalid derived name asks for `--name`;
`--name` overrides the directory name; a target directory that does not exist is created.

---

## 23. `abi_baseline` (rev 27)

<a id="P44.23.1"></a>
1. **The method.** `target.abi_baseline("path")` on a TypedNative `b.executable`/`b.library` target declares the baseline manifest the build compares the library's Public ABI with (Phase 53 §2.29). The argument is a string literal naming a package-relative `.tnabi` file; a non-literal or a second call on one target is **E4432**, an absolute path or one that leaves the package is **E4414**, and calling it on a `b.c` artifact is **E4432**.
<a id="P44.23.2"></a>
2. **Declare, do not read.** The call records the path in the target and reads nothing (§16); the frozen graph carries it as `BuildTarget::abi_baseline`, and the file is read by the build that compares (Phase 53 §2.29 item 2). A missing file is Phase 53's **E5315**, not a graph error, because `tn check` must not need it.
<a id="P44.23.3"></a>
3. **Precedence.** The command-line `--abi-baseline PATH` overrides the declaration and the build warns W5314 (Phase 53 §2.29 item 1).

Tests: the declaration reaches the graph (`--emit-build-graph` prints `abi-baseline=<path>` on the target); the three diagnostics above; a build with a changed contract fails (Phase 53 §2.29 item 6).

---

## 24. The global allocator (rev 29)

<a id="P44.24.1"></a>
1. **Declaration.** A program's global allocator is a top-level `let` of the **root package** marked `@global_allocator` (Phase 32 §5.5): `@global_allocator let ALLOC: SystemAllocator = SystemAllocator();`. It is program storage (Phase 45), so its initializer must fold and its type must have **no destructor** (not `NeedsDrop`).
<a id="P44.24.2"></a>
2. **Rules (E4439).** The declaration is **E4439** when: it is not in the root package (a dependency may not choose the program's allocator); there is more than one in the build; its type does not implement `ThreadSafeAllocator` (Phase 47 shares it across threads); its type is `NeedsDrop`. An initializer that does not fold keeps its existing Phase 45 code.
<a id="P44.24.3"></a>
3. **Default.** Without a declaration the global allocator is the mode's default: `GcAllocator` (the collector) in the collecting mode and `SystemAllocator` under the Phase 20 §13 no-GC mode. A `@global_allocator` of type `GcAllocator` under that mode is **E2005** at the declaration (Phase 20 §13 item 5).
<a id="P44.24.4"></a>
4. **Resolution.** The global is resolved when the program is compiled, so `DefaultAllocator` calls reach the declared allocator without a name lookup: the compiler emits the declared value's context and its static `ThreadSafeAllocator` table once per module, and the facade forwards through that table. It is not an input an action key must hash beyond the sources.
<a id="P44.24.5"></a>
5. **`semantics`.** `semantics.no_gc` is a boolean (rev 28). The global allocator is a **value**, not a switch, which is why it is declared in source and not in `package.tn.json`.

Tests: one accepted declaration per allocator type; one fixture per E4439 case (a dependency declaring it, two declarations, a non-thread-safe type, a type with a destructor); the default under each mode; a program whose global is replaced by a user allocator and whose allocations go through it.

---
## 25. Native tests (rev 31)

**Status: the single-file runner and the package runner are implemented (2026-11-20).** For a package (a directory with `package.tn.json`), `tn test <dir>` scans every `.tn` module under `src` (or the root without `src`), copies the package to a sibling staging directory, exports the `@test` functions, generates a root dispatcher that imports each module under an alias, builds **one** binary and runs one process per test; failures name the module file, a normal `tn run`/`build` ignores module tests (the loader's text filter blanks them), and the native counts join the declared-suite summary in one line. Limits: staging copy beside the package, root-module naming by relative path, E3208/E3209 checked by the driver, `expect_abort` recognized by name. **The rest of this paragraph describes the single-file form.** `tn test <file.tn>` with `@test` builds one binary (the file with its own `main` replaced by a generated dispatcher that reads `TN_TEST_INDEX`, writes the start marker `tn-test: start` on stderr and calls the test) and runs it **once per test**, in parallel (`TN_TEST_JOBS`/`--test-jobs`, `--no-capture` serializes), with a unique `TN_NATIVE_TEST_DIR` per child, `TN_TEST_PACKAGE_ROOT`, captured output, the abort-status and `typednative: ` message match of item 3, a per-test timeout (60 s default, `--test-timeout`/`TN_TEST_TIMEOUT`) and the flags `--list`, `--filter`, `--exact`, `--skip`, `--no-run`. A file with `@test` under a manifest-less corpus tree is a report error. Not implemented: discovery across a package's modules, the combined native + declared-suite summary, `b.test` link inputs (OPEN-44-T4) and the zero-test policy of OPEN-44-T3 (the runner prints `0 tests` and exits 0). Code: `crates/driver/src/native_tests.rs`, `test_runner::run`; tests `crates/driver/tests/native_tests.rs`. The decision record is
[`docs/design/testing-timing-benchmarking-design.md`](../design/testing-timing-benchmarking-design.md) (§4-§6, §11.1).
The file tests of §21 and Phase 00's directive contract are unchanged; native tests are additive. The attribute and the
marker are Phase 32 §5.6-§5.7, the assertions Phase 50 §3.6.

<a id="P44.25.1"></a>
1. **Test mode.** `tn test` compiles the package that owns the input in **test mode**: `@test` bodies are checked,
   lowered and emitted and the compiler synthesizes the harness `main`; the package's own `main` is not called.
   `tn build` and `tn check` skip `@test` bodies. The test binary is a separate artifact with its own cache key (test
   mode, target, the discovered test list and the sources). `tn test --no-run` checks and builds the selected tests and
   does not execute them; it is the test-mode `tn check`, and no `tn check --tests` is introduced. A test may declare the
   recognized parameters of Phase 51 §2.15; the generated harness constructs a `std.context.ProcessContext` (the same value
   `main` receives) and a `std.testing.TestEnv` (the per-test scratch root and package root) and passes them in declaration
   order. A test without parameters is unchanged.

<a id="P44.25.2"></a>
2. **Discovery.** Native tests are the `@test` functions of the modules of the package that owns the input. A dependency's
   tests are **not** run (it is tested as its own package). A single file with `@test` is a native package of one file; a
   file that carries both `@test` and a Phase 00 `//@` header is a **report error** (a file is native or corpus, never
   both); a `@test` in a manifest-less corpus tree is a report error ("native test outside a package"). A package may
   hold native tests and the file tests of §21: native tests run first, then the declared suites, in the order of §20.2
   item 3. Path narrowing follows §21: the package root selects everything, a module file selects its `@test`
   functions, a directory selects the native modules under it and the declared suites it contains; a path that owns
   no test is a report line, never a silent full run. `tn test` with no input uses the package of the working directory
   when it declares native or file tests, otherwise the corpus `tests` directory.

<a id="P44.25.3"></a>
3. **Process model and outcome.** One native binary is built per package and run **once per test**, in its own process;
   how the selected test is passed to the child is implementation-defined, the property (one process per test, so a trap
   cannot affect another test) is not. After the global initializers and before the test call the child writes a **start
   marker**; a child that ends before it is a **harness error**, never a pass of `expect_abort`. The per-test timeout (item 5) is measured **from the marker**; before it, a separate start-up limit of 60 seconds from `spawn` applies (rev 32). The parent knows the
   expectation from the compiler's manifest. For `Pass` the test must return normally. For `Abort { message }` the
   process must end with the **platform abort status of Phase 53 §2.9** (not any non-zero status) and its stderr must
   contain `message`, matched case-sensitively after the `typednative: ` prefix; a segmentation fault, an allocation
   abort with another message, a timeout, or a normal return is a failure. A test that aborts while expecting `Pass`
   is a failure. A failed assertion is such an abort (Phase 03 §5.13).

<a id="P44.25.4"></a>
4. **Execution.** The tests of one package run in parallel on `TN_TEST_JOBS` (a positive integer), else the `tests` block
   of the manifest (`test_mode: "sequential"` is one worker, `max_threads` is the count, rev 32), else `min(cores, 16)`;
   `TN_TEST_JOBS=1` is the serial order. Each child gets a unique writable directory (`TN_NATIVE_TEST_DIR`, removed
   afterwards) and the package root as a read-only path (`TN_TEST_PACKAGE_ROOT`); a test must not write into the
   package. Stdout and stderr are captured per process. **A test result is never cached**; only the build is.
   Results are reported in a stable order: native tests in module and source order, then the declared suites.
   `TN_TEST_SCRATCH` keeps its meaning of §21 and AGENTS.md (the compiler's own scratch root).

<a id="P44.25.5"></a>
5. **Flags.** `--list` (print the selected tests with their expectation and source location, exit 0), `--filter <text>`
   (substring of the display name), `--exact` (the filter is the whole display name), `--skip <text>` (repeatable),
   `--test-jobs <n>`, `--test-timeout <duration>` (`TN_TEST_TIMEOUT` is the environment fallback, then `tests.timeout` of the manifest, then 60 s), `--no-capture` (streams
   the child's output and serializes the run) and `--no-run`. The default is to continue and report every failure;
   fail-fast is not in v1. A **timeout** is a failure, never an `Abort` pass; the timed-out child is killed (on
   Windows, the direct child). The timeout counts from the start marker; a child that does not reach the marker within the
   start-up limit (60 s from `spawn`, fixed in v1) is killed and reported as such, not as a test that ran too long. The filter and path narrowing apply to native names; the suite/member selection of §21
   applies to file tests.

<a id="P44.25.6"></a>
6. **Report.** One line per test, `ok <name>` or `FAIL <name>`; a failure line carries the source file and line, and for
   `Abort` the expected and the observed message, followed by the captured stdout and stderr; the summary is `N passed,
   M failed` counting native and file tests, and the exit status is 0 when `M == 0`, 1 otherwise. A native failure names
   the display name, a file-test failure names `suite/member` (§21). Runner failures are **report lines, not
   diagnostic codes** (the §21 rule); there is no JSON output in v1.

<a id="P44.25.7"></a>
7. **Open decisions (recorded, not frozen).**
   - **OPEN-44-T2 - the default timeout.** Settled in rev 32: 60 seconds, per test, configurable by the flag, the
     variable and the manifest `tests.timeout`.
   - **OPEN-44-T3 - zero tests.** Proposed: an implicit selection with no native test reports `0 tests` and exits 0;
     an explicit selection (a file or directory named on the command line that owns no `@test`) fails; a declared
     empty `b.test_suite` stays a failing suite (§21).
   - **OPEN-44-T4 - native tests with C link inputs.** Proposed: a `b.test` target that carries the native tests
     provides the `link_c_*` inputs of §20.5 to the harness; a package without a declared test target links its
     ordinary dependencies and no C inputs. The first native test that calls C code decides.

Tests (written with the implementation): one passing test; a failing `assert`; an `assert_eq` failure with values and
source location; `expect_abort` matching, with the wrong message, and a test that returns normally; a `Pass` test that
aborts; a timeout; a child that dies in a global initializer (harness error); `--list`, `--filter`, `--exact`,
`--skip`, path narrowing, `TN_TEST_JOBS=1` order, `--no-run` catching a broken `@test` body that `tn build` ignores;
duplicate display names (E3208); a per-test scratch directory; a package with native and file tests; a dependency's
`@test` not run; two consecutive runs both execute the test. Native package fixtures live under `crates/driver/tests/`,
not under `tests/**`.

---
### 25.8 Retained single-file native test artifacts (rev 38)

<a id="P44.25.8"></a>

`tn test --no-run -o <executable> <saved file.tn>` retains a selected single-file native test binary
without running it and publishes `<executable>.tn-test.json` only after a successful complete build.
Without -o, --no-run keeps its existing check/build/temporary cleanup behavior. Retained requests
reuse canonical filter/exact/skip selection and original zero-based dispatcher indices. Selecting no
tests, --list, directory/package/corpus/non-native input or otherwise unsupported retained output
is a report error, never silently ignored. This restriction does not remove ordinary package tests.

The JSON schema is version1 with absolute executable/source/packageRoot native paths and tests
`[{index, display, line, expect}]`. Line is one-based in the original source; expect is
`{kind:"pass"}` or `{kind:"abort",message}` from the compiler's existing manifest. Encode Unicode,
quotes, newlines and native paths correctly. Preserve original user source line numbers when adding
TestEnv/ProcessContext imports and a dispatcher; generated helpers cannot shift the test body.

Invalidate a previous launch manifest before replacement. Publish it only after all artifact writes
succeed; failure returns nonzero. The editor uses a unique private artifact/scratch directory and
never launches a failed build or an invalid manifest. It passes the selected canonical TN_TEST_INDEX
and existing TN_NATIVE_TEST_DIR/TN_TEST_PACKAGE_ROOT/TN_PACKAGE_ROOT values. A retained binary is not
a cached result. Retained directory/package debug artifacts remain separate pending work.

### 25.9 Measured emitted executable-line coverage (rev 38)

<a id="P44.25.9"></a>

`tn test --coverage <absolute report.json> <saved file.tn>` opts into LLVM/O0 native-test coverage.
Reject --no-run, --list, retained -o, corpus/directory/non-native input, C codegen and explicit higher
optimization. Ordinary builds/runs/tests do not acquire instrumentation when the option is absent.
The instrumentation/cache/runtime contract is Phase08 P08.5.8e.

Each selected child has a fresh prevalidated log in its unique test scratch directory and receives
TN_COVERAGE_FILE. Keep the canonical start-marker/pass/expected-abort/timeout classifier. Validate
log version, actual build identity and point IDs; malformed/foreign records or I/O failures fail
collection. Valid expected aborts contribute flushed hits. Timeout, cancellation or unknown
collection state cannot publish a success report. A normal assertion failure with valid measurement
may publish coverage while retaining its failed test result.

Remove a previous report before execution and publish a complete report atomically after verified
collection. Schema version1 includes kind:"emitted-line", build identity and per-original-source
eligible lines `[{line,hit}]`, including false entries. Include source content identity for stale
source validation. Denominator is distinct emitted executable (source,line) pairs; runtime hits
combine with boolean OR, including multiple points/instantiations on one line. Blank/comment lines,
uninstantiated generics and functions never emitted are absent, not counted as missed. This is line
coverage, not branch/declaration counts or exact invocation counts. No measurements are cached as
results. Each artifact/report belongs to one TestRun and is cleaned on disposal/failure/cancellation.

## 26. Project path scopes: `scope_path` (rev 35)

**Status: implemented (2026-11-25).** Code: `crates/build/src/{buildtn,buildgraph}.rs` (declaration, table, checks), `crates/codegen-llvm/src/runtime.rs` (`emit_scope_table`), `crates/driver/src/pipeline.rs` (`TN_PACKAGE_ROOT`), `crates/resolve/src/stdlib.rs` (`std.fs`, `std.env`), `crates/analysis/src/scope_names.rs` (E4441). Source: `docs/design/typednative_phase_51_os_filesystem_process_library_rev5.md` section 4.1;
the library surface is Phase 51 section 2.21. A scope is a **path value**: it names a directory of the package and grants no
authority (Phase 51 section 2.1).

<a id="P44.26.1"></a>
1. **Declaration.** `target.scope_path(name: string, relative: string)` on an **executable or test** target records a named
   directory. Both arguments are string literals and the call records only (section 16; the evaluator reads no file system).
   Calls are kept in call order. A **library** target and a `b.c` artifact are **E4432** (a library is not a program with a
   resource base; OPEN-44-S2).

<a id="P44.26.2"></a>
2. **Name.** Non-empty, with no whitespace and no path separator (the rule of a target name), unique within the target, and not
   `project`; otherwise **E4440**. Names are case-sensitive.

<a id="P44.26.3"></a>
3. **Path.** `relative` is package-relative like `b.source` and `b.input_file` (section 20.2 item 1): it is normalized to `/`
   separators, may be `.`, and may not leave the package root (**E4414**, which also covers a symbolic link that resolves
   outside). It must name an existing **directory**: absent is **E4435**, a file is **E4436**. The check runs where the
   `BuildGraph` freezes (section 20.3), not in the evaluator.

<a id="P44.26.4"></a>
4. **The implicit scope.** Every executable and test target has the scope **`project`**, whose path is `.` (the package
   root). It exists without a declaration and cannot be declared (**E4440**). `open_project_root()` is `open_scope("project")`.

<a id="P44.26.5"></a>
5. **Identity.** The scope table (ordered names and normalized relative paths, `project` first) is part of the target's
   compilation identity and of the program cache key, and `--emit-build-graph` prints the **declared** scopes as
   `scopes=name:path,...` on the target (a target that declares none keeps the exact line it had; the implicit `project`
   is not printed). The **contents** of a scope directory are not inputs of any action and are not hashed; an action that reads a file
   there declares it with `b.input_file` (E4422 applies as before).

<a id="P44.26.6"></a>
6. **Run time.** The compiler emits the table once per program, like the global allocator's accessors (section 24 item 4): no
   declaration yields a table holding `project` only. A scope resolves to `<resource base>/<relative>`. **The resource base in
   development** is the absolute package root, which `tn run` and `tn test` pass to the program in the environment variable
   `TN_PACKAGE_ROOT` (for a native test it equals `TN_TEST_PACKAGE_ROOT`). No build-machine path is embedded in the program, so a
   scope is never relative to the build machine's source directory or to the process working directory. **Installed
   programs (rev 36):** when `TN_PACKAGE_ROOT` is unset or empty the resource base is the directory that contains the running
   executable, as the OS reports it (Windows: the module file name; Linux: `/proc/self/exe`, links resolved; never `argv[0]`).
   A declared scope is then `<exe dir>/<relative>` and `project` is the executable's directory itself. The compiler copies no
   directory: placing them beside an installed artifact is the packager's work. If neither the variable nor the executable
   directory is available, or the scope directory is absent, opening a scope answers `NotFound`.

<a id="P44.26.7"></a>
7. **Not specified here.** How a packager materializes the scope directories beside an installed artifact (the remainder of
   OPEN-44-S1; the base itself is item 6); scopes on a library target (OPEN-44-S2);
   `project.paths.*` as a source-level path-descriptor namespace (the Design's illustration; this section exposes scopes only
   through the Phase 51 `open_scope` surface); a scope outside the package root.

Tests: `crates/driver/tests/scope_path.rs` (7 cases): `--emit-build-graph` shows `scopes=` in call order with `project` first; each of
E4414, E4435, E4436, E4440 (empty name, a separator, a duplicate, `project`) and the E4432 receivers; a program that opens a
declared scope under `tn run` and reads a file there; the same program run directly without `TN_PACKAGE_ROOT` gets `NotFound`;
editing a file inside a scope directory does not change the program's cache key, and changing a `scope_path` call does.

---
## 27. Installing an executable: `install_dir` (rev 37)

**Status: implemented (2026-11-25).** Code: `crates/build/src/{buildtn,buildgraph}.rs` (declaration, overlap check, graph dump), `crates/driver/src/install.rs` (the copy), `crates/link/src/lib.rs` (`Target::install`). Closes the packaging half of OPEN-44-S1 (section 26 item 7) for a plain directory layout.

<a id="P44.27.1"></a>
1. **Declaration.** `target.install_dir(relative: string)` on an **executable** target records a package-relative directory.
   The argument is a string literal and the call only records (section 16). The directory need not exist. A library, a test
   target, a `b.c` artifact, or a second call on one target is **E4432**; a path that leaves the package (lexically or through
   a link) is **E4414**.

<a id="P44.27.2"></a>
2. **No overlap.** The install directory may not equal, contain or lie inside a directory the same target declares with
   `scope_path` (section 26), compared as normalized package-relative paths; otherwise **E4442**. A scope of `.` conflicts with
   every install directory. The check runs where the `BuildGraph` freezes (section 20.3).

<a id="P44.27.3"></a>
3. **Effect.** `tn build` only (`tn check` and `tn run` do nothing), after a successful link: create the install directory;
   copy the built executable into it under its own file name, replacing a previous copy (the file name is the one the build
   published, so `-o` is honoured); for each declared scope in call order, remove `<install>/<relative>` if present and copy the
   package directory there. Two scopes with the same directory copy it once. Only regular files and directories are copied: a
   link is neither followed nor copied. The implicit scope `project` is not copied, since it is the executable's own directory
   (section 26 item 6). A failure to create, remove or copy is **E4443**, naming the path.

<a id="P44.27.4"></a>
4. **Identity.** The install directory is not part of the compilation identity or the program cache key and is not an input of
   any action; a cache hit on the program still installs. `--emit-build-graph` prints `install=<relative>` on the target
   (a target without one keeps the exact line it had).

<a id="P44.27.5"></a>
5. **Result.** Running `<install>/<executable>` with no `TN_PACKAGE_ROOT` opens every declared scope (section 26 item 6).

<a id="P44.27.6"></a>
6. **Not specified here.** Archives, installers, signing, copying shared-library dependencies of the program, stripping, and
   pruning files that a previous install left in a scope directory beyond the replacement of that directory.

Tests: `crates/driver/tests/scope_path.rs` (6 cases): `--emit-build-graph` shows `install=`; E4432 receivers and the second call; E4414;
E4442 (equal, containing, inside, and a `.` scope); a build produces `<install>/<exe>` and the scope directories, and the
installed executable run with no variable reads a file in a scope; a second build replaces a changed file and drops a deleted
one; `tn check` and `tn run` install nothing; a link inside a scope is not copied (Linux).
