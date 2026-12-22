# Testing, timing and benchmarking

Status: **Design record**, 2026-11-20 (revised the same day after owner review: §4.4, §4.5, §9.1) · **the rules are now normative in the phase documents** (revision map in §13; CHANGELOG entry of 2026-11-20); this document keeps the rationale

Proposed Specification deltas: Phase 32 (the `@test` attribute and the `expect_abort` placement rule), Phase 51
(`std.time`, the monotonic clock and the benchmark helper), Phase 44 §21 (the runner), Phase 03 / 07 / 50
(`assert`, `assert_eq`, `black_box` and the formatting boundary), and Phase 18 / 20 (allocation counters and
`assert_no_leak`). The exact revision map is §13.

Base documents read for this draft: `docs/plans/phase-51-os-filesystem-process-library.md` (rev 18),
`docs/plans/phase-32-alignment-repr-attributes.md` (rev 10), `docs/plans/phase-44-build-packages.md` (rev 29,
§21), `docs/plans/phase-50-core-standard-library.md` (rev 108, §5.10/§5.11/§6), `docs/plans/phase-18-gc-non-moving.md`
(rev 9, §13), `docs/plans/phase-20-managed-strict-memory.md` (rev 7, §13), `docs/design/phase44-tests-runner.md`,
`docs/design/AUTHORING.md`, and the current implementation surfaces (`std.time` is a placeholder; `@test` and
`assert` do not exist; `print`/interpolation use the Phase 07 §4.8 textual form).

**Authority.** This is a Design, not a Specification. If it disagrees with a frozen phase document, the phase
document wins. The CHANGELOG and phase revisions of §13 were written on 2026-11-20; where they differ from the text
below (the environment variable names, E3209, E2006, the no-GC status), the phase documents are right.

---

## 1. Scope

### 1.1 In scope

- Native tests declared with `@test`, with a display name and a body-level expectation marker.
- Assertions usable in any function (`assert`, `assert_eq`, `assert_no_leak`, module `core.testing`) and the test-only `expect_abort` marker.
- A `tn test` runner for native tests: one process per test, one binary per package, deterministic results, a
  timeout, output capture, filtering and listing.
- A monotonic clock in `std.time`: `Instant`, `Duration`, and `Instant.now()`.
- Benchmark primitives: `black_box` and a library `bench` helper built on `Instant` and allocation counters.
- Runtime allocation/free counters and their use by `bench` and `assert_no_leak`.

### 1.2 Out of scope

- Wall-clock/calendar time (`SystemTime`), time zones, formatting of dates.
- `std.time.sleep` or a calendar provider; the runner timeout is process termination, not a language sleep.
- `@bench`, `tn bench`, a statistical benchmark harness, comparison against a baseline, criterion-style
  regression analysis.
- Property-based testing, fuzzing, mutation testing, doctests, snapshot testing (the corpus `.expected` mechanism
  remains the snapshot surface), and test coverage tooling.
- Dev-dependencies, test-only modules/packages, and stack traces/backtraces.
- Caching a test result; the build may be cached, the observation never is.
- `--json` runner output and `tn test --workspace` (both deferred; §12).

### 1.3 Terminology

| Term | Meaning |
|---|---|
| **native test** | A free function carrying `@test`, discovered and run by `tn test` |
| **file test** | A Phase 00 directive file run by the Phase 44 §21 runner, with a `.expected` sidecar |
| **test mode** | The compilation mode selected by `tn test` in which `@test` bodies are checked, lowered and run |
| **expectation** | The outcome a native test declares: `Pass` (default) or `Abort` with an expected message |
| **harness** | The compiler-generated `main` in a native test binary and the driver process that schedules it |
| **sample** | One timed batch in `bench` |
| **monotonic** | A clock that never goes backwards and has an unspecified epoch |

---

## 2. Prior rules retained

These rules are not changed by this draft and are cited so the Specification cannot silently contradict them.

1. **Textual form.** `print`, `println` and template interpolation use the Phase 07 §4.8 surface: strings,
   primitives, `bool`, `char`, `()`, tuples, arrays, slices and structs whose components are stringable. Enums,
   `T?`, `Result`, class/interface handles, pointers, vectors/SIMD and `unknown` are **E0313**. Phase 50
   P50-08-R6 explicitly defers a `Display`/`Debug`/`ToString` protocol and a `core.fmt`/`alloc.fmt` module; this
   draft does not add one.
2. **Equality.** `==`/`!=` require `core.cmp.Equatable` (Phase 50 §3.2, rev 100). There is no structural/derived
   conformance for user structs/enums in v1 (P50-08-R9); a test that compares a user type implements `Equatable`
   explicitly or asserts its fields.
3. **Abort policy.** A failed assertion, a trap and an unhandled failure terminate the process through the
   Phase 53 §2.9 mechanism (`typednative: ...` then `abort()`); nothing unwinds, no destructor runs, and the exit
   status is the platform's abort status. This is why a native test runner is process-per-test, not in-process.
4. **File tests.** `b.test`/`b.test_suite` and the Phase 44 §21 runner remain the directive-driven file-test
   mechanism (build a program, run it, compare stdout with `.expected`). Native tests are additive and do not
   change that contract.
5. **`std.time` ownership.** The module exists as the Phase 51 placeholder `export struct Instant { ticks: u64 }`
   in `crates/resolve/src/stdlib.rs`; no method and no runtime provider exist. Phase 51 owns OS providers, so it
   owns the clock. Phase 50 defines no `std` API surface; `std.time` is a Phase 51 provider module.
6. **No-GC dependency.** `semantics.no_gc`, `TN_NO_GC`, E2004/E2005 and the two runtime variants were
   specified by Phase 18 rev 9 / Phase 20 rev 7 and are **implemented** (commit `490de6c2`, Phase 20 rev 9: level 1,
   the consumed temporary). `assert_no_leak` therefore no longer waits for the mode; it waits for the counters
   (Phase 18 §14) and is unimplemented like the rest of this design.
7. **Prelude.** The prelude is fixed and guarded by E5004. Adding names to it shifts `DefId`s and reserves common
   identifiers, so the assertion names live in the library module `core.testing` (explicit import, §4.4) and
   `black_box` in `core.mem` (§8.1); none is a prelude name.

---

## 3. Decision matrix

| ID | Decision | Status | Source / note |
|---|---|---|---|
| T-01 | `@test` on a free function; optional literal `name`; default `module::function` | CLOSED | owner discussion 2026-11-20 |
| T-02 | Test function: no parameters, monomorphic, `void`, body; no method/`extern`/`export`/`async`/`meta` | CLOSED | §4.1 |
| T-03 | Expectation is inside the body: `expect_abort("message")` first top-level statement | CLOSED | owner decision 2026-11-20 |
| T-04 | Outcome enum is `Pass` (default) and `Abort`; `Fail` is not an outcome | CLOSED | owner decision 2026-11-20 |
| T-05 | `assert`/`assert_eq`/`assert_no_leak` are `core.testing` functions usable in any function; only `expect_abort` is test-only (first top-level statement of an `@test`) | CLOSED | owner review 2026-11-20 (revises the earlier test-only rule) |
| T-06 | `assert_eq` is a compiler-known function; requires `Equatable`; prints the values when stringable, otherwise the type and location (never E0313) | CLOSED | owner review 2026-11-20 (revises the earlier E0313 rule) |
| T-07 | Test bodies are checked/lowered only in test mode; `tn build` ignores them | CLOSED | §5.1 |
| T-08 | Native discovery is package-local, automatic; dependencies are not tested implicitly | CLOSED | §5.2 |
| T-09 | One binary per package, one process per test, synthetic main; result never cached | CLOSED | §6 |
| T-10 | Runner flags: list/filter/exact/skip/jobs/timeout/no-capture/no-run; default continue (fail-fast is not in v1) | CONSTRAINED | §6.4; timeout default OPEN |
| T-11 | A file is either native (`@test`) or corpus (`//@`), not both | CLOSED | §5.2; no mixed file |
| T-12 | A native package with no tests reports `0 tests` and exits 0 | OPEN | §12 O-04 |
| T-13 | Native tests with C link inputs are carried by a declared `b.test` target | OPEN | §12 O-05 |
| T-14 | Helpers may assert; no module gating is needed | CLOSED | §4.4 |
| T-15 | Native result is never reused; build cache and action cache are reused | CLOSED | §6.1, §6.4 |
| T-16 | The manifest-less corpus tree is not a native discovery root; a `@test` file inside it is a report error | CLOSED | §5.2 item 9; preserves corpus mode |
| C-01 | `Instant` is monotonic, nanosecond, `i64`; `Duration` is non-negative, nanosecond, `u64` | CLOSED | §7.1 |
| C-02 | `Instant.now()` is infallible and aborts on OS failure; no `Result` | CLOSED | Phase 53 policy |
| C-03 | Runtime provider `tn_clock_monotonic_ns`: QPC on Windows, `clock_gettime(CLOCK_MONOTONIC)` on Linux | CLOSED | §7.2 |
| C-04 | `Instant.now` is read-only and allowed in `parallel`; recognized by the owning module path (`std.time`) | CLOSED | Phase 51 rev 19 §2.9 item 3 (O-06) |
| C-05 | `Instant.now` in a `meta` body is E4213 | CLOSED | §7.3 |
| C-06 | Wall clock/`SystemTime` is deferred | DEFERRED | §12 D-01 |
| C-07 | `Instant`/`Duration` ordering/formatting is not added in v1 | DEFERRED | §12 D-02 |
| B-01 | `black_box<T>(value: T): T` is a compiler-known identity barrier | CLOSED | §8.1 |
| B-02 | `black_box` lives in `core.mem`; not prelude | CLOSED | Phase 50 rev 109 §4.1.1 |
| B-03 | `bench` is a library helper over `Instant`, `black_box` and allocation counters | CLOSED | §8.2 |
| B-04 | `bench(name, iterations, samples, f)` reports median/min and allocations/iteration | OPEN | §12 O-08; signature |
| B-05 | Standard deviation is deferred until `core.numeric` provides `sqrt` | DEFERRED | current `core.numeric` has only `numeric_add_u64` |
| B-06 | `@bench`/`tn bench` is deferred | DEFERRED | §12 D-03 |
| A-01 | Runtime `tn_alloc_count`/`tn_free_count` are monotonic `u64` counters | CLOSED | §9.1 |
| A-02 | `assert_no_leak` is explicit, no-GC only, default allocator only | SPECIFIED (not implemented) | Phase 20 §13 (rev 10); needs the counters of Phase 18 §14; the no-GC mode is implemented |
| A-03 | In GC mode `assert_no_leak` is rejected, never a silent pass | CLOSED | §9.2; code **E2006** (Phase 20 rev 10) |
| A-04 | Allocation counters exist only in a build that asks for them (test mode, `bench`, `assert_no_leak`); a normal build has no counter code | CLOSED | owner review 2026-11-20; §9.1 |
| T-17 | An assertion failure writes `typednative: assertion failed ...` to stderr, so `expect_abort` can match it | CLOSED | owner review 2026-11-20; §4.5 |
| X-01 | `@test` misuse is E3208; a misplaced `expect_abort` is E3209 | CLOSED | Phase 32 rev 11 assigns E3209 |
| X-02 | `assert_eq` on a non-stringable type is accepted and prints type and location | CLOSED | §4.5 |
| X-03 | Runner failures are report lines, not diagnostic codes | CLOSED | Phase 44 §21 D5/D6 precedent |

---

## 4. The test surface

### 4.1 Declaration

```tn
@test(name = "Teste 1")
function test_pass(): void {
    assert(1 + 1 == 2);
    assert_eq(2 + 2, 4);
}

@test(name = "Teste 2")
function test_out_of_bounds(): void {
    expect_abort("index out of bounds");
    let a = [1, 2, 3];
    let i = 5;
    print(a[i]);
}
```

Proposed rules:

- `@test` is a compiler-known attribute, valid only on a **free function** at module scope.
- The attribute has one optional named argument, `name`, whose value is a **string literal** (no interpolation,
  no const expression). Any other argument or a non-string value is E3208.
- The test function has no parameters, no generic parameters and no `where` clause; its result is `void`; it has
  a body. A method (class/struct/`extension`/`implements`/interface), a `meta function`, a `build` function, a
  closure, an `extern` function, an `export` function and `main` are E3208.
- `trusted` may accompany `@test` (the body may need the raw boundary). `requires`/`ensures` may accompany it;
  a contract failure is a test failure through the ordinary abort path. Any other function attribute (for
  example `@fast_math`) on the test is E3208; the function under test carries such attributes.
- A second `@test` on the same function is E3208.
- `@test` inside an item-level `when`/`for type` block or a structural loop is E3208 (or the item-block
  restriction code, if the owner prefers that code). Tests are not generated by structural expansion in v1.
- A file with `@test` and a Phase 00 `//@` directive header is **not** allowed; the file is either native or
  corpus. A file that contains both is rejected by `tn test` with a report line (not a compiler diagnostic),
  because directives are a runner surface, not the language.
- `@test` functions are private by default. They are not exported and do not form part of the package's public
  surface. The generated harness calls their `DefId` directly; no `export` is required or accepted.

### 4.2 Display names

- With `name`, the display name is exactly the string literal; spaces, punctuation and Unicode are allowed.
  It is opaque to the compiler; the function identifier remains the symbol.
- Without `name`, the display name is the canonical qualified name of the function in its module:
  `module::function`. In a single-file compilation, the existing module path for the file is used; no new name
  format is invented.
- Two tests with the same display name in one package are E3208 at the second declaration, whether the names are
  explicit or default. A custom name that equals another test's default name collides too.
- An empty `name` is E3208.
- `--filter` matches a substring of the display name; `--exact` matches the whole display name. The default
  qualified name is the stable fallback for tooling.

Examples from the owner discussion: the two snippets both named `"Teste 1"` are a duplicate-name error; the
function names must be distinct anyway.

### 4.3 Expectation inside the body

- `expect_abort("message")` is a **compiler-known marker**, not a runtime call. It records
  `TestExpectation::Abort { message }` in the test manifest and has no runtime effect. The message argument is a
  string literal and must be non-empty.
- It must be the **first statement** of the test body and must be top-level. In an `if`, loop, closure, helper
  function, or after another statement it is an error (the "expectation declared outside" rule). Two markers in
  one test are an error.
- No marker means `TestExpectation::Pass`.
- The message is matched, case-sensitively, against the child's captured stderr **after the `typednative: `
  prefix**. The status must be the runtime's abort status (Windows `0xC0000409`, Unix `SIGABRT`), not any
  non-zero exit. A segfault, an access violation, an allocation abort with a different message, or a timeout is
  a failure.
- If the test returns normally while the expectation is `Abort`, the runner reports a failure. If the test
  aborts while the expectation is `Pass`, the runner reports a failure.
- A child that dies in a global initializer before the test entry point is a harness error, not an expected
  abort. The dispatcher writes a start marker after global initialization; the parent requires it. This prevents
  a broken global initializer from satisfying `expect_abort`.

There is no `expects=Fail` attribute. `Fail` is not an outcome: a generic "expected failure" would make an
accidental `assert(false)`, a segfault or an OOM look like a pass. The useful enum is `Pass | Abort`; `Abort`
always carries the expected message. If a later feature needs more outcomes (for example a fuzz timeout), it adds
a deliberate variant with its own observable rule; it does not revive `Fail`.

### 4.4 Assertions and where they are usable

`assert`, `assert_eq` and `assert_no_leak` are compiler-known functions of the library module `core.testing`,
imported explicitly (`import core.testing.{assert, assert_eq}`). They are usable in **any** function, in a test or
in a helper, as Rust's `assert!` is. A module-level helper may therefore assert (`assert_close(a, b)`,
`check_invariants(x)`), and no module gating (a `cfg(test)` analogue) is needed. Production invariants still
prefer `requires`/`ensures`, but nothing forbids `assert` in normal code: a failed assertion is the Phase 53 abort.
Because the names are not prelude names, a user declaration called `assert` does not collide and no `DefId`
shifts.

Only **`expect_abort`** is bound to a test. It is recognized by its owning module (`core.testing`) and is valid only
as the first top-level statement of an `@test` body (§4.3); anywhere else, or repeated, or with a non-literal or
empty message, it is **E3209**. The checker's "test context" exists only to validate that marker. It is reset when
entering a closure, a `meta` body, a global initializer or a `build.tn` expression.

Consequence: `tn build` and `tn check` compile asserts in normal functions like any other call; only the
`@test` bodies are gated (§5.1).

### 4.5 `assert` and `assert_eq`

```tn
assert(condition);
assert(condition, "message");
assert_eq(actual, expected);
assert_eq(actual, expected, "message");
```

Proposed rules:

- `assert` takes a `bool` and an optional `string`. It is always active (there is no `debug_assert` in v1). A
  non-`bool` condition is E0301.
- `assert_eq` takes two operands and an optional `string`. The operands unify to one type `T`; `T` must conform to
  `Equatable` (the ordinary `==` rule; E0301 otherwise). It compares with the same semantics as `==`. Where a type
  has no `Equatable` conformance (Phase 50 grants none to enums, `T?` or `Result` by derivation), the test matches
  the value and asserts the payload or a field; this is a library fact, not an `assert_eq` rule.
- **Failure output.** Both write, to **stderr**, the line `typednative: assertion failed at <file>:<line>`
  followed by the optional message, then terminate through the Phase 53 §2.9 abort. For `assert_eq` the lines
  `  left: <value>` and `  right: <value>` follow when `T` has a textual form (`is_stringable(T)`, the Phase 07
  §4.8 predicate); otherwise the output is `  left/right: <type name> (no textual form)`. A non-stringable
  operand is **never** a compile error: an enum, `T?`, `Result` or a handle that is `Equatable` is exactly what
  tests compare, and `assert_eq` must not make it untestable. No `Display`/`Debug` protocol is introduced
  (Phase 50 P50-08-R6 is retained); the formatting reuses the existing `Print` lowering, which does not allocate.
- **stderr path.** The failure goes through an internal runtime entry (`tn_assert_fail`), not a public
  `print_err`, so it shares the abort line's stream. This is what lets `expect_abort("assertion failed")` (or a
  more specific message) assert that a function under test fails an assertion. The runner captures both streams
  and shows them on failure.
- `assert`/`assert_eq` do not run the test's destructors and do not unwind; they are as terminal as any trap.

---

## 5. Test mode and discovery

### 5.1 Test mode

`tn test` compiles the selected package in **test mode**. In test mode:

- `@test` bodies are checked, lowered and emitted; the compiler synthesizes the harness `main`;
- the package's normal `main` is not called (the harness replaces the entry point); whether it is emitted as dead
  code is an implementation choice;
- the test binary is a separate artifact from the normal program/library build and has its own cache key,
  including test mode and the discovered test list;
- `tn build` ignores `@test` bodies entirely. A broken test body does not block a normal build; `tn test
  --no-run` is the check/build path for tests.
- `tn check` does not check `@test` bodies. This follows the Rust/Zig model and avoids requiring test-only
  symbols in a normal build. A user who wants tests checked runs `tn test --no-run` (or `tn test`).
- `assert` in a normal function is compiled like any call; `expect_abort` there is E3209; only the `@test` body
  is gated.

The synthetic `main` and the test functions can be private. The compiler generates the dispatcher after
checking/lowering, using the collected test list; no source-level `export` or harness module is required.

### 5.2 Discovery

`tn test <input>` resolves the package that owns `<input>`:

1. **Native tests** are the `@test` functions in the package's modules (the root and its imported modules).
   Dependencies' `@test` functions are **not** run; a dependency is tested by its own package. If a future
   `--workspace` runs several packages, it does so explicitly.
2. **File tests** remain the Phase 44 §21 `b.test`/`b.test_suite` targets. They are unchanged and are not
   discovered from `@test`.
3. A package with both runs both: native tests first, then the declared file tests; the summary counts all, and
   each failure line identifies the native test or the suite/member.
4. A single file with `@test` is a native test package of one file. A single file with a `//@` directive header
   is corpus mode, exactly as today.
5. A file with both `@test` and a `//@` header is rejected by `tn test` (report line); the modes are not mixed.
6. A package with neither native tests nor declared tests keeps the corpus behavior for a directory input, and
   reports `0 tests` for an explicit native selection. The exact zero-test rule is O-04.
7. Path narrowing follows Phase 44 §21's path rule: the package root selects all; a module file selects its
   `@test` functions; a directory selects the native modules under it and the declared suites it contains. A
   path that owns no test reports `0 tests` or an error, never silently runs everything.
8. `tn test` with no input keeps Phase 44 §21's default: the package of the working directory when it contains
   native or declared tests, otherwise the corpus `tests` directory.
9. The manifest-less corpus input stays corpus mode. A `@test` file under that tree is a report error ("native
   test outside a package"), not a silent corpus failure and not a native run; multi-file native tests live in a
   package. Native fixtures for the compiler's own tests live in package fixtures under `crates/driver/tests/`,
   not under `tests/**`.

Dependency test discovery is a deliberate non-feature: a library's tests run when that library is the target.
This avoids a root test run failing due to a dependency's environment or intentionally failing tests, and
matches Cargo's package model rather than Zig's imported-file test discovery.

### 5.3 Native test binary and C link inputs

The native harness is a synthetic executable of the target package. It links the package's ordinary
dependencies and library surface. C link inputs are target-specific and have no automatic source on a synthetic
target, so the default rule must be explicit:

- If a package declares a `b.test` target/suite whose members carry the native tests, the suite's `link_c_*`
  and §20.5 link inputs apply to the harness. This preserves Phase 44 §21 item 2 ("configuration lives on the
  suite").
- If a package has no declared test target, the native harness uses the package's normal dependencies but no C
  link inputs. A package that needs C declares a test target.
- Alternative (not chosen): inherit the executable/library target's link inputs implicitly. This is rejected
  because it makes the test harness depend on an unrelated target's configuration.

This rule is O-05; it is the one interaction the first Specification must settle before a native test with C
code is implemented.

---

## 6. The native runner

### 6.1 One binary, one process per test

- `tn test` builds **one native test binary per package**. The binary contains every selected `@test` function
  and a generated dispatcher `main`.
- The parent runs the binary **once per test**, passing the test index/name through an implementation-defined
  transport (environment variable or argument). The Specification freezes the observable property (one process
  per test; a trap cannot affect another test), not the transport.
- The parent already has the manifest (display name, expectation, source span) from the compiler;
  it does not need to ask the child. The child only executes the selected test and returns.
- The child writes a **start marker** after global initialization and before the test call. If the process dies
  before the marker, the parent reports a harness error. This distinguishes a global-initializer failure from an
  `expect_abort` test.
- A normal return exits 0. A failed assertion/trap exits with the Phase 53 abort status; the parent classifies
  it against the manifest.
- The test binary is cached as a build artifact; a changed test list, test mode, target, or source invalidates
  it. **A test result is never cached.**

### 6.2 Process isolation

Process-per-test is mandatory, not a preference:

- Phase 53's abort policy cannot be caught in-process; a failed `assert` or a trap terminates the process.
- A test may install a global allocator, change the environment, use a global runtime, or leak; process
  isolation keeps those out of the next test.
- A timeout can kill one test without killing the suite.
- A segfault, access violation, stack overflow or abort in one test is contained.

This is the `nextest` model, and the closest Rust analogue to the required abort behavior. The implementation
does not run tests in threads of one process.

### 6.3 Build and run phases

- Build the native test binary once; build any declared file-test programs as Phase 44 §21 does today.
- Then run tests in parallel with `TN_TEST_JOBS` (a positive integer) or `min(available_parallelism, 16)` by
  default; `TN_TEST_JOBS=1` is the documented serial order.
- Each test gets a unique scratch directory (or a unique directory per job with a unique test name inside it);
  the parent sets the child's working directory and `TN_NATIVE_TEST_DIR` (`TN_TEST_SCRATCH` keeps its meaning: the scratch root of the compiler's own tests). The directory is removed after the
  test. This is the native analogue of `test_support::scratch::Scratch`; a test must not write to the package
  root by default.
- A test that needs the package root gets `TN_TEST_PACKAGE_ROOT` (or an equivalent read-only path), not the
  build's working directory assumption.
- The build phase is sequential where it shares `target/c/` and the nested TypedNative library build, following
  Phase 44 §21's measured reason. Native test compilation is one build, so the phase is small; a parallel build
  is a future optimization.
- Output is captured per process. On failure, the parent prints the test name, source span, captured stdout,
  stderr and the expectation. On success, only `ok <name>` (or nothing under a quiet mode). `--no-capture`
  streams output; in that mode the runner runs serially, as the Rust harness does.
- Results are reported in a stable order: native tests in module/source order, then declared file tests in
  §20.2 item 3 order; the summary is deterministic. A parallel run may print completion status, but the final
  failure list and summary are ordered.

### 6.4 CLI surface

The native runner adds:

| Flag | Effect |
|---|---|
| `--list` | print the selected tests (`name`, `Abort`/`Pass`, source location) and exit 0 |
| `--filter <text>` | substring filter on the display name |
| `--exact` | the filter matches the whole display name |
| `--skip <text>` | remove matching tests (repeatable) |
| `--test-jobs <n>` | parallel test processes; `TN_TEST_JOBS` is the environment fallback |
| `--test-timeout <duration>` | per-test hard timeout; `TN_TEST_TIMEOUT` fallback; a timeout is a failure |
| `--no-capture` | stream child stdout/stderr; serializes the run |
| `--no-run` | check/build the selected tests and exit without executing them |

Defaults and rules:

- **Fail-fast:** the default is to continue and report all failures, like the existing corpus/file runner's
  `N passed, M failed` summary. A future `--fail-fast` is additive; it is not part of v1.
- **Timeout:** the default is O-03 (proposed 60 seconds, configurable). A timeout is a failure, never an
  `Abort` pass. A timed-out process is killed; on Windows, killing the direct child is the v1 contract (a job
  object for descendants is a future improvement).
- **Capture:** stdout and stderr are captured; a failure shows both. `--no-capture` is for debugging and
  serializes.
- **No result cache:** a second run executes the tests again. Only the build is cached.
- **`--no-run`:** checks and builds; a compile failure is the command's failure. It is the test-mode `tn check`
  path; no separate `tn check --tests` is introduced in v1.
- **Report:** `ok <name>` / `FAIL <name>`; a failure line includes the source file/line and, for `Abort`, the
  expected vs observed message; the summary is `N passed, M failed`.
  Exit 0 when `M == 0`, 1 otherwise.
- **Zero tests:** O-04. A package with no native tests reports `0 tests`; a declared empty `b.test_suite`
  remains a failing suite under Phase 44 §21 (the declared-vs-automatic distinction).
- **JSON:** not in v1; the Phase 44 §21 report shape is the machine-readable contract by line pattern.

### 6.5 Native and file tests together

A package may have both. The native runner and the Phase 44 §21 file runner are two phases of one `tn test`:
native tests are built/run as above; file tests keep their sidecar comparison and suite report. The combined
summary counts all tests; a failure line names either the native display name or `suite/member`. The path
narrowing and `--filter` apply to native names; the existing suite/member selection applies to file tests.
`--no-run` applies to both (build/check only).

This is a Phase 44 §21 revision, not a change to Phase 00's directive contract.

---

## 7. The clock

### 7.1 Surface

Phase 51 owns `std.time`. The placeholder `Instant { ticks: u64 }` is replaced by a monotonic value. Proposed
surface:

```tn
export struct Instant {
    nanos: i64;          // monotonic; epoch is unspecified
}

export struct Duration {
    nanos: u64;          // non-negative
}

export extension InstantMethods for Instant {
    function now(): Instant;
    function elapsed(read self): Duration;
    function since(read self, earlier: Instant): Duration;
}

export extension DurationMethods for Duration {
    function zero(): Duration;
    function as_nanos(read self): u64;
    function as_micros(read self): u64;
    function as_millis(read self): u64;
    function as_secs(read self): u64;
    function saturating_add(read self, other: Duration): Duration;
    function saturating_sub(read self, other: Duration): Duration;
}
```

Rules:

- `Instant` is monotonic; it has no calendar meaning. `Duration` is unsigned nanoseconds; all arithmetic
  saturates at zero/`u64::MAX` rather than wrapping.
- `Instant.now()` is infallible at the language level. A provider failure (the OS call returns an error) is a
  Phase 53 abort with a `typednative: clock ...` message; it is not a `Result`.
- `since`/`elapsed` saturate at zero if the stored instant is later than `now` (it should not happen on a
  monotonic clock); they never produce a negative `Duration`.
- `Instant`/`Duration` are `Copyable` (scalar fields) and have no drop obligation. No `Equatable`/`Comparable`
  implementation is required in v1; ordering is available through the values or a future protocol addition
  (D-02). `print` of their fields is not a supported formatting surface; use `as_*`.
- Wall-clock/`SystemTime`, calendar fields, time zones, `sleep` and timer callbacks are out of scope (D-01).

### 7.2 Runtime provider

- Runtime symbol: `tn_clock_monotonic_ns(): i64` (or an equivalent signed nanosecond return).
- Windows: `QueryPerformanceCounter` with `QueryPerformanceFrequency` cached once; convert ticks to nanoseconds
  with integer arithmetic that does not overflow for the supported uptime.
- Linux/POSIX: `clock_gettime(CLOCK_MONOTONIC)`; combine `tv_sec` and `tv_nsec` into nanoseconds.
- Failure: the runtime aborts with a precise message; it never returns a fabricated zero that could make a
  benchmark silently meaningless.
- The runtime function is part of the C runtime text shared by the backends. The **LLVM backend is the gate**
  (ENG-5.3); the frozen C backend is not required to support the new test/clock surface, and any refusal is
  E9003, never E9000.
- The provider is a Phase 51 OS provider; the `std` layer may not acquire it implicitly on import. A test binary
  may initialize it in its runtime, but there is no import-time side effect in the language/library contract.

### 7.3 Effects and compile-time boundaries

- `Instant.now()` is **read-only** for the effect/parallel analysis. A call is permitted inside `parallel`; the
  clock has no shared mutation and no cancellation effect.
- The mechanism is O-06. The recommended implementation is a compiler-known provider by owning module path
  (`std.time`), like `core.ops.Drop`/`core.cmp.Equatable` recognition, not a new general `@pure` attribute. If
  the analyzer cannot see through the `extern(native)` call, the Specification must state the recognition rule;
  otherwise a clock call would be E4701 despite "it only reads".
- A `meta function` (or any compile-time evaluation) that calls `Instant.now` is **E4213**: the clock is a
  runtime observation, not a compile-time constant. If the provider is a builtin, the meta evaluator must reject
  it explicitly.
- `Instant.now` in a `build.tn` expression is not a language runtime call; the build evaluator has its own
  limits and should reject it under the existing non-folding rule (E4432), not silently fold.

### 7.4 Failure policy and tests

- The provider's failure is an abort, not a `Result`; `Instant.now()` has no error channel. This follows the
  Phase 53 policy and keeps benchmark code free of `try`.
- Test plan: `now2 >= now1` over repeated calls; `elapsed` non-negative; `Duration` conversion/rounding (floor)
  and saturation; `std.time` imports still compile with the placeholder replaced; `Instant.now` in `parallel`;
  `Instant.now` in `meta` is E4213; runtime C harness on Windows/Linux. No test asserts a precise duration or a
  wall-clock relation.

---

## 8. Benchmark primitives

### 8.1 `black_box`

Proposed compiler-known signature (the placement and declaration form are O-07):

```text
black_box<T>(value: T) -> T
```

Semantics: the returned value is the argument; the compiler must not assume the value's computation is dead,
must not constant-fold across the barrier, and must not remove the call's effect on the value. The exact
mechanism is implementation-defined (an LLVM inline-asm barrier, a volatile round trip, or an opaque call). The
frozen C backend may refuse it with E9003; the LLVM backend is the gate.

`black_box` is not test-only: benchmark code and production microbenchmarks may use it. It does not allocate and
does not change ownership; a by-value `T` is moved through it (the normal parameter rule).

Placement is O-07; `core.mem` is recommended because it is the existing allocation-free core helper module and
does not require a prelude name. If it is placed there, Phase 50 assigns the declaration/body form and the
compiler recognizes calls to it; the C backend must refuse with E9003 rather than emit a plain identity (which
would not preserve the barrier). A prelude builtin (no library declaration) is the alternative, but it reserves
a common name and shifts `DefId`s for a facility most programs never use.

### 8.2 `bench`

`bench` is a library helper, not a language builtin. It uses `Instant`, `black_box` and the allocation counters.
Proposed placement: `std.time` (the module already owns the clock and avoids a new `std.bench` module); the
signature is O-08.

Proposed shape:

```tn
export struct BenchResult {
    median_ns: u64;       // per iteration
    min_ns: u64;          // per iteration
    samples: u64;
    allocations_per_iter: u64;
}

export function bench<T>(
    name: string,
    iterations: u64,
    samples: u64,
    f: function() -> T,
): BenchResult;
```

Rules:

- Warm-up: at least one call, and `max(1, iterations / 10)` calls, before measurement; warm-up time is not
  reported. The closure must be non-escaping for the duration of `bench`; a closure that allocates an escaping
  environment is outside the measured promise.
- Each sample times a batch of `iterations` calls with `Instant.now`; per-iteration time is the batch duration
  divided by `iterations`. Sampling the clock once per batch avoids clock overhead dominating short calls.
- Report median and minimum of the per-iteration times. Standard deviation is deferred until `core.numeric`
  provides `sqrt`; median/min are the v1 acceptance values.
- `black_box` the closure's result (and any input the caller wants opaque) so the optimizer cannot remove the
  work. `bench` itself does not introduce an allocation in the measured region.
- Allocation count: snapshot `tn_alloc_count` before the measured samples (after warm-up) and after them; report
  the delta divided by `iterations` as `allocations_per_iter`. In GC mode this is allocation churn, not live
  memory; in no-GC mode it is the allocation count.
- Output: one line per benchmark:
  `name: median <ns> ns, min <ns> ns, samples <n>, allocs/iter <n>`.
  The return value is for programmatic tests; printing may be suppressed by a future option.
- `bench` is not a test. A `@test` may call it and assert that the result is non-negative, but must not assert a
  timing threshold. `@bench`/`tn bench` is deferred (D-03); no benchmark is run by `tn test` automatically.
- `bench` must not be called inside a `parallel` region in v1; it measures the calling thread. Parallel
  benchmarking is out of scope.

### 8.3 Statistical boundaries

- The clock has finite resolution; `bench` reports integer nanoseconds and does not claim resolution below the
  provider's.
- A single sample is not a benchmark; the default sample count should be at least 5 (the exact default is part
  of O-08).
- No auto-calibration/time budget in v1: the caller chooses `iterations` and `samples`, so results are
  reproducible on the same host. A time-budget mode is deferred.
- No comparison to a previous run, no outlier rejection beyond median/min, no regression gate. This is a
  measurement primitive, not a CI performance gate.

---

## 9. Allocation counters and leak checking

### 9.1 Counters

- The runtime exposes monotonic `u64` counters `tn_alloc_count` and `tn_free_count` for the default/system
  allocation path. They count calls, not bytes; a future byte counter is additive.
- **Opt-in, never on the hot path of a normal build.** The counter code is a runtime variant (`TN_ALLOC_COUNTERS`)
  that the compiler selects only when the compilation is in test mode or uses `std.time.bench` or
  `core.testing.assert_no_leak`. A normal build contains no counter code: the allocation entry points are
  byte-identical to today's (asserted by a symbol and IR test), so the allocator the ECS benchmark exercises pays
  nothing. In the opt-in variant relaxed atomic increments are acceptable.
- In `TN_NO_GC`, `tn_dealloc` really frees, so `alloc - free` is the live block count for the default path.
- In the collecting runtime, `tn_dealloc` is a no-op (Phase 18 §13); the allocation counter still counts churn,
  but the free counter does not pair. `bench` reports allocations, not leaks; `assert_no_leak` is not available.
- The counters are runtime internals. `std.time.bench` and `core.testing` may wrap them; no raw public API is
  required. `with_allocator` allocations are not counted unless that allocator is instrumented; the default
  allocator is the scope.

### 9.2 `assert_no_leak`

Intended surface:

```tn
assert_no_leak(function(): void {
    // allocations that must be released before the closure returns
});
```

Rules:

- It is a `core.testing` function (usable in any function). It snapshots the counters, runs the closure, drops the closure's locals, then
  compares `alloc == free` for the default allocator; a mismatch prints the counts and aborts. It does not run
  a collection and does not inspect GC blocks.
- It is explicit, not default-on for every test. A future `@test(leak_check)`/default policy is deferred; Zig's
  testing allocator is the model, but TypedNative's counter is global and the opt-in is safer.
- It is available only when the package is compiled in no-GC mode (`semantics.no_gc`). In the collecting mode it
  is rejected with a diagnostic (the code is O-09), never a silent pass. A test that intentionally leaks in
  no-GC mode needs an explicit opt-out; the exact spelling is deferred.
- A closure that aborts never reaches the comparison; an `expect_abort` test that uses `assert_no_leak` is a
  contradiction and should be rejected or documented. The first Specification must state it.
- Allocation-site reporting (Zig's leak stack) is not in v1; the counters report the number of live
  allocations. A debug allocation-site record is a future feature.

### 9.3 Dependency and sequencing

`assert_no_leak` is **BLOCKED** on Phase 18 rev 9 / Phase 20 rev 7 being implemented (the `TN_NO_GC` runtime and
the no-GC mode), and on the counters landing. The clock, native tests, assertions and `bench` do not depend on
no-GC and can land first. This draft does not select `assert_no_leak` as a reason to start the no-GC
implementation; it records the dependency and the observable rule so the other work can meet it.

---

## 10. Diagnostics (proposed)

| Code | Condition | Stage | Notes |
|---|---|---|---|
| **E3208** | `@test` on a non-function, a method/`extern`/`export`/`async`/`meta`/generic/parameterized test, a non-`void` result, a wrong `name` argument, a duplicate display name, an empty name, or a test in an item block | attribute/check | Existing Phase 32 range; E3207 is `@global_allocator` |
| **E3209** | `expect_abort` outside an `@test` body, not the first top-level statement, repeated, in a helper/closure/conditional, or with a non-literal or empty message | check | **Proposed code**; must be assigned in Phase 32; do not reuse E3208 silently |
| (E0313) | not used by `assert_eq` | - | `assert_eq` degrades for a non-stringable operand (§4.5); E0313 stays the `print` rule |
| **E0301** | `assert` condition not `bool`; `assert_eq` operands do not unify or `T` is not `Equatable` | check | Ordinary type/protocol rules |
| **E4213** | `Instant.now` (or another runtime clock operation) in a `meta` body or const evaluation | meta/check | Existing compile-time boundary |
| **E200?** | `assert_no_leak` in collecting mode / no-GC support missing | check | Code to be assigned with Phase 20; never a silent pass |
| **E9003** | New builtin (`assert_eq`/`black_box`/clock) not representable in the frozen C backend | codegen | Backend invariant; LLVM is the gate, C is not promised |
| no code | Native test failure, expectation mismatch, timeout, output mismatch | runner report | Phase 44 §21's rule: the report is not the diagnostic stream; no `error[E...]` for a test failure |

The `@test` attribute must join `KNOWN_ATTRIBUTE_NAMES` (Phase 32) so `W3201` suggests it for a one-edit typo;
it is compiler-known and validated, not library-preserved. A `@test` with an unknown argument is E3208, not
W3201.

---

## 11. Interaction review

| Phase / surface | Interaction | Retained / changed |
|---|---|---|
| Phase 00 directives | Corpus `.tn` files and `.expected` sidecars | Retained; a file with `@test` is native and cannot also carry a `//@` header |
| Phase 03 type system | `assert`/`assert_eq` from `core.testing`; `Equatable`; E0301 | Adds compiler-known functions; no new operator/protocol; usable in any function |
| Phase 07/08 backends | `print`/textual form; `Rvalue::Print`; new builtins | Reuses formatting; C backend frozen (E9003 for a new builtin it cannot represent) |
| Phase 18/20 GC/no-GC | counters; `assert_no_leak`; `TN_NO_GC` | Depends on the specified no-GC work; counters are additive |
| Phase 32 attributes | `@test`, `name`, E3208/E3209, known-attribute list | New attribute; existing `@global_allocator`/`@repr` rules unchanged |
| Phase 44 §21 runner | native tests, one binary/process, flags, timeout, `--no-run`; file tests | Additive to package mode; file tests and `.expected` unchanged |
| Phase 47 parallel/effects | clock read-only in `parallel`; `bench` not parallel | Clock call must be recognized as read-only; no new effect kind |
| Phase 50 core library | no `Display`/`Debug`; `Equatable` explicit; `core.mem` | Retained; `black_box` in `core.mem` (proposed) |
| Phase 51 std/OS | `std.time`, `Instant`/`Duration`, clock provider; `bench` (proposed) | New provider section; wall clock deferred |
| Phase 53 abort policy | test failures, `expect_abort`, timeout, process isolation | Retained; this is why process-per-test is mandatory |
| Phase 42/55 structural | `@test` inside item blocks/structural loops | Rejected (E3208/E5507) in v1; generated tests are not specified |

### 11.1 Test plan

**Compiler-checked fixtures (normal check, corpus directives):**

- `@test` on a method, `extern`, `export`, `async`, `meta`, generic/parameterized function, non-`void` result,
  wrong `name` argument, duplicate display name, empty name, and an item block: one compile-fail fixture each,
  asserting **E3208**.
- `expect_abort` outside an `@test` body, not first, repeated, or inside a helper: one compile-fail each,
  asserting E3209 (proposed). `assert`/`assert_eq` in a module-level helper is the accepted control.
- `assert` with a non-`bool` and `assert_eq` with non-`Equatable`/unifiable operands: E0301.
- `assert_eq` on an `Equatable` enum/struct without a textual form compiles; its failure prints type and location
  (no E0313). An `assert` failure writes `typednative: assertion failed ...` to stderr and
  `expect_abort("assertion failed")` matches it.
- The `@test` attribute is in `KNOWN_ATTRIBUTE_NAMES`: a one-edit typo (`@tset`) is **W3201** pointing at
  `@test`; `@test` itself is not W3201 and an unknown argument is E3208.
- Native test files are not placed under `tests/**/*.tn`; the corpus runner stays directive-only. Native
  package fixtures live under `crates/driver/tests/` and use `test_support::scratch::Scratch`, with a unique
  name per test process.

**Native runner fixtures (Rust integration tests, package fixtures):**

- One passing test, one failing `assert`, one `assert_eq` failure with values and source location, one
  `expect_abort` matching, one `expect_abort` with the wrong message, one `expect_abort` that returns normally,
  one `Pass` test that aborts, and one timeout; the report and exit code are asserted.
- A child that dies in a global initializer never satisfies `expect_abort`; it is a harness error (the start
  marker test).
- `--list`, `--filter`, `--exact`, `--skip`, path narrowing, `TN_TEST_JOBS=1` order, parallel jobs, and a
  `--no-run` build/check. `--no-run` catches a broken `@test` body while `tn build` ignores it.
- Test names: default `module::function`, explicit spaces/Unicode, duplicate error; the function symbols remain
  private.
- Scratch: each test gets a writable unique directory; a test that writes a file does not see another test's
  file; the directory is removed afterwards. The package root is available read-only through the documented
  environment variable.
- A package with both native and file tests: native first, then the suite; the summary counts both; a file-test
  failure still names its suite/member.
- A dependency with `@test` is not run by the root package; a package with no native tests reports `0 tests`
  (the O-04 policy) and a declared empty suite still fails.
- C link inputs: a `b.test` target with `link_c_static` and a native test calling the C helper runs; removing the
  helper is **E4904**. This is the O-05 fixture.
- Result cache: two consecutive runs both execute the test (the test appends to a shared file or observes an
  environment/clock change); only the build is a cache hit.
- A failing `assert_eq` in a no-GC test does not allocate through the collector; the failure formatting follows
  the existing `print` path.

**Clock:**

- `tests/time/instant_monotonic.tn` (+`.expected`): repeated `now`, non-decreasing, `elapsed`/`since`
  non-negative; prints booleans and `Duration` conversions that are stable.
- `std.time` imports still compile after the placeholder `ticks` field is replaced (the two existing import-only
  fixtures).
- A `parallel` fixture calls `Instant.now` inside a parallel region; no E4701 (the O-06 fixture).
- A `meta` fixture calls `Instant.now`; **E4213**.
- `crates/runtime-c/tests/clock.rs`: Windows QPC and, where available, Linux `clock_gettime`; non-decreasing,
  no negative; the failure path is not forceable, so it is recorded rather than faked.
- No fixture asserts a precise duration, a wall-clock epoch or a calendar value.

**`black_box` and `bench`:**

- `black_box(x)` returns `x` for scalar, string and aggregate values; a codegen/IR test asserts the barrier is
  emitted for LLVM; the frozen C backend's E9003 is pinned if it refuses.
- A benchmark smoke package calls `bench` on a trivial loop; a Rust test parses the output line (name, median,
  min, samples, allocs/iter) and asserts non-negative values; it does not assert a timing threshold.
- A `bench` closure that returns an aggregate/string is black-boxed; no optimizer elimination is proven by a
  flaky timing test, only by the IR barrier.
- `bench` inside `parallel` is not supported and is documented; if the effect checker rejects it, the rejection is
  the ordinary E4701, not a new code. `@bench`/`tn bench` is absent (unknown name/flag).
- Allocations/iteration is non-zero for an allocating closure and zero for a pure scalar loop on the default
  allocator, in a stable no-GC run; in GC mode it is churn, documented.

**Leak (blocked):**

- `crates/runtime-c/tests/alloc_counters.rs`: counters increment/decrement on `tn_alloc`/`tn_dealloc` in
  `TN_NO_GC`; the collecting runtime reports churn; a normal build (no `TN_ALLOC_COUNTERS`) has no counter code.
- A no-GC package with a clean `assert_no_leak` passes; a leaky closure fails with the live counts; a collecting
  package is rejected with the assigned diagnostic; a closure that aborts is a documented contradiction.
- These fixtures land only after the no-GC runtime/mode; until then the runner test suite excludes the leak
  surface and records the dependency.

**Gates:** `tn test tests` remains the corpus gate; `cargo nextest run --workspace` remains the compiler gate; a
Rust test shelling out to `tn test` passes `TN_TEST_JOBS=1`; new native fixtures are packages, not corpus files.

---

## 12. Open decisions, deferrals and their owners

| ID | Item | Class | Owner | Closure criterion |
|---|---|---|---|---|
| O-01 | Assign E3209 (a misplaced `expect_abort`) vs reuse E3208 | CLOSED (E3209, Phase 32 rev 11) | Phase 32 | A phase revision names one code and its message; the E3208 table and diagnostics index agree |
| O-02 | `assert_eq` non-stringable operand | CLOSED | Phase 03/50 | Decided 2026-11-20: it degrades (type and location in the failure output); no diagnostic |
| O-03 | Timeout default (proposed 60 s) and whether it is per test or per suite | OPEN (OPEN-44-T2) | Phase 44 §21 | A measured suite justifies the default; the note records it |
| O-04 | (OPEN-44-T3) Zero native tests: `0 tests` exit 0 for an implicit selection, failure for an explicit one (a file or directory named on the command line that owns no `@test`) (proposed) | OPEN | Phase 44 §21 | A gate policy decision; a declared empty suite remains a failure |
| O-05 | (OPEN-44-T4) Native tests with C link inputs: `b.test` carrier (proposed) vs inherited target inputs | OPEN | Phase 44 §21 | The first C-using native test fixture decides; `link_c_*` placement remains on a suite |
| O-06 | Clock effect recognition: compiler-known `std.time` provider (proposed) vs a new purity annotation | CLOSED (module-path recognition, Phase 51 rev 19) | Phase 47/51 | A `parallel` fixture with `Instant.now` passes without E4701; no unsound general pure-FFI escape |
| O-07 | `black_box` placement: `core.mem` (proposed) vs prelude | CLOSED (`core.mem`, Phase 50 rev 109) | Phase 50 | A module path is selected; prelude cost is measured before reserving a name |
| O-08 | (OPEN-51-T1) `bench` signature/defaults: four args with explicit samples (proposed) vs three args with a fixed sample count; placement `std.time` (proposed) vs `std.bench` | OPEN | Phase 51/50 | One signature is fixed; a smoke test parses the output; no statistical harness |
| O-09 | `assert_no_leak` in collecting mode: diagnostic code and message; closure-abort interaction | CLOSED (E2006; an aborting closure skips the comparison, Phase 20 rev 10); implementation waits for the counters | Phase 20 + Phase 18 | The no-GC mode is implemented; the error is specified; a no-GC leak fixture passes/fails correctly |
| O-10 | Test helper gating | CLOSED (not needed) | Phase 44/32 | Helpers may assert (§4.4); a `cfg(test)`-style module remains D-04 |
| O-11 | C backend behavior for the new builtins/clock | DEFERRED | Backend policy | ENG-5.3 remains: LLVM gate; C may refuse with E9003; no requirement to implement |
| O-12 | Status classification for phases that gain specified-not-implemented rules (32, 44, 18, 50) | OPEN | Phase owners + status checker | Banner, README row, roadmap row and status file agree; `check_status.py` passes; do not use "Done" for an unimplemented new rule without an explicit out-of-scope record |
| D-01 | Wall clock/`SystemTime` | DEFERRED | Phase 51 | A request for timestamps/dates; separate provider and failure policy |
| D-02 | `Instant`/`Duration` `Equatable`/`Comparable`/formatting | DEFERRED | Phase 50/51 | A consumer needs ordering or display; not required by `bench` |
| D-03 | `@bench`/`tn bench`, statistical harness, comparison/regression | DEFERRED | Phase 44/51 | A real benchmark suite needs it; primitives land first |
| D-04 | Test-only modules/packages (`cfg(test)` analogue), dev-dependencies | DEFERRED | Phase 43/44 | A test needs a module-level helper with test-only dependencies |
| D-05 | `--json` runner output and `tn test --workspace` | DEFERRED | Phase 44 | A machine consumer or multi-package gate requires them |
| D-06 | Allocation-site leak reporting, stack traces | DEFERRED | Phase 18/20 | A leak diagnosis needs the site; counters suffice for v1 |
| D-07 | `bench` time-budget/auto-calibration, stddev | DEFERRED | Phase 51 | `core.numeric` has `sqrt`; a stable benchmark need appears |
| D-08 | Tests in dependencies run implicitly | DEFERRED (rejected) | Phase 44 | No trigger; package-local discovery is the model |
| D-09 | Mixed native/corpus file | CLOSED (rejected) | Phase 44/00 | A file is either native or corpus; a mixed file is a report error |
| D-10 | `@test(ignore = "reason")`, `--include-ignored`, skipped-test reporting | DEFERRED | Phase 32/44 | A slow, flaky or platform-specific test needs it; the attribute spelling, report line and summary count are specified then |

---

## 13. Proposed Specification delta

**Applied 2026-11-20** (CHANGELOG entry "Testing, timing and benchmarking"; phase revisions 32 rev 11, 44 rev 31, 51 rev 19,
03 rev 36, 50 rev 109, 18 rev 10, 20 rev 10; Phase 07/08 got no revision: the lowering rules live in Phase 03 §5.13 and
Phase 50 §4.1.1). The table is the plan as drafted; the revisions are the record. Phases 18, 32, 44 and 50 moved to **Partial**.

| Document | Next revision | Proposed content | Status impact |
|---|---|---|---|
| `docs/plans/CHANGELOG.md` | new entry | "Testing, timing and benchmarking" — `@test`/`expect_abort`, assertions in `core.testing`, native runner, `std.time`/`Instant`/`Duration`, `black_box`/`bench`, allocation counters/`assert_no_leak`; references this design and the owner decisions | none (record only) |
| Phase 32 | rev 11 | `@test` is a compiler-known function attribute; `name`; E3208; E3209 (or the owner's choice); known-attribute list; `expect_abort` placement rule | **Proposed Partial** until the attribute is implemented; if the owner keeps Done for the old attribute scope, the status file records the new rule as an out-of-scope increment (O-12); README/roadmap/status follow either choice |
| Phase 51 | rev 19 | new `std.time` provider section: `Instant`, `Duration`, `Instant.now`, runtime `tn_clock_monotonic_ns`, monotonic/failure/parallel/meta rules; `bench` (if O-08 places it there) | Partial remains; the clock is a new provider increment |
| Phase 44 | rev 30 | §21 native tests: package-local discovery, test mode, one binary/process, flags, timeout, `--no-run`, combined native+file report; C link inputs per O-05 | **Proposed Partial** until native tests and the runner flags are implemented; the file-test contract is unchanged; status file and note updated (O-12) |
| Phase 03 | rev 36 | `assert`/`assert_eq` as `core.testing` functions, E0301, degraded output for a non-stringable operand; no `Display`/`Debug` | Partial remains; the builtins are a language-surface increment |
| Phase 07/08 | next revision (if the owner assigns lowering there) | `assert_eq` uses the existing `Print` lowering; `black_box` barrier; C backend refusal E9003 | No backend rule beyond LLVM-only gate |
| Phase 50 | rev 109 | `core.mem.black_box` and `core.testing` declarations/contract; bench library placement if not Phase 51; no formatting protocol | Done (with deferrals) remains only if `black_box` is a Phase 03/07 builtin; if Phase 50 adds a library declaration, **Partial** until it lands (O-12); formatting P50-08-R6 is retained |
| Phase 18 / 20 | next revisions | `tn_alloc_count`/`tn_free_count`; `assert_no_leak` contract and GC rejection; no-GC dependency | Phase 20 remains Partial; Phase 18 status is per O-12 (Done with an explicit out-of-scope record, or Partial while the counters/no-GC land); no-GC is already specified-not-implemented |
| `docs/plans/README.md`, `docs/IMPLEMENTATION_PLAN.md`, `docs/status/*` | same change set | status/revision rows and the new test/clock/bench work | synchronized; `python scripts/check_status.py` must agree |

### 13.1 Proposed CHANGELOG skeleton (not applied)

```text
## 2026-11-20 - Testing, timing and benchmarking (Phases 32 rev 11, 51 rev 19, 44 rev 30, 03 rev 36, 50 rev 109,
18/20 next) - specified, not implemented

Native tests: `@test(name = "...")` on a free function, body-level `expect_abort("...")` as the first top-level
statement, an assertion surface in `core.testing` (`assert`, `assert_eq`, `assert_no_leak`), and a process-per-test runner
(one binary per package, one process per test, timeout, capture, list/filter/jobs). `assert_eq` is a builtin over
`Equatable` and the Phase 07 textual form; a non-stringable operand prints type and location. A misplaced `expect_abort`
is E3209 (proposed). Counters exist only in test/bench builds. Clock: `std.time.Instant`/`Duration`, `Instant.now` over the new
`tn_clock_monotonic_ns` provider (QPC/clock_gettime), read-only in `parallel`, E4213 in `meta`; wall clock
deferred. Bench: `core.mem.black_box`, `std.time.bench` over `Instant`, `black_box` and allocation counters;
`@bench` deferred. Allocation counters and `assert_no_leak` are specified but blocked on the no-GC runtime/mode
(Phase 18 rev 9 / Phase 20 rev 7). No code changed.
```

### 13.2 Implementation order

1. CHANGELOG and the Specification revisions; README/IMPLEMENTATION_PLAN/status; `check_status.py`.
2. Runtime clock + `std.time` + `Instant`/`Duration` tests (independent of no-GC).
3. `@test` attribute/checker/test-mode, `assert`/`assert_eq`/`expect_abort`, synthetic main, native runner,
   runner integration tests (independent of no-GC).
4. `black_box` + `bench` + allocation counters + smoke tests.
5. `assert_no_leak` after no-GC is implemented; this is the only blocked slice.

---

## 14. Readiness

**PARTIALLY READY.**

- **Ready for a Specification revision:** the test declaration, name and expectation rules (§4.1–§4.3); the
  assertions (§4.4–§4.5); the clock surface, provider, failure and meta rule (§7); the
  `black_box` contract (§8.1); the runner architecture and report contract (§6.1–§6.3, §6.5).
- **Ready with an OPEN detail:** the runner flags and timeout default (§6.4; O-03); native C link inputs (O-05);
  `bench` signature/placement (O-08); the E3209 assignment (O-01); clock effect
  recognition (O-06).
- **Blocked:** `assert_no_leak` (O-09) until the no-GC mode and counters exist; `@bench` and statistical
  benchmarking (D-03); wall clock (D-01); test-only modules/dev-dependencies (D-04).

The first normative revision can proceed with the ready/partially-ready sections. It must not write normative
rules for the blocked sections; it records them as deferred or blocked with the criteria above.

---

## 15. Provenance of the decisions

- Owner discussion, 2026-11-20: the clock (`std.time`, monotonic, no wall clock), native tests, process-per-test,
  the assertion surface, `expect_abort` inside the body with `@test(name=...)`, the `Pass | Abort` enum, and
  `assert_eq` as a builtin limited to the current textual form.
- Owner review, 2026-11-20: assertions usable in any function (revising the test-only rule), `assert_eq` degrading for
  non-stringable operands (revising the E0313 rule), opt-in allocation counters, assertion failures on stderr,
  assertion names in `core.testing`.
- Rust Reference, *Testing attributes*; rustc book, *Tests* (the synthesized `main`, `#[should_panic(expected)]`,
  `#[ignore]`, the unwind requirement for a shared process, the abort/process-per-test consequence); Cargo book,
  *Cargo Targets* (unit vs integration tests, dev-dependencies).
- Zig Language Reference, *Zig Test* (`test` declarations, the default runner, error-returning failure, skip,
  `std.testing.allocator` leak reporting, `--test-filter`, doctests).
- `cargo-nextest` design documents: process-per-test, output capture, timeouts, retries, the process boundary
  rationale.
- Repository measurements/constraints: Phase 44 §21's runner and scratch/jobs decisions; Phase 53 §2.9's abort
  status; Phase 07 §4.8's textual-form predicate; Phase 50's no-`Display` deferral and explicit `Equatable`;
  Phase 18 rev 9 / Phase 20 rev 7's no-GC mode; the current `std.time` placeholder and the absence of `@test`.
