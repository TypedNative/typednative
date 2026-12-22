# Crate review — `driver`

## 1. Scope and metrics

| File | Lines | Role |
|---|---:|---|
| `crates/driver/src/main.rs` | 92 | Source. `main`/`run`: argv collection, `translate-c`/`gen-c-header` dispatch, `cli::parse`, input read, `Session` construction, `pipeline::run`, and the **only** diagnostic-rendering site (`diag::render_json` / `render_human`, main.rs:79-83) |
| `crates/driver/src/cli.rs` | 672 | Source. Hand-rolled argument parser: `Command` (6), `Backend` (2), the 35-field `Options`, `USAGE`, `parse_define`, `parse`. 17 unit tests |
| `crates/driver/src/pipeline.rs` | 1474 | Source. `run`/`run_inner` — the whole compilation pipeline (1122 lines in `run_inner`), plus 7 helpers (`emit_link_error`, `contains_symbol_token`, `program_fingerprint`, `cache_tag`/`is_backend_tag`, `active_target`, `collect_c_imports`, `discovery_loader`, `check_layer_graph`, `package_layer_table`). 3 unit tests |
| `crates/driver/src/session.rs` | 395 | Source. `Session { sm, handler, files, db, generations }`, `note_file`, `edit`, JSON snapshot save/load + a hand-rolled `JsonParser`. 5 unit tests |
| `crates/driver/src/test_runner.rs` | 236 | Source. `tn test`: `.tn` collection, per-file directive handling, check-only run |
| `crates/driver/src/translate_c.rs` | 246 | Source. `tn translate-c` (Phase 49B §6.1): own grammar, `ffi_c::translate_header`, output write |
| `crates/driver/src/gen_c_header.rs` | 582 | Source. `tn gen-c-header`/`emit-c-header` (Phase 49D §8.2): own grammar, `extern(C)` selection + AST→`ffi_gen` IR lowering, header write |
| **Source total** | **3697** | 7 files |
| `crates/driver/tests/actions.rs` | 301 | Tests. Phase 44 `ActionGraph` E4421–E4424/E4428, action-key stability, action execution, generated-root spelling |
| `crates/driver/tests/buildgraph.rs` | 295 | Tests. Phase 44 default/custom `BuildGraph` dumps, `--emit-build-graph` determinism, E4432 |
| `crates/driver/tests/codegen.rs` | 12573 | Tests. 458 differential tests (both backends, build+execute), 8 helpers, the `run_pass_expected_sidecars` oracle |
| `crates/driver/tests/c_import.rs` | 344 | Tests. Phase 49C integrated `import c`, E4923/E4209/E4429, `--c-include`/`--c-sysroot`, cache persistence |
| `crates/driver/tests/explain_parallel.rs` | 98 | Tests. `--explain-parallel` verbatim DAG dumps |
| `crates/driver/tests/fmt.rs` | 127 | Tests. `tn fmt` idempotence over the corpus, `--write` |
| `crates/driver/tests/mir_markers.rs` | 57 | Tests. `CancelCheck` marker in `--emit-mir` |
| `crates/driver/tests/modules.rs` | 393 | Tests. Phase 43/48 E4304/E4305/E4307/E4309/E4311/E4314/E4502/E4806, extension activation |
| `crates/driver/tests/namespace_roots.rs` | 237 | Tests. Phase 44 `--emit-namespace-roots`, E4413/E4420, aliases |
| `crates/driver/tests/packages.rs` | 515 | Tests. Phase 44 E4401–E4409, `--locked`, `internal` E4416/E4417, `layer`/E5002, `--write-lock` |
| `crates/driver/tests/shared_diagnostics.rs` | 53 | Tests. `Shared<T, Policy>` access-mismatch rendered signature |
| `crates/driver/tests/test_runner.rs` | 33 | Tests. `tn test` summary over a generated corpus |
| `crates/driver/tests/translate_c.rs` | 461 | Tests. 23 tests for `translate-c`/`gen-c-header` (Phase 49B/49D) |
| `crates/driver/tests/ui.rs` | 191 | Tests. The directive harness over `tests/**/*.tn` (invokes `tn check`) |
| `crates/driver/tests/workspaces.rs` | 153 | Tests. Phase 44 §19 E4418/E4419, workspace lockfile |
| **Test total** | **15352** | 15 files, 586 `#[test]` functions |
| **Source + tests** | **19049** | |

**PROJECT_STRUCTURE.md accuracy — drift, all in the `driver` row (line 69) and §"Tests and
outputs" (lines 103-106):**

1. **Module list incomplete.** The row lists `main.rs`, `cli.rs`, `pipeline.rs`,
   `session.rs`, `test_runner.rs` — five of the seven source modules. `translate_c.rs`
   and `gen_c_header.rs` (828 lines, ~22% of driver source) are absent, as is the
   `main.rs:23-27` dispatch that gives them their own argument grammars. The row's
   "check-only `tn test` runner" phrasing is accurate, so the omission is the drift.
2. **Test file list incomplete.** §"Tests and outputs" names only `ui.rs` and
   `codegen.rs`, plus "CLI integration tests per Phase 43/44 area". The directory has
   15 files; `actions.rs`, `buildgraph.rs`, `namespace_roots.rs`, `packages.rs`,
   `workspaces.rs`, `c_import.rs`, `translate_c.rs`, `modules.rs`, `fmt.rs`,
   `mir_markers.rs`, `explain_parallel.rs`, `shared_diagnostics.rs` and
   `test_runner.rs` are unnamed.
3. **`span`/`hash` claim stale.** The Foundation table states `span` owns
   "dependency-free SHA-256 (`Sha256`, `file_hash`) used for all fingerprints", but
   `pipeline.rs:96-107` defines a *second*, independent fingerprint
   (`program_fingerprint`, a path/fp fold) rather than reusing `span::hash`. Layering
   rule 4 ("Cache/fingerprint keys derive only from source bytes + stable def paths")
   is still satisfied, but the "used for all fingerprints" sentence is no longer
   literally true.
4. **Driver row's responsibility claim still accurate:** "No analysis, FS writes, or
   subprocesses except through library crates" is *false in the letter* — see §3 and
   findings F1/F4/F10. This is the most consequential drift, because it is the sentence
   the layering review is supposed to gate on.

## 2. Responsibility and API surface

**CLI commands and flags** (`cli.rs:7-15`, `cli.rs:218-431`): `check`, `build`, `run`,
`fmt`, `lint <LINT>`, `test [DIR]`, plus two pre-parsed standalone surfaces
`translate-c` and `gen-c-header`/`emit-c-header` (main.rs:23-27). Flags: `-o`,
`--write`, 9 `--emit-*`, `--explain-parallel`, `--parallel=<mode>`,
`--explain-memory`, `--strict-memory`, `--partial-moves`, `--backend`,
`-O[0-2]`, `--target-cpu/-feature/-triple`, `--deny-unknown-attrs`,
`--trusted-report/-deny-trusted/-budget`, `--locked`, `--write-lock`,
`--require-hermetic`, 5 `--c-*`, `--json`, `-h/-V`. Validation is hand-rolled:
unknown `-`-prefixed args rejected (cli.rs:402-404), a duplicate command silently
falls through to the input arm (cli.rs:228), `--write-lock` restricted to
`build`/`run` (cli.rs:425-429), and `--parallel=` accepts exactly one mode
(cli.rs:268-278). Flag/command *compatibility* is not validated (see F9).

**`pipeline::run(session, src, opts)`** (pipeline.rs:19-24) = `run_inner` +
`session.save_to_disk()`. `run_inner` (pipeline.rs:270-1391) sequences: target-option
validation → fmt short-circuit → `--emit-tokens` → parse → `pkg::resolve` →
`--write-lock` → `buildtn::analyze` → `actions::build` → `buildgraph::lower_with` →
native-ABI stamp → action execution (`building`) → 49C pre-discovery C-import
generation → `roots::build` → the two dumps → Phase 43 discovery (reusing the
pre-scan when no `import c` exists) → layer/capability/availability checks →
generator expansion + module resolution → prelude checks → `lint` short-circuit →
`ty::check_configured` → E5101 entry check → extension-visibility → trusted tooling
→ `--emit-ast` → `hir::lower` + `check_regions` → `--emit-hir` → `mir::lower` →
ownership → E4701 → access → init → escape/storage → `--explain-memory` →
boundary → drops/elaborate → `mir::verify` → `--emit-mir` → `--emit-loops` →
`--explain-parallel` → native-ABI link check → import-symbol collection → codegen
(cache probe, C, LLVM) → `run`. Roughly 20 early returns on `handler.error_count()`,
which is the right shape.

**Session** (session.rs:20-27): `sm`, `handler`, `files: HashMap<String,String>`,
`db: analyses::db::Db`, `generations: build::GenerationState`. Determinism contract
documented at session.rs:8-15. Fingerprints are `span::hash::file_hash`
(newline-normalized), so `a\r\n` and `a\n` collide by design (unit test at
session.rs:344). Incremental path: `files` is restored from
`target/tn_incr/session.json` (session.rs:75-84) and folded into
`program_fingerprint` (pipeline.rs:1260), which feeds every per-body cache key
(pipeline.rs:1267-1272); `generations` restores Phase 44/49 generated-root
validity.

**test_runner** (test_runner.rs): `Kind { RunPass, CompileFail, RuntimeFail }`,
`collect_tn_files`, `run_one` (per-file `Session` reuse with a fresh `Handler`,
`session.rs:76`), and a `compile-flags` allow-list (test_runner.rs:90-150) that is a
*subset* of `cli::parse`. Check-only by design (documented at
test_runner.rs:6-14).

**Clean stage boundaries:** parse→resolve, resolve→ty→hir→mir, the Mir/analyses
hand-offs, the `BackendInputs` narrowing for both backends (pipeline.rs:1288-1296,
1334-1345), and `pkg`/`build`/`link` ownership of package resolution, build-graph
lowering, action execution and clang invocation. `link::format_source`,
`link::build_c`/`build_llvm`/`run_executable`, `link::validate_target_options`,
`link::cache::*` and `ffi_c::translate_header` are all delegated correctly.

**Unclean boundaries** — the driver stops being an orchestrator at:
- `pipeline.rs:33-90` — link-failure *classification* (E4904 vs E0702/E0803) lives in
  the driver, not `link`, which owns the clang invocation.
- `pipeline.rs:96-121` — a second fingerprint + a cache-format tag scheme in the
  driver, while `link::cache` owns `unit_key`/`key_prefix`/`load`/`store`.
- `pipeline.rs:128-153` — `active_target` re-implements the "target owning the root
  file" rule that `build::roots` already owns for the namespace-root bridge.
- `pipeline.rs:166-222` — C-import request collection *and* the loader construction
  for generated roots are driver-side, though `build::cimport` owns the generation.
- `pipeline.rs:798-840` — the E5101 entry-signature *rule* is a type/ABI check written
  in the driver over `flat_ast`/`checked.tables.fn_sigs`.
- `pipeline.rs:960-984`, `1098-1166`, `1066-1090` — E4701 conflict reporting and the
  `--explain-parallel`/`--emit-loops` renderings are driver-side text production over
  `analyses` results (contrast `--explain-memory`, which correctly calls
  `analyses::report::explain_storage`, pipeline.rs:1018-1023).
- `translate_c.rs`/`gen_c_header.rs` — whole CLI surfaces, argument grammars, and
  `fs::create_dir_all`/`fs::write` (translate_c.rs:232-238, gen_c_header.rs:568-574).

## 3. Architecture and design assessment

**Layering rule 5 ("driver orchestrates; new build/package/link/test logic belongs
in the library crate that owns the domain") is violated in five places**, all
introduced after the split: `emit_link_error`/`contains_symbol_token`
(pipeline.rs:33-90, link domain), `program_fingerprint`/`cache_tag`
(pipeline.rs:96-121, cache domain), `active_target` (pipeline.rs:128-153, build
domain), `collect_c_imports` + `discovery_loader` (pipeline.rs:166-222, build/cimport
domain), and the E5101 signature rule (pipeline.rs:798-840, ty domain). The 49B/49D
modules additionally own their own grammar and FS writes. None of these is a
forbidden *import* (the dependency direction is clean — `driver/Cargo.toml:11-31`
depends only on library crates), so this is responsibility drift rather than an
architecture break, but the trend is one-directional: each new phase added its glue
to `pipeline.rs` instead of to the owning crate.

**Error/diagnostic rendering is only in `main.rs`** for the shared pipeline
(main.rs:79-83) — correct. It is *not* true for the two standalone surfaces, which
render with `eprintln!` and their own formats (translate_c.rs:172, 215;
gen_c_header.rs:499, 539, 548). Three different diagnostic formats ship from one
binary, and `diag::render_human`'s `file:line:col: level[code]: message` + caret
contract (phase-00 §5.2) is not honored by either Phase 49 surface.

**Early return on error at each stage** is applied consistently — every stage group
is followed by `if handler.error_count() > 0 { return; }`. Two exceptions: the fmt
and lint short-circuits return on their own paths (correct), and the
`--emit-tokens` block (pipeline.rs:308-313) runs before parse and never emits lexer
diagnostics at all (F8).

**Session/fingerprint/Db design and the incremental path** are internally
consistent: `Db` revisions are bumped through `session.db.advance()`
(pipeline.rs:1046) precisely so `mir_drops::elaborate` cannot be served a stale
liveness map, and the comment at pipeline.rs:1035-1045 records the hazard it closes.
The *cross-process* half is the weak part: the snapshot is a single global file per
workspace (`link::cache::session_path` = `<workspace>/target/tn_incr/session.json`),
unbounded, never pruned, and keyed by the path string as spelled on the command line
— so relative and absolute spellings of the same file accumulate as two entries, and
`tn test`'s 966 fixtures leave ~1000 entries that every later single-file build folds
into its cache key (F2). The in-process `tn test` path never reaches the cache-key
code (it is check-only), so the damage is limited to single-file `build`/`run`
invocations; it makes the cache order-dependent rather than wrong.

**Determinism of output** is good where it is specified: `snapshot_json` sorts its
map before serializing (session.rs:87-88), `program_fingerprint` sorts
(pipeline.rs:97-98), `key_prefix` sorts features (link/cache.rs:59-71),
`collect_c_imports` uses a `HashSet` only for dedup and preserves module/item order
(pipeline.rs:173-197), `active_target` iterates a slice
(pipeline.rs:135), and the Phase 44 dumps have byte-identity tests
(buildgraph.rs:112, namespace_roots.rs:93, actions.rs:73). `gen_c_header`'s
selection report is source-ordered with a `BTreeMap` for enums
(gen_c_header.rs:206-234, 519-535) — also deterministic.

**CLI flag validation** is complete for *shape* and absent for *compatibility*
(F9), and it never rejects a flag that has no effect for the chosen command. There
is no `--` end-of-options separator, and `std::env::args()` (main.rs:14) panics on a
non-UTF-8 argv.

**Test-runner directive semantics.** Check-only vs run-pass: `test_runner` is
check-only by design and warns on `expect-stdout` (test_runner.rs:58-66); the
run-pass sidecar oracle is `codegen.rs::run_pass_expected_sidecars`
(codegen.rs:11204-11293), which honours `compile-flags` and `run-env` and treats a
`.expected` sibling as the contract. Sidecar comparison is
`actual == expected.trim_end()` (codegen.rs:11276) — trailing-whitespace-tolerant on
the expectation only. `run-env` is parsed by `test-support` and applied by
`run_built_env` (codegen.rs:119-126). Three gaps: `compile-flags` the in-process
runner does not know are dropped silently, so `tn test` and `ui.rs` disagree (F5);
`RuntimeFail` never executes anything (F6); and 77 `run-pass` fixtures carry neither
a sidecar nor a documented `check-only` reason, which no test enforces (F7).

## 4. Findings

`[P1] `all_hit` is vacuously true for a program with no MIR bodies, so `tn build` skips the link and leaves a stale executable — crates/driver/src/pipeline.rs:1273`

`cache_keys` is built by mapping over `mir.mir.bodies` (pipeline.rs:1267-1272), and
`all_hit` starts as `true` with a loop that can only *clear* it (pipeline.rs:1273-1279):
zero bodies ⇒ zero iterations ⇒ `all_hit == true`. Both backend branches then compute
`let fresh = all_hit && Path::new(&out).exists()` (pipeline.rs:1312 for C,
pipeline.rs:1361 for LLVM) and skip `link::build_c`/`build_llvm` entirely when the
output path already exists. Concrete scenario: `tn build foo.tn` produces `./foo.exe`
(the default output stem, `link::output_path`, crates/link/src/lib.rs:251-273); the
source is then reduced to something with no function bodies — a comment-only file, or a
file whose content no longer lowers to any MIR body — and `tn build foo.tn` runs again.
Because nothing invalidates the on-disk exe, `fresh` is true, clang is never invoked, the
command exits 0, and `./foo.exe` is still the *previous* program; `tn run foo.tn` then
executes the old binary. The pre-existing `cache_tag` scheme (pipeline.rs:109-121)
shows the author was aware of cross-backend validation, but the vacuous case is not
covered. Fix: treat an empty body set as a forced miss — e.g. `let mut all_hit =
!cache_keys.is_empty();` — so a program with no bodies always relinks.

`[P1] The E5101 entry-signature rule rejects `main` declarations that are not the entry point — crates/driver/src/pipeline.rs:798`

The check walks every item of `flat_ast` looking for any `Item::Fn` whose name is
`main` (pipeline.rs:798-804), but the entry the code actually compiles is chosen by
`mir::Mir::entry_body`, which takes the *first* body named `main` in emission order
(crates/mir/src/data.rs:964-968) — a different, narrower rule. Phase 51 §2.1 scopes the
requirement to "a *built* program's `main`"
(docs/plans/phase-51-os-filesystem-process-library.md:70-73), i.e. the entry point.
`flat_ast` is the merged whole-program crate (pipeline.rs:700-703 appends every
discovered module's items), so an imported module's `function main(n: i32): void` —
legal today, per the codegen test `imported_function_named_main_is_not_the_program_entry`
(crates/driver/tests/codegen.rs:269-287), which pins that a non-root `main` is *not* the
entry — makes an unrelated `tn build` fail with E5101 at a declaration that never
executes. The same over-broad walk also means the rule fires for a `main` in a module
`tn check` accepts. Fix: select the entry the way codegen does — resolve the root
module's `main` DefId (or reuse `mir::Mir::entry_body` after lowering) and validate only
that signature.

`[P2] The cross-process session snapshot is global, unbounded, and leaks cache keys between unrelated compilations — crates/driver/src/session.rs:75`

`load_from_disk` restores the *entire* previous fingerprint table and generation state
from one workspace-wide file (session.rs:75-84, path from `link::cache::session_path`,
crates/link/src/cache.rs:108-110), and `pipeline.rs:1260` folds all of it into
`program_fingerprint`. Because `tn test` fingerprints every fixture in one process
(test_runner.rs:70-72), a `tn test` run leaves ~1000 unrelated `(path, fingerprint)`
pairs in `session.json`; the next single-file `tn build` in that workspace computes a
different `program_fp` than it would on a clean checkout, changing every per-body cache
key and forcing a full rebuild. The same leak exists for `GenerationState`: the
generation key recorded for one program is visible to the next `tn check` in the same
directory. This is a known hazard the test suite already works around — `c_import.rs`
sets `TN_INCR_DIR` to a per-test directory precisely so "a recorded generated-root key
cannot leak into another test's `check`" (crates/driver/tests/c_import.rs:30-34) — but
only one of the fifteen test files does so; `actions.rs:32-38` and
`namespace_roots.rs:32-38` run against the shared workspace cache. Fix: persist
fingerprints only for files the current compilation actually loaded (the `fingerprints`
vector already built at pipeline.rs:1238-1251), key them by canonicalized absolute path,
and bound or prune the snapshot.

`[P2] Link-failure classification, cache-key construction and the target-ownership rule are implemented in the driver instead of the owning crates — crates/driver/src/pipeline.rs:33`

Five domains are implemented in the driver: E4904-vs-E0702/E0803 link classification and
its whole-token symbol matcher (pipeline.rs:33-90 — link domain);
`program_fingerprint` and the backend-tag cache format (pipeline.rs:96-121 — cache
domain); `active_target`, which re-derives "the build target owning the compiled root
file" with its own canonicalization and deepest-prefix walk (pipeline.rs:128-153, while
`build::roots` already owns this table); and `collect_c_imports`/`discovery_loader`
(pipeline.rs:166-222 — build/cimport domain). Each was added by a separate phase
increment and none moved to its owner, so `pipeline.rs` accumulates logic that layering
rule 5 assigns elsewhere and that any other consumer would have to re-derive. Fix: move
`emit_link_error`/`contains_symbol_token` into `link` beside `build_c`/`build_llvm`,
move `program_fingerprint`/`cache_tag` into `link::cache` beside `unit_key`, and expose
the target-owning-root-file query from `build::buildgraph` or `build::roots`.

`[P2] Phase 49 standalone surfaces use three ad-hoc diagnostic renderers and bypass `diag` — crates/driver/src/translate_c.rs:215`

`translate_c` prints `eprintln!("error: {diagnostic}")` against `ffi-c`'s own `Display`
impl (translate_c.rs:213-216 → crates/ffi-c/src/diagnostics.rs:47-56, which renders
`CODE: message (origin)`), and `eprintln!("error: {}: {}", diagnostic.code,
diagnostic.message)` for the E4909 target resolution (translate_c.rs:171-174).
`gen_c_header` uses `error[CODE]: message` for parse errors (gen_c_header.rs:497-502),
bare `error: {message}` for lowering failures (gen_c_header.rs:537-542), and
`level[code]: message` for the `ffi-gen` diagnostics (gen_c_header.rs:545-552). None of
these is phase-00 §5.2's frozen `file:line:col: level[code]: message` + caret form
(implemented in `diag::render_human`, crates/diag/src/lib.rs:161-211), and none emits
JSON. Both surfaces already have a `SourceMap` — `gen_c_header` builds one at
gen_c_header.rs:494-495 — so the rich renderer is available. Neither surface accepts
`--json`, so a caller of the frozen JSON schema cannot use them at all. Fix: render both
surfaces through `diag::render_human`/`render_json` (mapping the `ffi-c`/`ffi-gen`
diagnostics' codes onto `diag::Diagnostic`), and accept `--json`.

`[P2] A formatter write failure is reported as E0004, which phase-01 §7 defines as "malformed numeric literal" — crates/driver/src/pipeline.rs:303`

`link::format_source` returning `Err` is emitted as `diag::Diagnostic::error("E0004",
message)` (pipeline.rs:303). `E0004` is a lexer/parser-range code — phase-00 §3 reserves
E0001–E0099 for Lexer/Parser, and phase-01 §7's table pins E0004 to "malformed numeric
literal" (docs/plans/phase-01-lexer-parser-ast.md:337) — and the parser uses it for
exactly that at three sites (parser/src/pat_ty.rs:616, 626; parser/src/item.rs:191).
Concretely, `tn fmt --write` on a file in a read-only directory produces a diagnostic
that a user (or a `//~ ERROR` expectation) reads as a numeric-literal syntax error, and
the `fmt.rs` suite cannot assert an IO-failure code because none exists. Fix: either
route the failure through a tooling-specific code or extend the frozen table with a
`fmt` IO code; `link/src/lib.rs:7` already documents E0004 as the formatter-failure
code, so whichever way is chosen, `link` and the spec must be corrected together.

`[P2] `tn test` silently drops `//@ compile-flags` that `ui.rs` forwards, so the two harnesses disagree — crates/driver/src/test_runner.rs:100`

`run_one` builds `Options` from a hand-maintained allow-list of 11 flags
(test_runner.rs:90-150) with a final `_ => {}` arm that discards everything else.
`ui.rs` forwards every `directives.compile_flags` entry to the `tn` binary
(crates/driver/tests/ui.rs:71-73). The fixtures in `tests/**` already rely on flags the
runner drops: `--emit-c` (7 fixtures, e.g. `tests/codegen/hello.tn`), `--emit-llvm` (4),
`--emit-hir` (1, `tests/hir/desugar.tn`). So `tn test` and
`cargo test -p driver --test ui` run the same corpus with different effective options; a
fixture that only fails under the emit path — the emit stages run codegen and can raise
E0701/E0801 — is invisible to `tn test`. The `--emit-*` fixtures also assert nothing
about the emitted text (they are plain `run-pass`), so the emitted HIR/C/LLVM is
unvalidated by the directive suite in both harnesses. Fix: route `test_runner`'s flag
handling through `cli::parse` (or a shared `Options::from_directives`) so the two paths
cannot diverge, and add sidecar/`//~` expectations for the emit fixtures.

`[P2] `//@ runtime-fail` never executes the program in either harness — crates/driver/tests/ui.rs:110`

`ui.rs`'s `RuntimeFail` arm only asserts that `tn check` succeeded, with the comment
"No backend yet; treat as compile-only for now" (ui.rs:110-117) — a comment that is
false: both backends exist and `codegen.rs` builds and runs programs 458 times.
`test_runner.rs:198-202` does the same. A fixture whose program traps at runtime is
therefore green in both harnesses. No fixture currently uses `runtime-fail` (0 of 966
`tests/**/*.tn`), so the defect is latent rather than active, but the directive is
documented as a first-class mode by phase-00 §5.4 and advertised in `ui.rs`'s header
comment (ui.rs:15). Fix: either implement the mode (build + run, expect a non-zero exit,
in `codegen.rs` where the runners live) or delete the mode and the stale comment from
both harnesses and the module docs.

`[P2] 77 `run-pass` fixtures have neither an `.expected` sidecar nor a documented `check-only` reason, and no test enforces the rule — crates/driver/tests/codegen.rs:11226`

The output contract is stated twice — "a behavior fixture requires an expected output; a
check-only fixture carries a documented reason" (crates/driver/src/test_runner.rs:12-14)
and "the migration counter is printed by `scripts/check_status.py`"
(docs/IMPLEMENTATION_PLAN.md:618) — but `run_pass_expected_sidecars` skips a fixture
whenever the sidecar is absent or `check_only` is set (codegen.rs:11226-11233) and
asserts nothing about the remainder. Measured over `tests/**`: 491 `run-pass` fixtures,
372 with a sidecar, 42 `check-only`, and **77 pending** — neither asserted nor
documented. Nothing fails on that number, so the corpus silently regresses toward
check-only as fixtures are added. Fix: make the oracle assert the pending count (or move
the counter into the test), so the documented rule is enforced rather than merely
reported.

`[P2] Two Phase 49 CLI modules duplicate three helpers verbatim inside one crate — crates/driver/src/translate_c.rs:61`

`host_triple()` (translate_c.rs:70-74) and `gen_c_header.rs:79-83` are identical;
`take_value(args, &mut i, flag)` (translate_c.rs:77-82) and `gen_c_header.rs:85-90`
are identical; and `parse_define(spec)` (translate_c.rs:61-66) is byte-identical to
`cli.rs:209-214` in the *same crate*. Under ENG-2.5 the third occurrence is the signal
to extract; here `parse_define` and `host_triple` are literally the same function in one
binary, which ENG-2.4 (reuse the canonical implementation) disallows outright. The
`-o`/`--target`/value-pair grammar is also a third near-copy of the same pattern. Fix:
move `parse_define`, `host_triple` and `take_value` into one shared module (a
`cli`-owned `args` helper is the natural home, since `cli.rs` is already the shared
parser) and have both Phase 49 surfaces and `cli::parse` call it.

`[P3] `--emit-tokens` prints the token stream but discards every lexer diagnostic — crates/driver/src/pipeline.rs:308`

`lex(sm, src)` returns a `LexResult` carrying `errors`; the `--emit-tokens` block
iterates `lexed.tokens` only (pipeline.rs:310-312) and drops `lexed.errors`. A file with
an invalid byte or an unterminated string prints a token stream with no diagnostics on
the `--emit-tokens` path and the run continues (the parse stage re-lexes and does
report, so the user still sees errors later). Fix: emit `lexed.errors` alongside the
dump, matching how every other stage handles its diagnostic vector.

`[P3] `--emit-loops` panics if a loop owner has no body — crates/driver/src/pipeline.rs:1076`

`analyses::mir_loops::analyze` derives its `functions` list from `mir.bodies`
(crates/analyses/src/mir_loops.rs:58-69), so the two cannot actually diverge today and
the `expect` is unreachable — but it is a `panic!` on a path reached from user-controlled
input (`--emit-loops`), which phase-00 §6 invariant 4 ("the driver never panics on
malformed source") and ENG-2.8 (no `expect` that hides failure) both disallow. `gating`
handles the same lookup with a `let ... else` (crates/analyses/src/mir_loops.rs:149), so
the safe spelling already exists in the codebase. Fix: mirror `mir_loops.rs:149` and skip
the body when absent.

`[P3] Flags with no effect for the chosen command are accepted silently — crates/driver/src/cli.rs:418`

`parse` validates flag *shape* but never flag/command *compatibility*. `tn fmt
--emit-mir a.tn` returns at the fmt short-circuit (pipeline.rs:292-306) with the emit
flag ignored; `tn check -o out.exe` ignores the output path (only
`building && backend == …` consumes it, pipeline.rs:1307/1356); `tn fmt -o` is ignored
because `link::format_source` takes `input` and `write` only (pipeline.rs:301); `tn lint
trusted --json` ignores `--json` because the lint branch returns before `main.rs` renders
(pipeline.rs:748-771); `tn check --backend c` is inert unless `--emit-c` is also given
(pipeline.rs:1223-1224); `tn test --emit-mir` is inert because the runner hard-codes
`Command::Check` (test_runner.rs:152). A user asking for JSON diagnostics from `tn lint`
or an output path from `tn check` gets a silent no-op rather than an error. Fix: reject
the incompatible combinations in `parse`, the way `--write-lock` already is
(cli.rs:425-429).

`[P3] A canonicalization failure silently disables the Phase 44/49 namespace-root bridge — crates/driver/src/pipeline.rs:133`

`active_target` canonicalizes the input and each candidate source directory, falling
back to the raw path on failure (pipeline.rs:133, 139). If either `canonicalize` fails —
a deleted package directory, a path on an unavailable drive, a permissions problem on a
parent — the prefix comparison at pipeline.rs:140 fails and the function returns `None`,
which callers interpret as "no build target" and fall back to
`FsModuleLoader::from_root_file` (pipeline.rs:578-591). The consequence is silent:
declared namespace roots (including generated C-import roots) stop redirecting imports
and the compilation resolves with different, root-relative semantics instead of
reporting that the root table could not be applied. Fix: distinguish "no target owns
this file" (legitimate) from "the owning target's directory could not be resolved"
(diagnose), e.g. by comparing non-canonical paths when canonicalization fails.

`[P3] `main.rs` contains an unreachable error branch and panics on non-UTF-8 argv — crates/driver/src/main.rs:14`

`cli::parse` already returns `Err("no input file given")` for every non-`test` command
without input (cli.rs:418-424), so `main.rs`'s `opts.input` `None` branch (main.rs:51-57)
is dead code — reachable only if that invariant is ever broken, in which case it silently
changes exit code 2 into a different message. `run` also collects `std::env::args()`
(main.rs:14), which *panics* on any non-UTF-8 argument, so `tn check <path with invalid
UTF-8 bytes>` aborts instead of reporting an error; on Windows this is a realistic path
shape. Fix: replace the dead branch with an `unreachable!`/`debug_assert!` documenting
the invariant, and use `std::env::args_os()` with a lossy diagnostic.

`[P3] IMPLEMENTATION_PLAN.md §2.2 P2-16 notes a `codes()` duplicate that no longer exists — docs/IMPLEMENTATION_PLAN.md:556`

§2.2's prose says "The duplicated `codes()` helper between `driver` and `test_runner`
remains a cosmetic follow-up", while the tracker row P2-16 at line 531 lists the same
item as DONE. A repository-wide search for `fn codes(` finds no definition anywhere in
`crates/driver/` (source or tests); the nearest survivors are unit-test helpers in
`analyses`, `mir`, `resolve`, `build` and `pkg`. So the note is stale documentation that
will send the next reader hunting for a duplicate that was already removed. Fix: delete
the sentence from §2.2's P2-16 notes.

## 5. Spec conformance

Governing phases: **phase-00** (CLI surface, test harness, renderers, determinism),
**phase-44** (packages, lockfile, build graph, actions, namespace roots), **phase-47**
(`--explain-parallel`, `--parallel=`, region DAG threading), **phase-49** §6.1/§8.2
(`translate-c`, `gen-c-header`), plus **phase-43/48/50/51** for the discovery, prelude,
layer and entry-rule wiring the driver sequences.

Conformant:

- **CLI surface (phase-00 §5.3, DoD 5).** Every flag the roadmap names is parsed;
  unknown flags are rejected with usage (cli.rs:402-404); `--help`/`--version` exit 0
  (main.rs:32-39); malformed input exits 2. Separate `--emit-*` flags rather than a
  single `--emit`, matching phase-00 §12's frozen decision.
- **`--emit-*` semantics (§2.2 P2-16 notes).** The documented behaviour — "print their
  snapshot and *continue* the pipeline (only `--emit-tokens` runs before `parse`)" — is
  what the code does: `--emit-tokens` at pipeline.rs:308 precedes `parse_with` at 318,
  while `--emit-ast` (898), `--emit-hir` (911), `--emit-mir` (1062), `--emit-loops`
  (1066), `--explain-parallel` (1098), `--explain-memory` (1018), `--emit-c` (1304),
  `--emit-llvm` (1353) and `--emit-build-graph`/`--emit-namespace-roots` (539-545) all
  sit mid-pipeline and do not return. So the notes and the code agree; the only defect
  is the dropped lexer diagnostics on the one pre-parse path (F8).
- **Rendering and determinism (phase-00 §5.2, §6 invariants 1/4/5).** `main.rs` renders
  once, after the pipeline, via `diag::render_human`/`render_json`
  (main.rs:77-84); the pipeline itself only emits into the `Handler`. Session keys carry
  no `DefId`, no diagnostic text and no hash-map order (session.rs:8-15, verified by
  reading `snapshot_json`/`program_fingerprint`). Phase-00 §12's "separate flags"
  decision is honored.
- **`tn test` compile-only split (P2-13, phase-00 §5.4).** `test_runner.rs` is check-only
  and documents the split at test_runner.rs:6-14, with the runtime half in
  `codegen.rs::run_pass_expected_sidecars`; `check_only` fixtures are honoured and
  `run-env`/`compile-flags` are forwarded by the sidecar oracle (codegen.rs:11234-11243).
  The remaining spec-level gaps are the two harness bugs (F5, F6) and the 77 pending
  fixtures (F7), not the split itself.
- **Phase 44 §13 lockfile rules.** `--write-lock` writes only for `build`/`run`
  (cli.rs:425-429, pipeline.rs:350), never after a failed resolution (pipeline.rs:340-342
  guarantees a clean error count first), `--locked` fails before the write so a stale
  lockfile is never silently refreshed, and `check` writes no lockfile — asserted by
  `packages.rs:480-489`. E4401 for a write failure is flagged as a recorded SPEC-GAP in
  the code itself (pipeline.rs:357-360), which is the ENG-1.3 protocol applied correctly.
- **Phase 44 §14/§18 debug surfaces.** `--emit-build-graph` prints build + action graph
  (pipeline.rs:539-542) and `--emit-namespace-roots` prints the finalized table
  (pipeline.rs:543-545), both before discovery, both byte-stable and both pinned by
  byte-identity tests.
- **Phase 47 §40/increment J.** `--parallel=<mode>` accepts exactly `deterministic` and
  rejects anything else at the CLI (cli.rs:268-278), matching the rev-41 record;
  `--explain-parallel` reports nodes/edges/maximum width/owned places/`depends:` from
  `analyses::mir_parallel` (pipeline.rs:1098-1166) and is asserted verbatim by
  `explain_parallel.rs`. §14 item 9 records that the flag is "parsed and used by
  nothing", which is exactly what `cli.rs` implements (the field is never read downstream)
  — so the code matches the *recorded* deferral even though the field is inert.
- **Phase 49 §6.1 / §8.2.** Both surfaces are dispatched ahead of the shared parser
  (main.rs:23-27), parse their own grammars, and implement the documented selection
  rule ("every top-level `extern(C)` declaration in FILE, selected and reported",
  gen_c_header.rs:513-526). Recorded limitations (`-U`/`--clang`/`--sysroot` inertness)
  are warned about rather than pretended (translate_c.rs:182-199), which is §6.1's
  "the CLI warns instead of pretending they took effect".

Divergences:

1. **Three renderer formats vs phase-00 §5.2/§11** — "Human + JSON renderers both exist
   from day one" is a frozen decision, yet `translate-c` and `gen-c-header` render with
   four different `eprintln!` shapes and no JSON (F4). The frozen schema is only
   reachable through the main pipeline.
2. **E0004 outside its reserved range** (F5 of §4) — phase-00 §3 and phase-01 §7 both
   scope E0004 to the parser.
3. **E0701/E0801 are unreachable from the driver's own error paths.** The tracker's
   P1-4 item ("`unreachable!()` → E0701/E0801 diagnostics in both backends") is DONE, and
   the codes originate in the backends (`codegen-c/src/runtime.rs:55`,
   `codegen-llvm/src/runtime.rs:157-165`). The driver's contribution is that it returns
   early when `codegen.errors` is non-empty (pipeline.rs:1298-1303 for C,
   pipeline.rs:1347-1352 for LLVM) and that its link-failure mapping reuses E0702/E0803
   as defaults (pipeline.rs:62, 1317, 1370). Conformance is fine, but note the C branch
   emits E0702 while LLVM emits E0803 for the *same* class of failure, and the
   `.expected`-sidecar differential is what keeps them honest — so a backend-specific
   code is deliberately visible to users.
4. **`//@ runtime-fail` (phase-00 §5.4) is defined but unimplemented** — see F6.
5. **`check_only` is enforced by the sidecar oracle but not by `tn test`**, which
   check-runs a `check_only` fixture without complaint — harmless today, but it means
   the documented reason string has no machine reader in the primary harness.

## 6. Test coverage

**Integration tests (`crates/driver/tests/`, 15 files, 586 `#[test]` functions):**

- `codegen.rs` (12 573 lines, 458 tests) — the differential core: `tn build --backend
  <b> <src> -o <exe>` then execute, both backends, output compared, under a 30 s
  per-program timeout (RUN_TIMEOUT, codegen.rs:22) and a global mutex
  (CODEGEN_LOCK, codegen.rs:15). Covers the full language matrix: moves/ownership,
  drops and drop order, closures, GC (`TN_GC_THRESHOLD=1` forcing collection),
  generics and instance dedup, classes/itables, SIMD, fixed arrays and const generics,
  FFI (extern C/native, function pointers, foreign globals), parallel regions
  (`--explain-parallel`, `--parallel=deterministic`), layers/`std` availability, and
  `entry_signature_is_validated` (codegen.rs:12032) for E5101.
- `ui.rs` — the directive harness over all 966 `tests/**/*.tn`, invoking `tn check`
  with the fixture's `compile-flags` and asserting exit status plus expected codes in
  combined stdout/stderr. Plus 5 directive-parsing unit tests.
- Phase 44 CLI tests: `packages.rs` (27: E4401–E4409, `--locked`, `--write-lock`,
  `internal`, `layer`), `buildgraph.rs` (10), `actions.rs` (11), `namespace_roots.rs`
  (7), `workspaces.rs` (8).
- Phase 49: `translate_c.rs` (23 tests for both surfaces, including exit-code 2 on
  malformed args, `-o -` to stdout, selection report on failure, `emit-c-header` alias,
  and E4905/E4909/E4911/E4916/E4922).
- `modules.rs` (18), `c_import.rs` (10), `fmt.rs` (3),
  `explain_parallel.rs` (2), `mir_markers.rs` (1), `shared_diagnostics.rs` (1),
  `test_runner.rs` (1).
- 30 `#[test]` unit tests in `src/` (cli 17, session 5, pipeline 3, plus the in-module
  tests of `translate_c`/`gen_c_header` helpers).
- `tests/**/*.tn`: 966 fixtures — 491 `run-pass` (372 asserted via sidecar on both
  backends, 42 documented check-only, 77 pending), 475 `compile-fail`.

**Important CLI/pipeline behaviour with no test:**

- **`tn run` end-to-end.** `run_built_env` invokes `tn build` and then executes the
  artifact itself (codegen.rs:131-198); the `tn run` path in the driver
  (pipeline.rs:1384-1390, including its E0703 mapping) is never exercised by any test.
- **`--json` diagnostic rendering.** Only one fixture uses the flag
  (`stub_error_json.tn`), and neither harness asserts the JSON *shape* — `ui.rs` only
  greps for expected codes in combined output. The frozen JSON schema
  (phase-00 §5.2) has no test.
- **`tn lint`.** No test runs `tn lint trusted`, including its E4015 branches
  (pipeline.rs:748-771).
- **`--emit-loops`, `--emit-tokens`, `--emit-ast`, `--emit-build-graph` output
  *content*.** Determinism and failure modes are tested for the two Phase 44 dumps;
  nothing asserts that `--emit-tokens` prints the right tokens (F8) or that
  `--emit-loops` renders a loop.
- **`Session` snapshot round-trip on disk.** `save_to_disk`/`load_from_disk` and their
  effect on cache keys (F2) are tested only by the in-crate JSON round-trip unit tests
  (session.rs:359-393), never end-to-end; no test asserts that two consecutive `tn
  build`s hit the cache, or that a `tn test` run does not poison the next build.
- **The `fresh` link-skip branch** (pipeline.rs:1312, 1361) has no test at all — no test
  builds twice and asserts clang was skipped, and none covers the vacuous case (F1).
- **Command/flag compatibility** (F9): no test asserts that `tn fmt --emit-mir` or
  `tn check -o` is rejected or honoured.
- **`translate_c`/`gen_c_header` IO failure paths** (unwritable directory, missing
  header) — exit 2 is tested for malformed args only (translate_c.rs:430-455).
- **Driver-side E4904 classification** (pipeline.rs:33-90) is unit-tested for
  `contains_symbol_token` only (pipeline.rs:1452-1472); the end-to-end E4904 path is
  covered indirectly by `extern_c_fnptr_local.tn`'s check-only comment
  ("calls undefined external import register_cb; cannot link").

## 7. Risks and technical debt

1. **`pipeline.rs` is a 1474-line god-file with a 1122-line `run_inner`** (pipeline.rs:270-1391),
   far past ENG-3.4's ~50-80-line target and ENG-3.6's 500-800-line cohesion review
   threshold. Every phase since the split has appended to it; the 49C pre-discovery
   stage alone is 60 lines of nested conditionals (pipeline.rs:463-522). It is the
   single largest correctness risk in the crate because a stage-ordering regression is
   easy to introduce and hard to see in review. No owner is named in the docs for this.
2. **The stale-artifact/stale-cache class of defect** (F1, F2, F3): three separate
   mechanisms — the vacuous `all_hit`, the unbounded global `session.json`, and the
   silent `active_target` fallback — all fail *silently* toward "reuse something old".
   `c_import.rs:30-34` shows the team already hit the leak once and worked around it in
   the test rather than in the driver. Owner is unnamed; trigger is any incremental or
   CI change.
3. **Responsibility drift against layering rule 5** (F3): five domains implemented in
   the driver. The docs' own gate is "enforced by reviews, not the compiler"
   (PROJECT_STRUCTURE.md:83), so this is exactly the drift that review gate exists to
   catch, and it has already accumulated across phases 49/50/51.
4. **The `main`-vs-entry ambiguity** (F1 of §4): the driver's entry check and codegen's
   entry selection use different rules, so the E5101 message can point at a declaration
   that is not the entry. This becomes load-bearing the moment a library module declares
   its own `main` — a pattern the codegen test at codegen.rs:269-287 already exercises
   with `requires` instead of a parameter.
5. **Diagnostic surface fragmentation** (F4): three renderers and no `--json` on the
   Phase 49 surfaces. Any tooling that consumes the frozen schema (IDE, CI) cannot use
   `translate-c`/`gen-c-header` output. Owner: Phase 49 (the surfaces are new).
6. **The directive corpus's oracle coverage is drifting** (F7): 77 of 491 `run-pass`
   fixtures are unasserted, and the counter that reports it is a script rather than a
   test. Trigger: every fixture added without a sidecar. Phase-29 tooling owns the
   contract per IMPLEMENTATION_PLAN.md:618.
7. **`codegen.rs` at 12 573 lines with 458 tests behind one mutex** (codegen.rs:15) —
   ENG-3.6 cohesion, and a serialization bottleneck for the whole driver test suite.
   No owner named.
8. **CLI grammar duplication across three modules** (F10) plus the unvalidated
   flag/command compatibility (F9): every new CLI flag must be added in up to three
   places (`cli::parse`, the `test_runner` allow-list, and a Phase 49 grammar) and the
   omission is silent.

## 8. Recommendations

1. **Fix the vacuous link-skip and the E5101 entry rule** (both P1). Smallest coherent
   change: `let mut all_hit = !cache_keys.is_empty();` at pipeline.rs:1273, and select
   the entry DefId once (root module's `main`, or reuse `mir::Mir::entry_body`) and
   validate only that declaration at pipeline.rs:798-804. Both are a few lines and both
   remove a class of silent wrong answers.
2. **Bound the session snapshot to the current compilation.** Persist only the
   `fingerprints` entries the run actually loaded (pipeline.rs:1238-1251) keyed by
   canonical path, and drop the restore-everything behaviour at session.rs:80-83. This
   removes the cross-invocation cache-key leak (F2) and the `TN_INCR_DIR` workaround the
   test suite needed.
3. **Extract the driver's five domain helpers into their owning crates** (F3):
   `emit_link_error`/`contains_symbol_token` → `link`; `program_fingerprint`/`cache_tag`
   → `link::cache`; `active_target` → `build`; `collect_c_imports`/`discovery_loader` →
   `build::cimport`. Do it in four small moves, one crate at a time, with the existing
   tests as the gate — this is the layering rule the docs claim to enforce.
4. **Make one diagnostic path.** Render `translate-c`/`gen-c-header` through
   `diag::render_human`/`render_json` and accept `--json` (F4); fix the E0004 misuse
   (F5); and share `parse_define`/`host_triple`/`take_value` between `cli.rs`,
   `translate_c.rs` and `gen_c_header.rs` (F10). One coherent "CLI hygiene" change.
5. **Align the two harnesses and enforce the oracle rule.** Route
   `test_runner`'s `compile-flags` through `cli::parse` (or a shared
   `Options::from_directives`) so `tn test` and `ui.rs` cannot diverge (F5); decide
   `runtime-fail` — implement or delete (F6); and assert the pending count
   (77) inside `run_pass_expected_sidecars` so the documented contract is enforced
   rather than reported (F7).


