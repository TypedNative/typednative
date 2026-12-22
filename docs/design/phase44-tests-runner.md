# Phase 44 §21: the executing test runner (OPEN-44-T1)

Status: **decisions confirmed by the owner and implemented, 2026-11-17** · non-normative
Specification: [`phase-44-build-packages.md`](../plans/phase-44-build-packages.md) §21 rev 22 (**frozen**; it wins on every rule)
Related: Phase 00 §5.4 (directives and expectations), Phase 29 (tooling), `crates/driver/src/test_runner.rs`,
`crates/driver/tests/codegen.rs::run_pass_expected_sidecars`, `crates/test-support/src/par.rs`

## 1. What the specification already fixes

Nothing below may contradict these; they are restated only to mark what this note is *not* deciding.

1. **Declaration (§21 item 1).** `b.test(name, root)` declares a test target; `b.test_suite(name, directory)`
   declares a suite whose members are the `.tn` files of `directory` that begin with a Phase 00 §5.4
   directive header. The directory is expanded when the graph freezes, in the §20.2 item 3 order; a missing
   directory is **E4435**.
2. **Configuration lives on the suite (§21 item 2).** The `link_c_*` calls and the §20.5 link inputs apply to
   every test of the suite. A test needing different C code is its own package. The expected output stays a
   `.expected` sidecar.
3. **Phase 00 is unchanged (§21 item 3).** No directive configures C; a `.tn` file names no source, flag or
   library.
4. **Observable requirements (§21 item 4).** A test program is built from its target's link inputs exactly as
   `tn build` would; a `run-pass` test is executed and its output compared; a failure names the suite and the
   file; the §20.4 C actions are cached by `ActionKey`.

## 2. The question (OPEN-44-T1)

§21 item 5 records what is missing: `tn test` today **checks** a directory of directive-carrying files
in-process, and the *execution* of `run-pass` files with a sidecar happens in a Rust test
(`run_pass_expected_sidecars`). Nothing runs a package's declared tests, and nothing decides how a suite
relates to that existing machinery, how it is parallelized, or what of a test is cached.

The decisions below are the note's subject.

## 3. D1 - `tn test` keeps one name and two modes, keyed by the package

**Decision.** `tn test <input>` resolves the package that owns `<input>`:

- **package mode** when that package has a manifest (`package.tn.json`) **and** its `build.tn` declares at
  least one test target or suite: the declared tests are built and executed (§4-§8);
- **corpus mode** otherwise: exactly today's contract - the in-process check-only runner over the directive
  files under `<input>`, with the same `N passed, M failed` summary and the same exit codes.

The corpus (`tests/**/*.tn`, no manifest above it) therefore stays in corpus mode and behaves identically.
`tn test` with no argument still defaults to `tests`.

**Why the manifest, not a flag.** A flag (`--package`) splits one command into two behaviours the caller must
remember, and the corpus is already invoked as `tn test tests` in the gates. The manifest is the same signal
every other stage uses to say "this is a package" (§2 of the specification), so the dispatch needs no new
syntax and no new state.

**Why not one mode.** The corpus's execution has properties a package suite must not inherit: the Rust
sidecar sweep asserts the *backend differential* (LLVM against the frozen C backend) and runs the fixtures
through `par_map` with per-job scratch names. Folding that into `tn test` would either duplicate the harness
or make every corpus check spawn a second compiler. The two modes share the directive parser, the expectation
checker and the report shape; they differ in what they execute and in what they compare against.

## 4. D2 - discovery is declared, and the suite is a target

**Decision.** The graph mapping: a `b.test_suite(name, directory)` becomes one `BuildTarget` of
`TargetKind::Test` whose `root` is the suite directory and whose member list is the expanded file list, in the
§20.2 item 3 order. `b.test(name, root)` becomes one `TargetKind::Test` target whose member list is the single
file. The member list is part of the frozen graph and is printed by `--emit-build-graph`, like the C source
list (§20.3).

**No implicit `tests/` convention in v1.** A package that wants a suite declares it. §21 item 2 puts the
configuration on the suite, and a convention would silently sweep in files that are not tests - the corpus
itself has `tests/` directories that are not a package suite. If a convention is wanted later it is an
additive declaration, not a rule this note can assume.

**Membership is the §5.4 header, not the extension alone.** A `.tn` file without a directive header in a suite
directory is **skipped**, because §21 item 1 defines membership by the header and a package's `tests/`
directory may hold helper modules a test imports. This is recorded as a limitation: a misspelt directive makes
a file look like "not a test"; the mitigation is that `--emit-build-graph` prints the member list, so a suite
of the wrong size is visible without running it. "Begins with a directive header" is read literally: the
header is the leading block of blank lines and comments, so a file whose first line is `import c "..."` and only
then `//@ run-pass` is **not** a member. That was measured on the first C-helper fixture written for this note;
the fix is to put the header first, which is the corpus convention anyway.

**A path argument narrows the run (owner decision, 2026-11-17).** `tn test <path>` in package mode:

| The argument | What runs |
|---|---|
| the package root, or a directory that contains suites | every declared test |
| a suite directory | that suite's members |
| a path naming one declared member | that member only |
| no argument | the package of the working directory if it declares tests, else `tests` (today's default) |

Narrowing is what the caller obviously means: someone who writes `tn test src/um.tn` wants one test, not the
package, and the measured cost of running the whole thing is minutes against seconds. The risk that a gate
silently runs less than expected is answered by the report, not by refusing to narrow: **the summary always
says what ran** - `ran 1 of 37 declared tests (filtered by src/um.tn)` - and the exit code is unaffected. A
path inside the package that is **not** a declared member is an error, not "run everything" and not "run
nothing": **E4432** (the reserved code whose row already covers *invalid path*), naming the path and the
package's declared count. E4435 is not used because the file exists; E4436's row is scoped to C source
operations and would need a specification edit to widen.

## 5. D3 - two phases: build once, then run in parallel

**Decision.** A package-mode run is two phases, in this order.

1. **Build once.** One compilation of the package: `build.tn` analysis, the `ActionGraph` freeze, the §20.4 C
   actions (once - they are package-level, not per test), and one program per test built with the package's
   target configuration and link inputs. Each test's program goes to a scratch path, and its build is a normal
   `tn build` including the program cache, so an unchanged test is a cache hit.
2. **Run in parallel.** The built programs are executed concurrently, each in its own scratch directory, and
   the report is assembled in input order.

**Why not build in parallel too.** The builds share the package's action cache, its `target/c/<lib>/` output
directories, and the nested `link_typednative_library` build of §20.5 item 4. Two concurrent test builds would
race on those files; the program cache is content-addressed and safe to read concurrently, but the C outputs
are plain files. The measured cost of a build phase is the C toolchain's, which the `ActionKey` cache already
makes near-zero on a re-run; the run phase is where a suite's wall time goes, and that is the phase this note
parallelizes.

**Default parallel, and what the number is.** The run phase uses `test_support::par::jobs()`: `TN_TEST_JOBS`
when it holds a positive number, otherwise `min(available_parallelism, 16)`. A suite never serializes by
default: the measured harness numbers are why - 3 workers 175 s, 4 workers 158 s, 16 workers 116 s on 16
cores, with 24 and 32 no better. `TN_TEST_JOBS=1` is the documented serial order (the reproducible order for a
debugging session), and every worker's scratch name is derived from its job index, the rule `AGENTS.md`
records for the corpus sweeps.

## 6. D4 - the build is cached, the result is not

**Decision.** No test **result** is ever cached or reused. The program cache and the action cache make the
*build* cheap; the program is executed every time the runner runs it.

**Why.** A test's purpose is the observation. Its result depends on everything the program does at run time -
the clock, the file system, the environment, thread scheduling - and none of that is in any `ActionKey`. A
cached pass would turn a flaky or environment-dependent test green forever, which is worse than a slow gate.
This is also why the Rust side (`cargo nextest`) caches builds, not results.

A test whose *build* fails is not a cached result either: the failure is reported with the compiler's own
diagnostics at their spans, plus a line naming the suite and the file (§21 item 4), and the run phase does not
start for it.

## 7. D5 - the expectation, and the kinds

**Decision.** The four kinds are Phase 00's, unchanged.

| Kind | Build | Run | Compare |
|---|---|---|---|
| `run-pass` | required | required | stdout against the `.expected` sidecar |
| `compile-fail` | must fail with the `//~` expectations | never | the diagnostics, as today |
| `runtime-fail` | required | required | a non-zero exit, and the `//~` expectations on stderr |

**A package `run-pass` test without a sidecar is a failure of that test**, not a silent check-only run. The
corpus keeps its lenient rule (a fixture without a sidecar is check-only, documented); a *declared* test is
declared to be observed, so the stricter rule applies to package mode only and nothing in Phase 00 changes.
The explicit opt-out is Phase 00's own `//@ check-only: <reason>`: a member that carries it is checked and not
compared, and the reason is the documented justification.

The line is the whole contract, so it is fixed here and pinned by a fixture (item 4 of §11):

```
FAIL <suite>/<member>: run-pass without <member>.expected - package mode always executes and compares; the
corpus is check-only. Create <member>.expected or declare the member `//@ check-only: <reason>`.
```

**No diagnostic code** (owner decision, 2026-11-17). `tn test`'s report is not the diagnostic stream, and an
agent filtering `error[E...]` would take a test failure for a compile error. Rejecting it at the declaration
was considered and rejected: it needs the directive header of every member read at analysis time, and it makes
`tn check`/`tn build` fail for a test being written - the opposite of §20.7 item 1. If a **second** static
suite error appears, the decision is re-evaluated and a declaration diagnostic with a reserved code is added
then; that is the recorded trigger (§10).

**Stderr is compared only where the kind says so.** `run-pass` compares stdout byte for byte after the
line-ending normalization the sidecar harness already applies; a test that prints to stderr is not failed for
it, so a diagnostic from a library cannot make a passing test red unexpectedly.

## 8. D6 - the report and the exit code

**Decision.** One line per failing test, in input order, each naming the suite, the file and the reason
(build diagnostics with spans, a stdout mismatch with the expected and observed lines, or the exit status), and
one final summary line `N passed, M failed` - the shape the corpus runner already prints, so a gate parses one
shape for both. When the run was narrowed (D2) the summary is preceded by
`ran N of M declared tests (filtered by <path>)`, so a short run cannot look like a full one; the exit code is
unaffected. Exit `0` when `M == 0`, `1` otherwise. `--json` is not extended in v1; a machine consumer that
wants structure can read the corpus runner's existing `--json` rendering of diagnostics (Phase 00 §5.2) for
the build half.

## 9. D7 - calling it from the gates

**Decision.** `cargo nextest run --workspace` runs the compiler's own Rust tests and says nothing about a
package's language tests; `tn test <package directory>` runs those. An agent gate that wants both runs both, in
that order, and a Rust test that shells out to `tn test` passes `TN_TEST_JOBS=1` (or a fraction of the outer
job count) so the two pools do not multiply - the same rule `partial_moves_suite` already follows.

`TN_TEST_JOBS` is inherited by the child programs, so a suite whose tests themselves spawn work does not
oversubscribe silently.

## 10. Recorded limitations and their triggers

- **No timeout.** A hung test hangs the runner; the report prints nothing for it. Owner: this note, when a
  suite first hangs in practice (a watchdog needs a decision on what "hung" means for a program that waits on
  a channel).
- **The build phase is sequential** (§5). Trigger: a measured suite whose builds dominate its wall time.
- **Membership by the directive header** (§4) makes a misspelt directive invisible except through
  `--emit-build-graph`.
- **Suite errors other than a missing directory are reported at run time, not at declaration** (§7). Trigger:
  a second static suite error appears (a member that cannot be a test, a suite that overlaps another) - then
  re-evaluate a declaration-level diagnostic and reserve a code for it. The sidecar decision is the record of
  why it was not done first.
- **`b.test_suite` in a dependency package.** The suite's programs are actions of that package, so §20.7
  item 2's `--allow-dependency-actions` rule applies unchanged; the note does not special-case it.
- **An empty suite is a failing suite.** A `b.test_suite` whose directory holds no member (every `//@` is
  misspelt, or the files are helpers) is reported as `FAIL <suite>: the suite declares no test ...`, not as a
  green `0 passed, 0 failed`. The decision is the same one that keeps a narrowed run honest: a gate must not be
  green because nothing ran.
- **`b.test` with C link inputs**: §20.1's table already allows `link_c_*` on a test target, so the existing
  surface applies; no new rule.

## 11. What the implementation will pin (written with it, not here)

1. A suite of three run-pass tests with sidecars runs them and prints `3 passed, 0 failed`.
2. A failing test names the suite, the file and the mismatch, and the exit code is 1.
3. A suite whose tests call a C helper uses the suite's `link_c_static`; removing the helper fails the link
   with **E4904** (the §21 item 6 scenario that today is check-only for want of a C provider).
4. A missing suite directory is **E4435**; a `run-pass` member without a sidecar fails.
5. The same suite under `TN_TEST_JOBS=1` reports the same lines in the same order.
6. A package with no declared tests keeps corpus mode: `tn test <dir>` prints the corpus summary unchanged.
7. `--emit-build-graph` lists the suite's members in the §20.2 item 3 order.
8. `tn test <one declared member>` runs that member only and prints `ran 1 of N declared tests (filtered by
   <path>)`; the same package invoked at its root prints no `ran ... filtered` line.
9. `tn test <a path inside the package that is no member>` is **E4432**, naming the path and the declared
   count.
10. A package with a `build.tn` that declares **no** test stays in corpus mode: `tn test <its directory>`
    prints the corpus summary, unchanged.
11. The `FAIL` line of item 4 is asserted byte for byte, and a member with `//@ check-only: <reason>` is
    checked and passes without a sidecar.

## 12. Traceability

| The note decides | Specification row |
|---|---|
| one `tn test`, two modes keyed by the package | §21 item 5 (the runner), §21 item 4 (observable) |
| the suite is a `TargetKind::Test` target with a member list | §21 item 1, §14, §18 |
| build once, run in parallel, `TN_TEST_JOBS` | §21 item 5, `AGENTS.md`'s harness record |
| no result cache | §21 item 4 (the C actions are keyed; the result is not named as cached) |
| the sidecar requirement in package mode | §21 item 2 and item 4; Phase 00 §5.4 untouched |
| narrowing a run by a member path, and saying so in the summary | §21 item 4 (observable), §21 item 5 (the runner) |
| no diagnostic code for a missing sidecar; E4432 for a non-member path | §21 item 4; Phase 44 §7's `E4432` row (*invalid path*) |
| the report shape | §21 item 4 ("a failure names the suite and the file") |

## 13. As built (2026-11-17)

- `b.test`/`b.test_suite` are evaluator calls (`build/src/buildtn.rs`), both lowering to `TargetKind::Test`
  with a `suite` flag; `buildgraph::test_members` expands a suite one level, in the §20.2 item 3 order, and the
  diagnostic is `buildgraph::test_path_diagnostic` - one definition shared by `tn build`/`tn check` and by
  `tn test`, so the two surfaces cannot disagree (E4435 missing, E4436 wrong kind, E4414 escaping the package).
- `BuildTarget::members` is part of the frozen graph and `--emit-build-graph` prints `members=a.tn,b.tn`.
- `driver/src/test_runner.rs` gains `package_tests` (mode dispatch), `select_tests` (the narrowing table of D2),
  and `run_package` (build sequentially, run with `test_support::par::par_map`, report in declared order). The
  linker arguments come from `pipeline::library_link_argument`, extracted from `c_link_inputs` so a suite and a
  normal build map a declared library the same way.
- Fixtures: `crates/driver/tests/test_runner_package.rs` (10) and five graph-level ones in
  `crates/driver/tests/packages.rs`. The corpus sweep is unchanged: `tn test tests` is 2071 passed, 0 failed.

