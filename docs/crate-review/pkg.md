# Crate review — `pkg`

## 1. Scope and metrics

| File | Lines | of which `#[cfg(test)]` | Role |
|---|---:|---:|---|
| `crates/pkg/src/lib.rs` | 7 | 0 | Module list + `pub use graph::{resolve, PackageGraph, PackageResolution}` / `lockfile::Lockfile` |
| `crates/pkg/src/version.rs` | 332 | 43 | Semver `Version` (parse, precedence, Display), `VersionRequirement` with `>`/`<`/`>=`/`<=`/`=`/`==`/`^`/`~` comparators |
| `crates/pkg/src/manifest.rs` | 1127 | 47 | `package.tn.json` parsing/validation (E4401-E4404, `layer`, `files`, `workspaces`, three dependency classes), the embedded dependency-free JSON reader (`json`), `package_hash`, `file_hash` |
| `crates/pkg/src/graph.rs` | 2039 | 1048 | `PackageGraph`/`PackageData`/`PackageInstanceId`, `resolve`, workspace member discovery, path-dependency resolution, cycle detection, `package_for_path` |
| `crates/pkg/src/lockfile.rs` | 1253 | 421 | `tn.lock` model (`Lockfile`, `LockedPackage`, `LockedDependency`, `LockedSource`), canonical rendering, `verify` (`--locked` → E4408/E4409), malformed-lockfile E4401 |
| `crates/pkg/src/native.rs` | 393 | 97 | Phase 49A §5 `NativeAbiKey`/`NativeAbiEpoch`/`TargetAbi`/`DataLayoutClass` and `check_compatibility` (E4913/E4914) |
| **Total** | **5151** | **1656** | `lib.rs` + 5 modules |

`PROJECT_STRUCTURE.md:65` lists five modules for `pkg` (`lib.rs`, `version.rs`, `manifest.rs`, `graph.rs`, `lockfile.rs`) and omits `native.rs`; `docs/IMPLEMENTATION_PLAN.md:105` (`pkg/ # Phase 44: version / manifest / graph / lockfile`) omits it too. `native.rs` (393 lines) is Phase 49A-owned and carries the `extern(native)` ABI key that `build::buildgraph::Artifact` stores and `build::native` checks, so the omission hides a cross-phase dependency from the module map. The listed `Owns` text ("content hashing (`package_hash`), `tn.lock` (`Lockfile`)") is accurate; the row does not mention that `manifest.rs` also embeds the crate's JSON reader, which `lockfile.rs` reuses.

## 2. Responsibility and API surface

The public surface is deliberately small: `resolve(sm, root_file, locked) -> PackageResolution` (graph.rs:157) plus `PackageGraph` accessors, `Lockfile::{from_graph, to_json, write}` and `verify`, `manifest::{package_hash, file_hash}`, and `version::{Version, VersionRequirement}`.

- **`version.rs`** is a self-contained semver implementation (no external deps, per the workspace rule). Precedence ignores build metadata (version.rs:58-62); `~`/`^` upper bounds are computed with saturating arithmetic (version.rs:263-288).
- **`manifest.rs`** owns three distinct concerns that could arguably be separate modules: the `package.tn.json` schema, the embedded recursive-descent JSON reader with a 128-level depth cap and duplicate-key rejection (manifest.rs:682, 801-820), and the two SHA-256 digests. The JSON reader's existence is justified by the zero-dependency rule and is shared with `lockfile.rs`.
- **`graph.rs`** owns discovery (`find_manifest` ancestor walk, graph.rs:205-216), workspace member expansion (`discover_members`, graph.rs:316-368), dependency resolution with instance deduplication (`InstanceKey`, graph.rs:476-481), and cycle detection. Instances are keyed by canonical name + version + canonical directory + content hash, so a diamond resolves to one `PackageId` and the same directory reached through two different relative paths is one instance (graph.rs:676-696, 865-884).
- **`lockfile.rs`** is a pure model + renderer + comparator: `from_graph` builds the canonical model, `to_json` renders it byte-deterministically, `verify` parses an existing file and diffs it under `--locked`.

Driver logic leaking in: the driver decides *when* the lockfile is written (only for `build`/`run`, after resolution, `crates/driver/src/pipeline.rs:350-364`) and where (`graph.get(graph.root()).root`), which is the documented split; the crate owns the format. Two pieces of package-domain logic do live in the driver and arguably belong here: the decision to skip lockfile verification when the graph has diagnostics is in `graph.rs:197` (in-crate), but the *package-to-layer assignment* used by E5001/E5002 is a driver function that reads `metadata.layer` directly (`crates/driver/src/pipeline.rs:245-268`).

## 3. Architecture and design assessment

**Determinism and reproducibility.** Package ids follow a breadth-first expansion from the root (graph.rs:700-718), members are inserted after the root's closure in sorted directory order (graph.rs:518-530, 362-366), and dependency edges are sorted by (class, local name) at parse time (manifest.rs:175-180), so `PackageId` allocation is stable for identical inputs — which the crate pins with two explicit determinism tests (graph.rs:1651, 1782). The lockfile sort key is name → version → source (lockfile.rs:752-764) and `to_json` emits fixed indentation, so identical graphs render byte-identical files; the committed `tests/packages/chain/app/tn.lock` is asserted to equal the canonical rendering (lockfile.rs:1142), and the CLI test asserts a second `--write-lock` produces identical bytes (`crates/driver/tests/packages.rs:470-472`).

**Content hashing.** `package_hash` is domain-separated, newline-normalized, length-framed, and timestamp-free (manifest.rs:999-1025), skipping `target`, `.git`, and symlinks (manifest.rs:1052-1060) — matching §13's stated goal of `core.autocrlf`-independent digests, which has a dedicated test (manifest.rs:1101). `file_hash` uses the same shape with a different domain prefix for action inputs (manifest.rs:1030-1042).

**Cycle detection and error reporting.** `detect_cycles` runs a three-color DFS over resolved edges only, reports the closing edge with its span, and prints the chain of `name@version` (graph.rs:914-978) — exercised for both a two-package cycle and a self-dependency (graph.rs:1438, 1466). Unresolved edges are excluded, so a failed resolution does not produce a bogus cycle.

**Transactional / partial-failure behaviour.** `resolve` is the weak spot: it accumulates diagnostics and always returns a *usable* graph, falling back to a synthetic root when the root manifest could not be read (graph.rs:183-194). That keeps `get(root())` valid for later stages — a deliberate, documented choice — but it means a caller that does not check `error_count()` sees a synthetic graph that looks like a no-manifest project. The driver does check and returns early (`crates/driver/src/pipeline.rs:340-342`).

**Incremental correctness.** The lockfile is the only incremental artifact this crate owns, and its comparison is precise: structural drift (missing/extra package, version, source, dependencies) is E4408 while a structurally matching entry with a different content hash is E4409, with the hash label used as the primary span (lockfile.rs:366-408). Verification needs a clean graph, so any other diagnostic suppresses the lockfile check (graph.rs:197-199). Nothing else in the crate is cached, so there is no invalidation surface beyond the digest itself — which is exactly what makes finding 1 severe: the digest is the root of trust for both `tn.lock` and the `ActionKey` of build-dependency tools (`crates/build/src/actions.rs:392-399`).

## 4. Findings

`[P1]` **Generated `.tn` files inside the package root corrupt the content digest and make `--locked` permanently unsatisfiable** — `crates/pkg/src/manifest.rs:1044`
`collect_source_files` selects every `.tn` file below the package root and skips only directories named `target` or `.git` (manifest.rs:1056-1060), so the `.tn-generated/<hex>/<alias>.tn` modules that the 49C stage writes into the package root (path built at `crates/build/src/cimport.rs:508-513`, written at cimport.rs:255-263) are folded into `package_hash` (manifest.rs:1002-1025), which is computed during `pkg::resolve` — before any generation (graph.rs:657 for the root, graph.rs:855 for a dependency). The consequence is unrecoverable drift: `tn build --write-lock` writes the lockfile before the generation stage (driver `crates/driver/src/pipeline.rs:350`), so the recorded hash never contains `.tn-generated`; the generation then creates it, and every later `tn check --locked` computes a different digest and fails E4409 on a tree nobody edited. Re-running `--write-lock` writes the same pre-generation hash again, so the failure repeats forever — and because a build dependency's `ActionKey` embeds its package's content hash (`crates/build/src/actions.rs:392-399`), a dependency that uses `import c` also invalidates its consumers' action keys on every build. The same mechanism applies to any declared action output ending in `.tn` that `build::execute` restores into the package root (`crates/build/src/execute.rs:228-236`). This is a spec conflict rather than a coding slip — phase-44 §13's selection rule predates rev 10/11 generated sources and the code follows the frozen text verbatim — so the fix is a phase-document change (CHANGELOG entry + revision bump, adding `.tn-generated` to the skip list) before the code changes, per the repo's spec-change rules.

`[P2]` **One local binding declared in two dependency classes silently resolves to the first** — `crates/pkg/src/manifest.rs:436`
`dependencies`, `devDependencies`, and `buildDependencies` are separate JSON keys that all push into one flat `dependencies` vector keyed by local name (manifest.rs:436-445, 551-559), sorted by class then name (manifest.rs:175-180). A manifest that declares `"lib": { "path": … }` in both `dependencies` and `buildDependencies` therefore produces two entries, and `buildtn` resolves a binding with `find(|d| d.local_name == local)` (`crates/build/src/buildtn.rs:865-869`), which returns the Normal-class entry — so the build dependency is invisible and `import lib;` in `build.tn` reports E4411 while the user believes both are declared. No diagnostic says the binding is declared twice. Fix: reject a duplicate local name across classes during manifest validation (E4401/E4402), or make resolution class-aware.

`[P2]` **`tn.lock` writes are not atomic** — `crates/pkg/src/lockfile.rs:138`
`write` calls `std::fs::write` directly on the target path (lockfile.rs:141-143), truncating the committed lockfile in place. A workspace invites parallel member builds, and any interruption (Ctrl-C, power loss, a second `tn build --write-lock` in another member) leaves a truncated `tn.lock` that then fails E4401 on every subsequent run of any member — a self-inflicted, hard-to-diagnose breakage of a file the user is expected to commit. Fix: write to a temporary file in the same directory and rename over the target.

`[P3]` **`PackageGraph::get` indexes without a bounds check** — `crates/pkg/src/graph.rs:106`
`get` returns `&PackageData` by direct indexing while every sibling accessor in the workspace returns `Option` (`BuildGraph::product`/`target`/`artifact`, `crates/build/src/buildgraph.rs:214-221`). No current call site passes an id that is not already in the graph, so no panic is reachable today, but `get` is the crate's primary public accessor and is called with ids that cross crate boundaries (`crates/build/src/execute.rs:135` passes `action.package`; `crates/build/src/roots.rs:326-354` passes ids decoded from a namespace provider). A future caller's off-by-one would be a panic rather than a diagnostic. Fix: return `Option<&PackageData>` or assert the invariant at the boundary.

`[P3]` **A member invocation silently degrades to a single-package graph when the workspace root's manifest is unparseable** — `crates/pkg/src/graph.rs:261`
`workspace_root_for` re-parses every ancestor manifest and `continue`s past any that fail to parse (graph.rs:271-279), so a workspace root with a malformed or unreadable manifest makes the member fall back to its own manifest (graph.rs:167). The member is then resolved as a one-package graph: the shared `tn.lock` is never consulted and the other members are never validated, and `--locked` reports a missing lockfile (E4408) that points at the wrong file instead of surfacing the actual broken root manifest. Fix: distinguish "no workspace root" from "workspace root could not be parsed" and report the latter as E4401 against that ancestor manifest.

`[P3]` **`package_for_path` canonicalizes and linearly scans on every call** — `crates/pkg/src/graph.rs:130`
`package_for_path` canonicalizes the argument and then walks every package comparing component counts (graph.rs:130-139). The driver calls it once per discovered module (`crates/driver/src/pipeline.rs:252-267`), so an N-module program performs N canonicalizations and N·P prefix comparisons per query — a syscall-per-module cost on a path used only to assign a layer. Fix: memoize per module path, or expose a bulk `packages_for_modules` helper that canonicalizes once.

`[P3]` **`collect_source_files` recursion is unbounded** — `crates/pkg/src/manifest.rs:1044`
`collect_source_files` recurses per directory with no depth limit, so a deeply nested tree overflows the stack instead of reporting an error, while the JSON reader in the same file bounds nesting at 128 (manifest.rs:682). `crates/build/src/buildgraph.rs:643` (`has_tn_source`) has the same shape. Fix: an iterative walker with an explicit stack, or the same depth cap the JSON reader uses.

## 5. Spec conformance

Governing documents: `docs/plans/phase-44-build-packages.md` §2 (scope), §3 (data model), §6 (invariants), §13 (lockfile, content hash, `--locked`, `--write-lock`), §15 (`internal` + `package_for_path`), §19 (workspaces), §7 (E44xx codes); `docs/plans/phase-49-ffi-native-abi.md` §5 for `native.rs`.

Conformant:

- Lockfile model and ordering — lockfile.rs:101-132, 752-764 vs §13 (root included, sorted by name/version/source, deduplicated dependency edges, `/` separators via `span::hash::portable` at lockfile.rs:727).
- `--locked` semantics — lockfile.rs:202-287 vs §13 (absent lockfile → E4408; structural drift → E4408; matching structure with a different hash → E4409; malformed → E4401 regardless of `--locked`).
- Content-hash framing — manifest.rs:999-1025 vs §13's `typenative-package-v1\0` + `file\0` + path + `\0` + LE `u64` length + newline-normalized bytes, selecting the manifest plus every `.tn` below the root, skipping `target`/`.git` and symlinks.
- Workspaces — graph.rs:316-368 vs §19 (literal and trailing-`*` patterns, deterministic member order, E4418 for missing/manifestless/file members, E4419 for a directory claimed twice, members as independent `PackageId`s, one shared root `tn.lock`, member invocation resolving against the workspace root).
- `internal` membership — graph.rs:130-139 vs §15 ("the **deepest** package root that is a prefix of a module's source file").
- Identity lattice — `PackageInstanceId` is allocated once per resolved instance and never varies by target/mode (graph.rs:887-909) vs §3/invariant 9.
- Deferrals match the banner: `workspace: true` sources are E4405 (graph.rs:730-745) and the `workspace` lockfile source keyword is reserved (lockfile.rs:88-90).

Disagreements:

- **§13 content-hash selection vs rev 10/11 generated sources** — the frozen rule now includes generated modules written into the package root; see finding 1. The code is faithful to the frozen text, so the phase document is what is stale (AGENTS.md source-precedence rule 5: report the conflict, do not invent a rule).
- **§13 "`source` is `path+<relative>` … or `workspace`, reserved"** — `relative_path` falls back to an absolute path when the two roots share no prefix (lockfile.rs:785-811), so a dependency outside the lockfile's tree renders an absolute `path+…` source. This is documented in-code as "never lie about a foreign location" and round-trips through `source_field` (lockfile.rs:601-619), but it is outside the frozen §13 spelling and the resulting lockfile is not portable across machines.
- **`compare_versions` includes build metadata** (lockfile.rs:766-771) whereas `Version::precedence` (version.rs:58-62) ignores it, so two entries differing only in `+build` sort by build text. §13 says "then semantic version"; semver precedence ignores build metadata, so the sort is a deterministic extension rather than a violation — worth recording because it is the one place the crate uses a *different* version ordering from the semver implementation it ships.

## 6. Test coverage

In-crate unit tests: `graph.rs` 39, `lockfile.rs` 19, `native.rs` 8, `version.rs` 2, `manifest.rs` 2 — 70 total, 1656 of 5151 lines. Coverage is unusually strong for a package manager: the E4401/E4402/E4403/E4404/E4405/E4406/E4407/E4418/E4419 matrix, diamond deduplication, determinism, the whole `--locked` comparison (missing/extra/version/source/dependencies/hash/malformed/absent), workspace member and lockfile behaviour, and the committed `chain` fixture's byte-exact lockfile (lockfile.rs:1142) are all pinned.

Driver integration coverage of this crate's surface: `crates/driver/tests/packages.rs` 27 tests (manifest diagnostics through `tn check`, the lockfile `--locked`/`--write-lock` matrix, `internal` visibility E4416/E4417, the rev-12 `layer` key) and `crates/driver/tests/workspaces.rs` 8 (member discovery, E4418/E4419, shared lockfile, member invocation).

Important behaviour with no test:

1. **A generated `.tn` file changing `package_hash`** — nothing asserts the digest is stable across a run that performs a 49C generation or restores an action output, which is exactly finding 1.
2. **Duplicate local binding across dependency classes** — no manifest fixture declares the same key in `dependencies` and `buildDependencies`/`devDependencies`, so the silent first-wins resolution is untested.
3. **Atomicity of `Lockfile::write`** — no test covers an interrupted write or two concurrent writers; the only write tests assert success and byte-stability (`crates/driver/tests/packages.rs:453-477`).
4. **`manifest.rs` field validation in isolation** — its two tests only cover `package_hash`; every schema rule (unknown field, wrong types, `layer` vocabulary, `compiler` requirement parse failure, `path` + `workspace` together) is covered only indirectly through `graph.rs`'s `resolve_tree` and the CLI tests, so a regression in `parse_manifest` surfaces as a graph-level failure with a less precise location.
5. **`file_hash`** — no direct unit test; it is exercised only through `actions.rs`'s `ActionKey` tests.
6. **`version.rs` requirement errors** — `VersionRequirement::parse` failure modes (empty comparator, unknown operator) are not tested; `graph.rs` covers invalid *versions* but not invalid *requirements*.
7. **`--locked` with a graph that has other diagnostics** — graph.rs:197-199 suppresses lockfile verification in that case and no test pins the behaviour.
8. **`package_for_path` with two nested package roots** — only the workspace-member case is tested (graph.rs:1742); a dependency nested inside a non-workspace root package (the §15 scenario) is covered only indirectly by the CLI E4416 test.

## 7. Risks and technical debt

1. **Content digest vs generated sources (P1, no owner named in the docs).** Phase 44 §13 froze the digest rule before rev 10/11 generated anything into the package tree. Trigger: any `tn build --write-lock` followed by `tn check --locked` on a package that uses `import c` or declares a `.tn` action output. Resolution requires a spec change (CHANGELOG + revision + status sync), not a code edit.
2. **Registry/git sources and the remote cache** — explicit v1 deferral, owner Phase 44 packages, trigger a registry-protocol specification. The `InstanceKey` (name + version + directory + hash) is already registry-shaped, so the deferral is cheap to lift later.
3. **`workspace: true` dependency sources and `--workspace` build/test selection** — owner Phase 44 workspaces, trigger multi-target build orchestration. Until then every member build re-resolves and re-validates the whole workspace graph (graph.rs:518-530), which is the cost the deferral prices in.
4. **Layering drift of `native.rs`** — Phase 49A's `TargetAbi`/`DataLayoutClass` lists are documented as mirroring `ty::abi::TargetProfile` and "must stay in step" (native.rs:21-23); nothing mechanical enforces that, and the crate map does not mention the module at all. Owner: Phase 49A; trigger: any new target profile.
5. **Manifest schema growth** — `Fields` (manifest.rs:211-229) is a hand-grown struct with one arm per key; the `layer` key (rev 12) was the third addition of this shape. ENG-2.5 tolerates small duplication, but the schema, the JSON reader, and the digests in one 1127-line file is the crate's main structural debt.
6. **S5 boundary again** — `pkg` contributes nothing to the S5 compiler runtime utilities (arenas, index vectors, diagnostics buffers, path handling, source maps); Phase 44 completion does not close S5 (docs/plans/self-hosting-s2-s6-subplan.md:192-195).

## 8. Recommendations

1. **Exclude generated trees from the package digest** — add `.tn-generated` (and, if the frozen rule is amended, the action-output convention) to the `collect_source_files` skip list only after the phase-44 §13 change lands: CHANGELOG entry, `Revision:` bump, status-banner note, and `docs/plans/README.md` + `docs/IMPLEMENTATION_PLAN.md` sync. Verify with a test that a `tn build --write-lock` + `tn check --locked` pair on an `import c` package passes.
2. **Make `Lockfile::write` atomic** (temp file + rename in the same directory) and add a test that an interrupted write leaves the previous lockfile intact.
3. **Reject a duplicate dependency local name across classes** at manifest-validation time, or make `buildtn`'s binding lookup class-aware; add the two-class manifest fixture that pins the choice.
4. **Return `Option` from `PackageGraph::get`** (or bounds-assert) so the API matches its siblings, and distinguish "workspace root unparseable" from "no workspace root" in `workspace_root_for` so a member invocation reports the real E4401.
5. **Refresh `docs/PROJECT_STRUCTURE.md:65` and `docs/IMPLEMENTATION_PLAN.md:105`** to list `native.rs` and to note that `manifest.rs` also carries the embedded JSON reader shared with `lockfile.rs`.
