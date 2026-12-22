# Crate review — `test-support`

## 1. Scope and metrics

| File | Lines | Role |
|---|---:|---|
| `crates/test-support/src/lib.rs` | 7 | Crate doc naming the two consumer harnesses; `pub mod directives` |
| `crates/test-support/src/directives.rs` | 156 | `Directives` struct + `parse_directives`, 7 unit tests |
| **src total** | **163** | Matches the stated ~0.2k. |

**PROJECT_STRUCTURE.md accuracy:** the tooling row (`docs/PROJECT_STRUCTURE.md:68`) says the crate owns "`.tn` directive parsing (`Directives`, `parse_directives`) shared by both harnesses". Accurate. Two small omissions: the row does not mention the directive vocabulary the parser actually implements (`run-env:`, `check-only:`), nor that `driver`'s `test_runner` and `driver/tests/ui.rs` are the two harnesses (that is stated in the crate's own doc, `lib.rs:4-6`, and in the table's `driver` row). No inaccuracy found in the table.

## 2. Responsibility and API surface

**Owns:** the `.tn` directive language, as the single parser shared by both harnesses. This is the ENG-2.4 (reuse the canonical implementation) win that motivated extracting the crate: the module doc (`directives.rs:15-26`) states it is a verbatim merge of the two historical parsers and records exactly what each side's behaviour was, so the merge is auditable rather than accidental.

**Consumers:**
- `crates/driver/src/test_runner.rs:19,48` — the in-process `tn test` runner: reads `mode`, `compile_flags`, `expect_stdout` (warned as ignored), `expected_codes`.
- `crates/driver/tests/ui.rs:27,57` — the UI integration harness, which shells out to the `tn` binary: reads `mode`, `compile_flags`, `expect_stdout`, `expected_codes`.
- `crates/driver/tests/codegen.rs:11222` — the codegen sidecar oracle: reads `mode`, `check_only`, `compile_flags`, `run_env`.

**Key public surface:** `Directives { mode, compile_flags, expect_stdout, run_env, check_only, expected_codes }` (`directives.rs:35-54`) and `parse_directives(src) -> Directives` (`directives.rs:57-91`). The parse is total and infallible — a missing mode leaves `mode` empty and both harnesses report their own "missing `//@ …`" error (`test_runner.rs:49-51`, `ui.rs:58-60`), which is why the parser never needs to return a `Result`.

## 3. Architecture and design assessment

**Directive coverage versus consumption.** I enumerated the directive tokens actually used in the 966 `.tn` files under `tests/`: `run-pass` (491), `ERROR` (477, as the `//~` second token), `compile-fail` (475), `compile-flags` (52), `check-only` (42), `expect-stdout` (9), `run-env` (1), and `runtime-fail` (0). Every one of those tokens is implemented by the parser except `runtime-fail`, which *is* implemented (`directives.rs:66`) and mapped by both harnesses (`test_runner.rs:55`, `ui.rs:64`) but has no fixture in the corpus — dead-but-wired. Coverage is therefore complete for the corpus: the parser recognizes everything used, and nothing used is unrecognized.

The consumption split is deliberate and documented: `expect-stdout` and `run-env` are only meaningful to the harnesses that actually build and execute a binary (`ui.rs`, `codegen.rs`), and `test_runner` explicitly warns instead of silently ignoring `expect-stdout` (`test_runner.rs:58-66`) — a direct improvement over the historical silent drop, and the correct engineering call (ENG-2.8). `check_only` exists so a `run-pass` fixture that cannot carry an output oracle can say why (`directives.rs:48-51`), and `codegen.rs:11223-11227` implements exactly that "pending" classification.

**Parse mechanics.** The scan is line-oriented with `trim_start`, so a directive is recognized after any leading whitespace and on a line with code before it (`let x = 1; //@ compile-fail`). `compile_flags` splits on whitespace, so both `--flag value` and `--flag=value` forms flow through as separate tokens and each harness re-assembles value-taking flags itself (`test_runner.rs:103-116`, `ui.rs:71-73` passes them straight to the CLI). `run_env` uses `split_once('=')`, so a value containing `=` is preserved.

## 4. Findings

`[P3]` **The parser scans raw lines, so a directive inside a string literal or a block comment is honoured as a real directive** — `crates/test-support/src/directives.rs:59-61` and `crates/test-support/src/directives.rs:84`. `parse_directives` never tokenizes the source; it checks `trimmed.strip_prefix("//@")` and `strip_prefix("//~")` per line. A compile-fail fixture that demonstrates string handling by containing `let s = "//@ run-pass";` would set `mode = "run-pass"` and the test would silently flip to expecting success. The same applies to a `//~ ERROR E0301` line written inside a `/* … */` block. The 966-file corpus currently contains no such fixture (verified by the token scan), so this is a latent trap rather than a live defect, but it is the kind of trap that a future fixture author hits silently. Fix: at minimum skip lines inside an unterminated `/* */` block while scanning; full correctness would require the lexer, which would break the crate's dependency-free-from-`parser` position (a test-support crate depending on `lexer` is acceptable and available).

`[P3]` **`mode` is a single `String` with last-wins semantics and no conflict detection, so a fixture declaring two modes silently becomes the last one** — `crates/test-support/src/directives.rs:38,64-66`. Each arm does `d.mode = "…".to_string()`, so `//@ run-pass` followed by `//@ compile-fail` yields `compile-fail` with no diagnostic. For a test harness this is the worst direction of ambiguity: a fixture that was *intended* to be checked-only (or vice versa) is silently reclassified, and the failure surfaces later as a confusing "expected success, got error" rather than as a malformed fixture. The harnesses only reject a mode in the `other =>` arm (`test_runner.rs:56`, `ui.rs:65`), which cannot fire because the parser whitelists the three spellings. Fix: either reject a second conflicting `mode` (a `Vec<String>` + a check at the call site) or make the ambiguity visible by recording the count.

`[P3]` **Only the two-token `//~ LEVEL CODE` form is recognized; the code-only `//~ E1234` form is silently dropped** — `crates/test-support/src/directives.rs:85-87` (`rest.split_whitespace().nth(1)`). A line with a single token yields `None`, so `//~ E0301` contributes nothing to `expected_codes` and the harness never asserts that code. This is a silent false-negative direction: a fixture author writes what looks like an expectation, the harness ignores it, and the test passes without ever checking the diagnostic. Verified against the corpus: 0 of the 477 `//~` lines use the one-token form, so nothing is currently affected. Fix: accept the code as the *last* whitespace-separated token when a `LEVEL` token is absent, or treat a lone `E####`/`W####` token as a code.

`[P3]` **`run-env` entries without `=` are silently dropped** — `crates/test-support/src/directives.rs:73-76` (`if let Some((key, value)) = text.trim().split_once('=')`). `//@ run-env: TN_GC_THRESHOLD` contributes no environment entry and no diagnostic, so the fixture author's intent (setting a threshold) is lost and the test proceeds against the default. Fix: record a parse failure (or a `Vec<(String, Option<String>)>`) so the harness can report a malformed directive; at minimum document the requirement in the module doc.

## 5. Spec conformance

The crate is tooling, not language semantics; no `docs/plans/` phase governs it. The applicable contract is the one the crate documents about itself (`directives.rs:15-31`) plus the two harnesses' expectations.

| Source | Verdict |
|---|---|
| `docs/PROJECT_STRUCTURE.md:68` — owns `Directives`/`parse_directives` shared by both harnesses | Conformant; the crate is the only directive parser (no duplicate in `test_runner.rs` or `ui.rs`). |
| `directives.rs:15-26` — "verbatim merge of the two historical parsers", every mapped compile flag preserved, `expect-stdout` captured, malformed `//~` ignored | Conformant. The documented "malformed `//~` lines without a code are ignored" matches `nth(1)` returning `None`, though that also swallows the code-only form (see §4). |
| `docs/ENGINEERING.md` ENG-4.3 (tests must not mirror the implementation) | Met: the tests assert parsed values, not internal mechanics. |
| `docs/ENGINEERING.md` ENG-1.5 (validate rejection of invalid inputs) | Partially met: unknown `//@` directives are ignored *by design* and documented (`directives.rs:28-31`), but conflicting modes, code-only `//~` lines, and `=`-less `run-env` entries are dropped with no signal (see §4). |

## 6. Test coverage

**Unit tests in the crate:** 7 (`directives.rs:97-166`) — the three modes; missing mode leaves `mode` empty; `compile_flags` including an unknown pass-through flag; `expected_codes` in order; malformed `//~` lines (`//~` alone and `//~ ERROR` with no code) ignored; `expect-stdout` last-wins; unknown `//@` ignored; and `run-env`/`check-only`. These cover the happy path and the two documented "ignored" rules.

**Harness-level tests:** `crates/driver/tests/ui.rs:151-189` re-tests the parser from the consumer side (mode, `expected_codes`, `compile_flags`, unknown directive, missing mode) — a deliberate belt-and-braces duplication that is reasonable for the contract the harness depends on.

**What has no test:**
- Conflicting modes (`//@ run-pass` + `//@ compile-fail`) — the behaviour is unspecified and untested.
- A directive inside a string literal or block comment.
- The code-only `//~ E1234` form.
- A `run-env` entry without `=`.
- A directive on a line with code before it (`let x = 1; //@ compile-fail`), even though `trim_start` supports it.
- `check_only` / `run_env` combined, or `check_only` on a `compile-fail` fixture (the semantic is documented as specific to `run-pass`, `directives.rs:48-51`).

## 7. Risks and technical debt

1. **Conflicting modes silently resolve (P3, §4).** No owner. Trigger: a fixture edited by appending a directive rather than replacing one — a common edit pattern.
2. **String/comment-embedded directives (P3, §4).** No owner. Trigger: a compile-fail fixture that demonstrates string or comment syntax and contains directive-shaped text.
3. **Code-only `//~` and `=`-less `run-env` silently dropped (P3, §4).** No owner; both are false-negative directions that make a test look stricter than it is.
4. **`runtime-fail` is wired but unused (0 fixtures).** Not a defect, but the mapping in `ui.rs:110-117` ("No backend yet; treat as compile-only for now") is a comment that will be stale the moment a `runtime-fail` fixture lands — worth a follow-up when the first one is added.

## 8. Recommendations

1. Reject a second conflicting `//@ <mode>` (or surface the count) so a fixture cannot silently change classification.
2. Skip `/* … */` block comments while scanning, and consider depending on `lexer` to be fully correct about string literals.
3. Accept a lone `//~ E####` as an expected code, or fail the parse loudly; the current silent drop is the false-negative direction.
4. Report a malformed `run-env:` entry (no `=`) instead of dropping it.
5. Add tests for the four uncovered cases above so the directive contract is pinned rather than assumed.
