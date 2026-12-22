# TypedNative Project Structure

Start here for codebase context. This document describes the compiler's crate
layout, module responsibilities, pipeline flow, and layering rules as of the
compiler-split + incremental-compilation refactor (branch
`compiler-split/incremental-plan`, 2026-09-22). For *what* the compiler must
do, see the normative specs in `docs/plans/`; this file is about *where*
that behavior lives in code.

## Workspace crates (`crates/`)

23 crates (`crates/`; the table below lists all of them). Zero external dependencies — only `std` plus workspace path crates.
Dependency direction is strictly front → middle → back; `driver` (the `tn`
binary) orchestrates and implements nothing itself.

### Foundation (no compiler logic)

| Crate | Files | Owns |
|---|---|---|
| `span` | `lib.rs`, `hash.rs` | `SourceMap`/`SourceId`/spans; dependency-free SHA-256 (`Sha256`, `file_hash`) used for all fingerprints |
| `target-facts` | `lib.rs` | `TargetFacts::of_triple` (the five facts `os`/`arch`/`abi`/`pointer_bits`/`endian` read from a `--target-triple` text), `FactValue`, the recognized-value lists and `recognizes`/`accepted_values` (W4436). Shared by `build` (`build.tn`, re-exported as `build::target_facts`) and `ty` (`target.<fact>` in source, Phase 33 §13); no dependencies |
| `symbol` | `lib.rs` | `Symbol` = `Rc<str>` (a reference-counted string, **not** an interner; makes `Symbol`-holding types `!Send`). Interning / `Arc<str>` is a recorded deferral owned by this crate, required before any parallel analysis or resolution — see the crate doc |
| `diag` | `lib.rs` | `Handler`, diagnostics, human + JSON rendering |
| `runtime-c` | `lib.rs` | Shared C runtime text (`GC_RUNTIME`: mark-sweep GC, regions, math/sat) embedded into both backends |

### Frontend (surface → resolved definitions)

| Crate | Modules | Owns |
|---|---|---|
| `lexer` | `lib.rs`, `cursor.rs`, `diag_emit.rs` | Token stream + trivia + syntax diagnostics |
| `ast` | `lib.rs`, `node.rs`, `visit.rs` | AST mirroring surface syntax (`NodeId` + `Span` per node) |
| `parser` | `lib.rs`, `expr.rs`, `stmt.rs`, `item.rs`, `pat_ty.rs` | Recursive-descent + Pratt parser → `ast::Crate` (`parse`, `parse_at`) |
| `pretty` | `lib.rs`, `expr.rs`, `stmt.rs` | Canonical AST pretty-printer (`print_crate`; `--emit-ast`, re-parsable) |
| `resolve` | `lib.rs`, `table.rs`, `scope.rs`, `lower.rs`, `modules.rs`, `loader.rs`, `layers.rs`, `prelude.rs`, `stdlib.rs` | Name resolution → stable `DefId`/`DefTable`/`Resolution`; module graph + `FsModuleLoader` discovery + build-generator expansion (`loader`) |

### Middle (types → IR → analyses)

| Crate | Modules | Owns |
|---|---|---|
| `ty` | `lib.rs`, `kind.rs`, `cx.rs`, `tables.rs`, `check/{mod,call,collect,expr,pattern,stmt,type_lower,type_member,simd,extension,storage,parallel,tests,pointer_width_checks}.rs`, `const_.rs`, `const_generic.rs`, `abi.rs`, `public_abi.rs`, `layout.rs`, `meta.rs` | Type interning (`TyCtx`), `TypeTables`/`CheckResult`, type checker (`check`; the special forms of a call (`call`), of a type used as a receiver (`type_member`) the per-item type collection (`collect`) and the larger statement forms (`stmt`), the SIMD builtins, extension/overload resolution, const/meta evaluation and Phase 47 parallel checks are their own modules, and the unit tests live in `tests`), const-eval, codegen layout (`size_align`), reflection metadata |
| `hir` | `lib.rs`, `data.rs`, `lower.rs`, `escape.rs`, `report.rs` | HIR data model + lowering/desugar (`lower`) + closure capture analysis + region checks (`escape::check_regions`) + dump |
| `mir` | `lib.rs`, `data.rs`, `lower.rs`, `verify.rs`, `dump.rs`, `walk.rs`, `test_support.rs` | MIR/CFG data model (`Mir { bodies }`, `BodyKey`), monomorphizing lowering, structural verifier, canonical operand walkers (`walk::{rvalue_operands, stmt_operands, operands}`) |
| `analyses` | `lib.rs`, `cfg.rs`, `db.rs`, `queries.rs`, `report.rs`, `init.rs`, `contracts.rs`, `lifecycle.rs`, `mir_init.rs` (thin `check`), `mir_ownership.rs`, `mir_liveness.rs`, `mir_access.rs`, `mir_escape.rs`, `mir_storage.rs`, `mir_drops.rs`, `mir_loops.rs`, `mir_parallel.rs`, `mir_storage_boundary.rs`, `alias.rs` | All semantic passes over MIR; shared CFG utils (`cfg`); demand-driven revision-stamped query cache (`db::Db`); call-graph queries (`queries`); storage-policy reporting (`report`) |

Key shared types: `mir::BodyKey { path, substs_fp }` (stable incremental key —
`DefId` is a session-local allocation index and must never be a cache key),
`analyses::db::Db` (per-revision `liveness`/`escape` cache with lazy
recompute on `advance()`).

### Backends (MIR → machine code via clang)

| Crate | Modules | Owns |
|---|---|---|
| `codegen-c` | `lib.rs`, `types.rs`, `items.rs`, `body.rs`, `globals.rs`, `runtime.rs` | MIR → self-contained C11 TU (`emit(mir, &BackendInputs)`) |
| `codegen-llvm` | same five modules plus `debug.rs` (DWARF) | MIR → textual LLVM IR 22.1.0 (`emit`, `runtime_source`, `RUNTIME_C`) |

Both backends consume narrow `BackendInputs<'a>` records rather than a whole
`CheckResult`. The LLVM record also carries the target CPU and feature
overrides used for function attributes; the C backend receives those settings
through the shared `link::target_args` path.

### Build / packaging / tooling (extracted from `driver`)

| Crate | Modules | Owns |
|---|---|---|
| `analysis` | `lib.rs`, `frontend.rs`, `semantic.rs`, `query.rs`, `overlay.rs`, `options.rs`, `global_allocator.rs`, `symbols.rs`, `tokens.rs`, `inlay.rs`, `completion.rs` | Compiler-side editor API (LSP F0b/F1/F2): `Project::analyze_frontend` / `analyze_semantics`, `Overlay` (public `get`), the staged `Frontend`/`Semantic` result, the query API (`def_at`, `type_at`, `hover`, `references`, `declaration_span`, `source_id`, `document_symbols`, `semantic_tokens`, `inlay_hints`, `completion`/`completion_with_text`), `normalize_path`, panic recovery, and the `diag`/`span`/`resolve` re-exports the editor crate consumes. Runs the `tn check` sequence and the ordinary `tn build`/`tn run` front end/semantic stages through MIR/analyses; **no codegen, link or driver dependency**. `Symbol` is `Arc<str>` and the shared parse/type caches use `Arc<Mutex<...>>`, so `Project` is `Send + Sync` and independent projects analyze on separate threads; the type cache reuses the unchanged modules' checked results on a body-only edit (rev 70) |
| `pkg` | `lib.rs`, `version.rs`, `manifest.rs`, `graph.rs`, `lockfile.rs`, `native.rs` | Semver, `package.tn.json` parsing, `PackageGraph::resolve`, content hashing (`package_hash`), `tn.lock` (`Lockfile`) |
| `build` | `lib.rs`, `buildtn.rs`, `buildgraph.rs`, `actions.rs`, `execute.rs`, `cimport.rs`, `native.rs`, `roots.rs`, `state.rs` | `build.tn` evaluation, `BuildGraph` lowering, `ActionGraph` (keys/hermeticity), per-target namespace roots, product-aware `GenerationState` |
| `link` | `lib.rs`, `cache.rs` | clang/link/run helpers (`Target`, `target_args`, `build_c`, `build_llvm`, `run_executable`, `format_source`) + per-body codegen cache (`cache::{cache_dir, unit_key, load, store}` under `target/tn_incr/`, `TN_INCR_DIR` override) |
| `test-support` | `lib.rs`, `directives.rs` | `.tn` directive parsing (`Directives`, `parse_directives`) shared by both harnesses |
| `ffi-c` | `lib.rs`, `lexer.rs`, `parser.rs`, `analyze.rs`, `ir.rs`, `emit.rs`, `diagnostics.rs` | Phase 49B C translation (`tn translate-c`): bounded C header parser -> `ForeignDecl` IR -> Phase 49A validation (`ty::abi`) -> TypedNative `extern(C)` source |
| `ffi-gen` | `lib.rs`, `ir.rs`, `validate.rs`, `spell.rs`, `emit.rs` | Phase 49D C header generation (`tn gen-c-header`): selected declarations -> `ty::abi` validation -> `CHeader` IR -> `.h` |
| `driver` | `main.rs`, `cli.rs`, `pipeline.rs`, `build_analysis.rs`, `session.rs`, `test_runner.rs`, `translate_c.rs`, `gen_c_header.rs` | The `tn` binary: CLI + stage orchestration (`pipeline::run` takes `&mut Session`) + `Session` (SourceMap/Handler/fingerprints/`Db`/generations) + check-only `tn test` runner. `check`, `build` and `run` consume `analysis::Project` on their ordinary paths; `build_analysis` routes the build/run front end/semantic stages through it and shares `GenerationState`/native-test filtering, while build actions, codegen and linking stay in `pipeline`. `build.tn`/action graphs (actions first), public ABI, `--shared` and link inputs use this path; old-pipeline fallbacks cover the frozen C backend, `--keep-native-tests` and dumps/lints/trusted/explain/ABI manifests. No FS writes or subprocesses except through library crates. Integration tests in `tests/` (`ui.rs` directive harness, `codegen.rs` differential build+execute, `f0b.rs` adoption, per-Phase-44 CLI tests) |

### Tooling (outside the compiler workspace)

The compiler workspace is zero-dependency. Editor tooling has its own Cargo workspace
(`tools/`, excluded by the root `Cargo.toml`), with pinned external crates and its own
`tools/Cargo.lock`:

| Path | Owns |
|---|---|
| `tools/lsp` | `typednative-lsp` (Phase 56): the LSP-over-stdio server, staged front-end/semantic publication, overlay/generation, UTF-16 positions, diagnostics, hover, goto-definition and rename (F1), document symbols, semantic tokens, inlay hints and completion (F2), and non-local documents (untitled/remote URIs mapped to virtual paths, rev 67). It consumes `analysis` by path and never depends on `driver`, codegen or link |
| `editors/vscode` | The VS Code client (`vscode-languageclient`), the TextMate grammar, the language configuration and the restart/show-output commands; a `.tn`/`.tn.json` watcher drives `workspace/didChangeWatchedFiles` |

`tools/lsp` is built and tested with `cargo build/test --manifest-path tools/Cargo.toml`; the
root workspace commands do not build it.

## Pipeline order (`driver/src/pipeline.rs::run`)

`lex → parse → pkg::resolve → build::{analyze, build, lower_with, roots::build}
→ resolve::loader::discover → resolve → ty::check_configured →
hir::lower → hir::escape::check_regions → mir::lower →
ownership → liveness → access → init/contracts/lifecycle → escape → storage →
mir_drops::elaborate (+ liveness re-query) → mir::verify →
codegen-{c,llvm}::emit → link::{build, run}`.

Each stage emits diagnostics into `diag::Handler` and returns early on error.
Rendering happens only in `main.rs`.

**F0b (LSP, 2026-11-21).** `tn check` is routed through `analysis::Project`:
the analysis crate performs the package/build-graph/pre-discovery/`import c`
stage, discovery, resolution, the type check (including the global-allocator
rule), HIR, MIR and the semantic analyses, and the driver emits the returned
diagnostics. The sequence above remains the `build`/`run` path until the
extraction is completed (the analysis API does not execute actions or emit
code). The analysis crate has no `codegen-*`, `link` or `driver` dependency.

## Layering rules (enforced by reviews, not the compiler)

1. Backends consume `(&Mir, &BackendInputs)` only — no whole-`CheckResult`
   parameter and no call into a frontend **pass or query** (`ty::check*`, the
   `hir` lowering/escape/region analyses, `resolve` lookups). The MIR data model
   itself embeds frontend value types — `hir::{MathUnaryOp, MathBinaryOp,
   ReduceOp, MaskTestOp, AtomicOp, AtomicOrder, SyncPolicy, HirAccess}` and
   `ast::{BinOp, UnOp, RegionRequest, SpawnKind}` in `mir/src/data.rs` — so
   importing and matching those enums is part of consuming the IR, not a
   layering violation: no `(&Mir, &BackendInputs)` consumer can avoid them
   (moving them into `mir` would not change what a backend sees). The rule
   forbids a backend re-deriving a frontend decision, not naming its vocabulary
   (CR-codegen-llvm-04).
2. Analyses share `mir::walk` + `analyses::cfg`; no per-pass CFG/walker
   copies. Liveness maps are keyed by `BodyKey`, never by body index.
3. `cfg::narrow_rvalue_operands` now returns the canonical operand set
   (`mir::walk::rvalue_operands`) for every rvalue, including the trusted
   raw-pointer ones (`RawRead/RawWrite/Ptr*/Pin/MemCopy/SliceFromParts`); it
   used to hide them, which made moves and uses inside those rvalues invisible
   to ownership/liveness/access/alias. `narrow_is_copy` (Vector/Matrix/SIMD/Mask
   -> not-`Copy`) is still a narrow shim: widening it is a **spec change**
   (CHANGELOG + phase rev + targeted tests), never a drive-by. MIR lowering
   consumes the operand of `pin`, `unpin` (HIR `Expr::Move`) and, in
   non-generic bodies with a concrete type, `raw_write`/`ptr_write`; in a
   generic body they stay plain reads because ownership does not see
   `where T.Copyable` (see `docs/ledger/ROOT_CAUSES.md`, RC-04).
4. Cache/fingerprint keys derive only from source bytes + stable def paths
   (`BodyKey.path`) + target config. Never diagnostic text, `DefId`
   integers, or hash-map iteration order (cycle diagnostics are
   nondeterministic across runs by pre-existing design).
5. `driver` orchestrates; new build/package/link/test logic belongs in the
   library crate that owns the domain.

## Tests and outputs

- `tests/**/*.tn` — directive-driven language suite (`tn test tests`;
  full matrix in `driver/tests/ui.rs`).
- `crates/driver/tests/` — `codegen.rs` (differential C/LLVM build+execute),
  CLI integration tests per Phase 43/44 area.
- Unit tests live beside the code (`#[cfg(test)]` modules).
- Build outputs: `<root>/target/tn_build/<invocation>/` (generated C/LLVM,
  runtime, and the linked executable; one directory per `tn build`, removed on
  success, kept on failure or with `TN_KEEP_BUILD`). The executable is published
  to its `-o` path under a per-target lock (`target/.tn-lock`) and atomically.
- The root (`pkg::project_root_for`): the owning package is the nearest manifest
  above the input; the root is the workspace root that lists that package in its
  `workspaces` (the nearest such ancestor), otherwise the package itself, otherwise
  the working directory. Members and the workspace root therefore share one
  `target/`. `TN_TARGET_DIR` replaces the `target/` directory outright.
- `target/tn_incr/` stores program receipts, output hashes, native objects and
  `session.json`. The [incremental cache](../manual/07-modules-packages.md#incremental-compilation-cache)
  defaults to 5 GB per directory. `TN_INCR_MAX_BYTES` overrides this budget.
  The separate Phase 44 action cache lives in `target/tn_incr/actions/`.
- `target/tn_tests/` (harness scratch). All gitignored.
- **Antivirus.** Every executable the tests build lives under `<repo>/target/`:
  `target/tn_tests/` (test trees, one directory per test), `target/tn_build/`,
  `target/tn_probes/` (`scripts/reverify_gaps.py`) and cargo's own
  `target/debug/`. Excluding `<repo>	arget` from real-time scanning covers all of
  it. The one thing outside is a bare `tn run file.tn`, which leaves `file.exe` in
  the current directory: run it from `target/` or pass `-o target/x.exe`.

## Where things live (docs v2)

The documentation is split by *role*. Pick the file by the question you have:

| You want to know... | Read | Notes |
|---|---|---|
| What the language/compiler **must** do for a phase | `docs/plans/phase-NN-*.md` | **Contract only** (format: `docs/plans/FORMAT_V2.md`). Rules carry `<a id="PNN.x.y">` anchors; the status banner is one line. The frozen spec wins over design prose and over code. |
| What is **actually implemented**, what is missing, what the audit contests | `docs/status/phase-NN.md` | One file per phase: state, rule-by-rule verdict table, diagnostics table, implementation map (stage -> crate/file/symbol), revision history, text moved out of the spec. Starts with the generated "Causas-raiz" block. |
| The evidence behind a verdict | `docs/audit/phase-NN.md` (+ `design-*.md`) | Read-only audit of 2026-10-11; protocol in `docs/audit/README.md`. Cites `path:symbol` and tests. |
| Which gaps are open, how severe, why | `docs/ledger/GAPS.md` | Generated. Columns: ID `A<phase>-<n>`, severity, **RC** (root cause), class, owner. |
| What cause fixes the most gaps | `docs/ledger/ROOT_CAUSES.md` | RC-01..RC-22, plus "Correcoes aplicadas". Gap -> RC map: `docs/ledger/rc_map.tsv`. |
| Per-phase rule verdict counts / declared-but-never-emitted diagnostics | `docs/ledger/VERDICTS.md`, `DIAGNOSTICS.md` | Generated. |
| Why a design decision was taken | `docs/design/` (index + conflict order in `docs/design/README.md`) | Non-normative rationale. `docs/design/AUTHORING.md` governs new Designs/Feature Plans. |
| Cross-phase language/engineering rules | `docs/DESIGN.md`, `docs/ENGINEERING.md` | `ENG-*` rules; delivery format ENG-6.1. |
| Phase list, critical path, diagnostic ranges | `docs/IMPLEMENTATION_PLAN.md`, `docs/plans/README.md` | Status classes follow each spec's one-line banner (`scripts/check_status.py`). |
| Closure queue of known gaps (historical keys `G00-G26`) | `docs/GAP_CLOSURE_PLAN.md` | New gaps live in the ledger, not here. |
| Why the process changed / what is planned | `docs/PROCESS_REFORM_PLAN.md` | Work Orders, `covers:`/`xfail:` directives, readiness gate: **proposed, not yet implemented**. |

### Navigation recipes

- **Implementing or changing a rule.** `docs/plans/phase-NN` (anchor `PNN.x.y`) ->
  `docs/status/phase-NN.md` section 3 (verdict + code + test) and section 5
  (implementation map) -> read the code at the cited symbol -> check
  `docs/ledger/GAPS.md` for open gaps on that rule -> run the gates below.
- **Fixing a defect.** Find its `A<phase>-<n>` in `GAPS.md`, note the RC, read the
  RC row in `ROOT_CAUSES.md` (other gaps share the fix), then the audit report
  for the evidence. Add a regression `.tn` under `tests/`.
- **A status banner says "landed".** Do not trust it: the status file section 2
  records which banner claims the audit found false or stale.
- **Spec and code disagree.** Spec wins (`AGENTS.md` source precedence). Do not
  edit the spec to match code; record it as a gap. A change to a frozen spec's
  normative rules is a spec change (CHANGELOG + `Revision` bump + banner).
- **Spec readiness.** Feature Plans (`phase-4x/5x-*-plan.md`) inventory what to
  specify; they are not implementable. Only a frozen `phase-NN-*.md` is.

### Scripts (`scripts/`)

| Script | Purpose |
|---|---|
| `check_status.py` | Banner class == `plans/README.md` index == `IMPLEMENTATION_PLAN.md` roadmap (`--self-test` first) |
| `check_restructure.py` | A spec converted to v2 lost no non-blank line (every removed line exists in its status file); anchors unique |
| `audit_consolidate.py` | Regenerates `docs/ledger/{GAPS,VERDICTS,DIAGNOSTICS}.md` from `docs/audit/`, applies `rc_map.tsv`, refreshes the RC block in each status file; fails if a high-severity gap has no RC |
| `restore_revision_notes.py` | Re-embeds a spec's original `Revision` history (it may carry normative rules) inside the spec as a collapsed `<details>` block |
| `reverify_gaps.py` | Runs the executable probe of each gap (`docs/ledger/probes/`, `probes.tsv`) against the current compiler: **DRIFT** = recorded open but the defect no longer reproduces; **REGRESSION** = a closed gap reproduces again. Run after `cargo build -p driver` |

### Facts that surprise newcomers

- The standard library is **Rust string literals** in `crates/resolve/src/stdlib.rs`
  (`ALLOC_ARRAY`, `ALLOC_STRING`, ...), parsed by the same frontend; errors show
  as `<stdlib:alloc.array>:LINE`.
- `tn test tests` checks directives only; the differential C/LLVM
  build-and-execute tests are Rust tests in `crates/driver/tests/codegen.rs`.
- Test oracles: `<name>.tn` + `<name>.expected` (exact stdout) for `run-pass`;
  `//~ ERROR Exxxx` for `compile-fail`; `//@ check-only: <reason>` for fixtures
  that cannot carry an oracle. A `runtime-fail` fixture must compile and then
  exit non-zero when run (`crates/driver/tests/codegen.rs`
  `runtime_fail_fixtures_exit_nonzero`); the two directive harnesses assert the
  compile half only.
- `tn run` leaves its executable in the **current directory**; run probes from a
  scratch directory.
