# Surface measurements R1, R2, S10

> **Status:** measurement record, 2026-10-24. Read-only; no compiler or specification change.
> **Feeds:** `SURFACE_DECISIONS.md` S09, S10 and S11 (section 5 of that file).
> **Compiler:** `target\debug\tn.exe` built from `b0c78924` (working tree after that commit; no code changed for these measurements).

## Counting rules

- R1 and S10 count code only: `//` and `/* */` comments and string-literal contents are removed before a word-boundary match. Counts are regex-based, not parser-based. Raw counts (including comments) are higher and are not used for the decisions.
- The test set is `tests/**/*.tn`: 1,456 files, 30,422 lines.
- The embedded standard library is the 5,363 TypedNative lines inside the `pub const` literals of `crates/resolve/src/stdlib.rs`.
- The R2 probes are tracked under `docs/ledger/probes/` (ids `A22-09`, `A02-09`, `A03-15`, `A03-16`, `A03-17`, `A12-08`). The counting scripts used for R1 and S10 are not tracked.

## 1. R1: keyword and attribute counts (feeds S09, S11)

| Form | Code uses | Files | Raw grep (with comments) |
|---|---:|---:|---:|
| `managed` | 15 | 13 | 46 |
| `region {}` (block) | 8 | 8 | 97 (`region` also appears in prose) |
| `stack` | 0 | 0 | 6 (not a keyword) |
| `let local` | 6 | 5 | 7 |
| `let reduce ... with` | 19 | 9 | 22 |
| `trusted` | 85 | 60 | 110 |

Storage forms by test directory:

| Directory | Files | Files with a storage form |
|---|---:|---:|
| `parallel` | 68 | 12 |
| `storage` | 40 | 12 |
| `regions` | 8 | 8 |
| `move` | 47 | 1 |
| `parser` | 8 | 1 |
| all other directories | 1,285 | 0 |

Storage forms appear in 34 of 1,456 files (2.3%).

Embedded standard library (5,363 TypedNative lines): `managed` 0, `region` 0, `stack` 0, `let local` 0, `let reduce` 0, `trusted` 160. Attributes: `@trusted_access` 16, `@thread_bound` 2, `@thread_safe` 2, `@thread_follows` 1.

Attributes in tests (code only, files): `@fixed_address` 37 (37), `@fixed_after_pin` 12 (11), `@thread_bound` 13 (10), `@trusted_access` 0 (raw 17, all in comments), `@thread_follows` 0 (raw 3, all in comments).

`docs/plans`: the 27 `tn`-tagged fenced blocks contain none of the five forms. The `managed` and `stack` mentions are prose or pseudo-code in `text` fences.

## 2. R2: first errors of beginner mistakes (feeds the teaching layers)

Method: 21 mistake files (`m01`..`m21`) and 5 variants or controls, each run with `tn check`. "Fix or rule named" means the message or a note states the concrete fix or rule.

| ID | Mistake | Codes | First diagnostic | Fix or rule named | Verdict | Ledger |
|---|---|---|---|---|---|---|
| m01 | `bump(x, x)` with `write a`, `read b` | none (exit 0) | (accepted) | n/a | spec-silent aliasing | A12-08 |
| m02 | use after `consume(move s)` | E0801 | use of moved value `s` | partial | partial | |
| m03 | `name.to_upper()` on `string` | E0302, E0304 | field access on a non-struct type | no | misleading, 2 diagnostics | A03-15 |
| m04 | user function named `clamp` | E0203 | the value name `clamp` is defined multiple times | no (builtin name; renamed `m04b` passes) | misleading | A02-09 |
| m05 | `if x > 2 {` | E0014 | `if` requires parentheses around its condition | yes | ok | |
| m06 | bare `Err =>` arm | E0201 | `Err` is a constructor, write `Err(p)` | yes | ok | |
| m07 | `extend Point {` | E3514 | `extend` was renamed to `extension` (+ note) | yes | ok | |
| m08 | `Result<i32>` | E3506 | type `Result` takes 0 type argument(s), 1 supplied | no (count wrong; control `m08b` with 2 args passes) | misleading | A22-09 |
| m09 | `if let v = maybe {` | E0014 | `if` requires parentheses (+ note `if (let p = e)`) | yes | ok | |
| m10 | `total = total + 5` on plain `let` | none | (accepted) | n/a | accepted by design (phase 3; Phase 45 §7) | |
| m11 | returns a slice of a local array | E5410 | a view of a local escapes the function (+ note) | yes | ok | |
| m12 | missing `return` on one path | E0502 | missing return on some path | partial | partial | |
| m13 | `i32 * f64` | E0301 | mismatched types: expected `f64`, found `i32` | no (no cast hint) | no | |
| m14 | `print(totl)` | E0201 | cannot find value `totl` in this scope | no (no did-you-mean) | no | |
| m15 | `add(1)` for two parameters | E0303 | this function takes 2 argument(s) but 1 were supplied | partial | partial | |
| m16 | `for x of n` on an integer | E2401 | not iterable (lists the accepted forms) | yes | ok | |
| m17 | `consume(move s)` in a `for` loop | E0803 | use of possibly-moved value `s` | partial | partial | |
| m18 | `parse("4") + 1` without `try` | E0301 x3 | `+` requires a numeric operand, but this is `Result<i32, string>` | no (no `try` hint; 3 diagnostics for 1 mistake) | cascade | A03-16 |
| m19 | `a < b` on `string` | E0301 | `<` is not defined for the type `string` (+ note) | yes | ok | |
| m20 | `"hi " + "there"` | E0301 x2 | `+` requires a numeric operand, but this is `string` | no (no hint) | cascade | A03-17 |
| m21 | `let read view = x;` then `x = 2;` | E1101 | conflicting `read` and `write` accesses | partial | partial | |

Totals for the 19 erroring main files (23 diagnostics, 4 of them cascades): 7 yes, 5 partial, 7 no or misleading.

Accepted with no diagnostic: m10, m22 (plain `let` reassignment), m04b (reassigning a by-value parameter), m10b (field assignment on a plain `let`). These follow phase 3 ("plain owner local" is mutable) and Phase 45 §7. m01 and m01b (same-call write/read aliasing) are accepted; phases 11 and 12 do not state a rule for call-argument accesses, so the gap is recorded as spec-defect A12-08.

Not filed as gaps (candidates from R2): m13 (no cast hint) and m14 (no did-you-mean). Their outcome is an unhelpful message, not a wrong code; they are left for the diagnostics backlog.

Caveat for the ledger: message-quality gaps (A22-09, A02-09, A03-15, A03-16, A03-17) use a stable diagnostic code as the probe outcome. A fix that changes only the message text does not change the probe result, so reverify reports such a fix as OPEN, not DRIFT. Those gaps must be closed by hand after a message fix.

## 3. S10: `try ... else` fragments (feeds S10)

Method: each `try` line starts a fragment; a block fragment runs to its brace-balanced closing `}`. Plumbing lines are the closer of the `else` block and the `return` or `abort` lines inside the `else` body. An inline `else return` adds no lines, so plumbing is understated for it.

| Form | n | Avg lines | Avg plumbing lines |
|---|---:|---:|---:|
| `else { ... }` | 47 | 3.38 | 1.89 |
| `else (let e) { ... }` | 6 | 3.17 | 2.00 |
| inline `else return` | 9 | 1.00 | 0.00 |
| `try` with no `else` (negative test) | 1 | 1.00 | 0.00 |
| all | 63 | 2.98 | 1.60 (about 54%) |

By module: `alloc.collections` 22, `alloc.array` 9, `alloc.io` 3, `alloc.encoding` 3, `alloc.string` 1 (stdlib, 38 total); tests 25. Postfix `?` propagation: 0 uses (the `?` hits are type suffixes). `std.io`, `std.env`, `std.fs` and `std.process` contain no `try` and no test under `tests/` for them uses `try`, so there is no real fs or process case to compare.

Ten chosen fragments (3.6 lines and 1.9 plumbing lines on average): the noise is the `else` closer and the failure return; the useful content is the call and any recovery code.

## 4. Reproduction

- R2: `target\debug\tn.exe check` on each mistake file; the tracked probes in `docs/ledger/probes/` reproduce the six gaps.
- R1 and S10: counting scripts were run outside the repository; rerun the regex rules in section "Counting rules" over `tests/**/*.tn` to repeat the counts.
