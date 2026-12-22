# Surface decisions: syntax coherence and learning curve

> **Status:** Design record, 2026-10-23. Every decision below is **Proposed** until the owner marks it Accepted; nothing here changes a frozen phase by itself.
> **Source:** an external review ("Typednative: análise de sintaxe e curva de aprendizado", 2026-10-23, Daniel) of `docs/IMPLEMENTATION_PLAN.md`. That review did not read the compiler or the designs, so each claim was **validated against the compiler and the repository** before it entered this file. The *Evidence* column says what was run or read.
> **Scope:** the user-visible surface only (keywords, spellings, type names, teaching order). Semantics belong to the phase specifications in `docs/plans/`.

## 1. How to use this record

1. Each row is one decision with a stable ID `S<nn>`, a status, the evidence, the options, a recommendation and the phase(s) that would change.
2. A decision becomes **Accepted** when the owner says so; the change then follows `AGENTS.md` (spec change: `docs/plans/CHANGELOG.md` entry first, `Revision` bump, synchronized status views) and the implementation lands with fixtures on both backends.
3. A decision that only needs documentation (no compiler change) is marked **Docs only**.

## 2. Validated claims

| ID | Claim in the review | Verdict | Evidence |
|---|---|---|---|
| C1 | Old and new spellings coexist | **Resolved in the compiler; stale text remains in older specs** | The old forms are errors, not alternatives: `::` turbofish is E3510, `comptime for` is E3511, `@address_sensitive`/`@non_movable` are E3605, a missing parenthesis after `if`/`while`/`match` is E0014 (`IMPLEMENTATION_PLAN.md`, "2026-09-17 alignment backlog"). The same section says several phase documents still show the pre-alignment spellings. |
| C2 | `extend` versus `extends` | **Confirmed** | Both are reserved words in the lexer (`Keyword::Extend`, `Keyword::Extends`): `extend T { ... }` adds members, `class D extends B` is inheritance. |
| C3 | `Ok`/`Err` are hard keywords | **Confirmed, with a worse inconsistency** | `crates/lexer/src/cursor.rs`: "`Ok`/`Err` are hard keywords (design decision, Phase 1)". `some`/`none` are **not** keywords, and they are lower case while `Ok`/`Err` are capitalized. |
| C4 | `read`/`write` collide with member names | **Already works** | `struct F { read: i32 }` with `f.read`, and `function read(read self)` inside an `extend`, both pass `tn check`: the parser treats the words as contextual in member position. `read_bytes`/`write_bytes` in the standard library are a naming choice, not a requirement. |
| C5 | `for` has no parentheses while `if`/`while`/`match` do | **Confirmed, minor** | `for x of xs { ... }` has no condition; the rule "every condition is parenthesized" covers `if`, `while` and `match`. |
| C6 | Attribute and property naming | **Confirmed as the current convention** | Attributes are snake_case (`@fixed_address`, `@thread_bound`, `@trusted_access`); structural properties are PascalCase (`T.FixedAddress`, `T.Copyable`). |
| C7 | The builtin `string` has no methods | **Confirmed** | `"abc".len()` is E0302 (field access on a non-struct type). `string` is also not `Copyable` (phase 50 rev 83). |
| C8 | Concurrent type names | **Confirmed** | `string`/`String`/`StringSlice`, `[T; N]`/`Array<T, N>`/`Array<T>`, `Slice<T>`/`[T]` coexist; phase 54 records that the `Array<T, N>` spelling is not accepted yet and that the owning `Array<T>` migration is blocked (54-B1/B2). |

## 3. Decisions

| ID | Decision needed | Status | Options | Recommendation | Phases touched |
|---|---|---|---|---|---|
| S01 | Constructors of `Optional` and `Result` (`some`/`none` versus `Ok`/`Err`) | Accepted (2026-10-24, owner) — Implemented | (a) keep as is; (b) make `Ok`/`Err` ordinary prelude names like `some`/`none`, same case rule for all four; (c) make all four keywords | **(b)**: removes two reserved words and the case split. Keep the capitalization the specifications already fix, and decide it once for the four names. | 1 (lexer/parser), 3 (typing), 46 (patterns) |
| S02 | `extend` versus `extends` | **Implemented (2026-10-24)** (owner decision, 2026-10-24) | (a) keep both; (b) rename the extension block to `extension`; (c) rename the inheritance clause | **(b), accepted.** The block becomes `extension T { ... }` / `extension<T> Name<T> { ... }`; `extends` stays the inheritance clause. The old `extend` spelling becomes an error with a migration hint (the E3510/E3511/E3605 pattern), no coexistence. Implemented: `extension` is the keyword, `extend` reports E3514 with a migration note (CHANGELOG 2026-10-24). Evidence: the specifications already say "extension" (extension block, named/anonymous extension, `ExtensionDefId`, phase 48 E4801-E4807); the migration touches 80 test files (84 lines), 28 blocks in the embedded standard library, 52 spec/design example lines, about 15 lexer/parser sites. **Scheduled after the class monomorphization increment C2.** | 24, 26, 48 |
| S03 | Pre-alignment spellings in older specifications | Accepted (2026-10-24, owner) — Implemented, **Docs only** | sweep the examples of older phase documents to the canonical forms | Do it; no compiler change, no risk. Use the E3510/E3511/E3605/E0014 list in C1 as the checklist. | all phases with examples |
| S04 | `read`/`write` as member names | Accepted (2026-10-24, owner) — Implemented, **Docs only** | (a) leave the contextual rule and keep `read_bytes`/`write_bytes`; (b) rename to `read`/`write` | **(a)**, and record the contextual rule in phase 1, because it is currently only observable. | 1 |
| S05 | `for` without parentheses | Accepted (2026-10-24, owner) — Implemented, **Docs only** | keep | **Keep**; state in phase 13 that the parenthesized-condition rule is about conditions. | 13 |
| S06 | Attribute versus property naming | Accepted (2026-10-24, owner) — Implemented, **Docs only** | record as a rule | **Accept**: snake_case attributes, PascalCase properties, written once in `docs/DESIGN.md`. | 36, 38, 40 |
| S07 | Canonical text types | Accepted (2026-10-24, owner) — increment 1 Implemented (`len`, `is_empty`, byte equality; CHANGELOG 2026-10-24, phase 3 rev 22 §5.11); slicing, `as_bytes` and conversions remain open (blocked on 54-B1 and a UTF-8 boundary rule) | (a) `string` (builtin, no methods) stays and `String`/`StringSlice` are the library types; (b) give the builtin `string` a minimal method surface (`len`, `is_empty`, slicing, comparison) | **(b)** after S08 settles the slice view. First-contact text handling is the biggest learning cost (C7). | 3, 50 |
| S08 | Canonical array and slice names | Accepted (2026-10-24, owner) — alias deferred to 54-B2 (planned, P54-11) | (a) `[T; N]` fixed, `[T]` owned dynamic, `Slice<T>` view (today's direction, phase 54); (b) `Array<T, N>` spelling as an alias | **(a)** with `Array<T, N>` accepted only as a documented alias, with 54-B2 (its name-collision rule is defined there). `Vec` is not introduced. | 54 |
| S09 | `managed`/`region`/`stack` as attributes | Decided: keep (2026-10-24, owner) | (a) keep `managed` and `region {}` as syntax; (b) attributes | **Keep (a).** Evidence (R1, `SURFACE_MEASUREMENTS.md` §1): `managed` has 15 uses in 13 of 1,456 `tests/**/*.tn` files and `region {}` 8 uses in 8 files; `stack` is not a keyword (0 uses); the embedded standard library has 0 uses of any storage form. The storage forms occur in 34 files (2.3%) in five test directories. Storage already has three working forms with tests; revisit when the layer-2 tutorial is written. | 19, 20, 21 |
| S10 | Ergonomics of `try ... else` in I/O | Decided: keep (2026-10-24, owner) | write real fragments of `alloc.io` and `alloc.encoding` before freezing the form | **Keep the form.** Evidence (S10, `SURFACE_MEASUREMENTS.md` §3): 63 `try` fragments (38 in the standard library, 25 in `tests/**`), 2.98 lines on average of which 1.60 are error plumbing (about 54%); no postfix `?` propagation uses. `std.io`, `std.env`, `std.fs` and `std.process` contain no `try`, so there is no real fs or process case to compare; keep the form and revisit it when `std.fs` and `std.process` land. | 50, 51 |
| S11 | `let local` and `let reduce ... with` | Decided: keep (2026-10-24, owner) | keep; revisit | **Keep.** Evidence (R1, `SURFACE_MEASUREMENTS.md` §1): `let local` has 6 uses in 5 test files and `let reduce ... with` 19 uses in 9 files; neither appears in the embedded standard library. | 47 |
| S12 | Teaching order | Accepted (2026-10-24, owner) — Implemented, **Docs only** | publish the four layers (`TEACHING_LAYERS.md`) and stop the first tutorial after layer 1 | **Accept**. | docs |

## 4. Teaching layers (S12)

Moved to `docs/design/TEACHING_LAYERS.md` (accepted 2026-10-24).

## 5. Measurements before S09 and S11

Done (2026-10-24). The results of R1 (keyword and attribute counts over `tests/` and the embedded standard library), R2 (first errors of beginner mistakes) and S10 (`try` fragments) are in [`SURFACE_MEASUREMENTS.md`](SURFACE_MEASUREMENTS.md), which is the tracked copy of the measurement report.

R2 findings are registered as ledger gaps with executable probes: A22-09 (E3506 count message), A02-09 (builtin name `clamp`), A03-15 (missing `string` method), A03-16 (one missing `try`, three E0301), A03-17 (`string + string`, two E0301) and A12-08 (same-call write/read aliasing, spec-silent, alta). A12-08 was closed on 2026-10-24 (phase 12 rev 2 §5.7); A22-09, A02-09, A03-15, A03-16 and A03-17 were closed on 2026-10-24 by message and cascade fixes (`docs/ledger/closed.tsv`). Their evidence is `docs/ledger/probes/`.

## 6. Interaction with open work

- S07 and S08 depend on the phase 54 blocked slices (54-B1 view representation, 54-B2 owning `Array<T>` migration) and on the standard library S2 contract. They should be decided together with `HANDOFF.md` D9.
- S01 touches the same patterns as phase 46 (`Pat.Result`, `Pat.Enum`), so it should be scheduled with the structured-variant work (the A46-06 remainder).
