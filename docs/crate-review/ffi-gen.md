# Crate review — `ffi-gen`

## 1. Scope and metrics

Line counts are physical non-empty lines (read in full; no build/test run, per review constraints).

| File | Lines | Role |
|---|---:|---|
| `crates/ffi-gen/src/lib.rs` | 44 | Crate root; module list, public re-exports, 49D pipeline doc |
| `crates/ffi-gen/src/ir.rs` | 385 | Selected-declaration input IR: `CInt`, `FnPtrSig`, `EnumType`, `TnType`, `Attribute`, `RecordDecl`, `FunctionDecl`, `Linkage`, `HeaderRequest`, `dummy_span` |
| `crates/ffi-gen/src/validate.rs` | 489 | Synthetic `Surface` lowering + calls into the real 49A validators; `generate_header`, `resolve_target`, `HeaderOutput` |
| `crates/ffi-gen/src/emit.rs` | 318 | `CHeader`/`CItem` IR, `build_header`, definition ordering (DFS), include selection, `render` |
| `crates/ffi-gen/src/spell.rs` | 175 | Target-specific C spelling (`c_int_spelling`, `declarator`, `render_decl`, `render_function`, `symbol_name`) |
| `crates/ffi-gen/tests/header.rs` | 422 | 20 integration tests (shape, spelling, opaque, rejections, linkage, target resolution) |
| `crates/ffi-gen/tests/fnptr_enum.rs` | 132 | 7 tests for `FnPtr`/`Enum` lowering through the 49A validator |
| **src total** | **1411** | |
| **src + tests** | **1965** | Matches the stated ~1.9k. |

**PROJECT_STRUCTURE.md accuracy:** as with `ffi-c`, the crate is **absent** from the "Build / packaging / tooling" table (`docs/PROJECT_STRUCTURE.md:61-69`). It is consumed by `crates/driver/src/gen_c_header.rs:41` (the `tn gen-c-header` CLI) and documented correctly in `docs/plans/phase-49-ffi-native-abi.md:817` (49D / I3). The table is stale by two crates. The `link` row's description of `cache::{cache_dir, unit_key, load, store}` is accurate.

## 2. Responsibility and API surface

**Owns:** the Phase 49D surface (`docs/plans/phase-49-ffi-native-abi.md` §8): a caller-supplied selected declaration set → 49A validation through the real `ty::abi` predicates → `CHeader` IR → self-contained `.h` text. It owns target-specific C spelling, `@symbol` propagation, opaque forward declarations, the all-or-nothing rule, and the `not_emitted` report for selected-but-not-linker-visible declarations.

**Consumers:** `crates/driver/src/gen_c_header.rs` only (`generate_header`, `resolve_target`, and the whole IR for lowering). No other crate in the workspace imports `ffi-gen` — it is a leaf library with one in-repo caller, plus its own test suites.

**Key public surface:** `HeaderRequest`/`Declaration`/`RecordDecl`/`FunctionDecl`/`ParamDecl`/`FieldDecl` (`ir.rs:235-419`), `TnType` + the `FnPtr`/`Enum`/`CInt` variants and their constructors (`ir.rs:145-207`), `Attribute` (`ir.rs:211-233`), `Linkage::{ExternalImport,ExternalExport,Internal}::is_linker_visible` (`ir.rs:273-291`), `dummy_span` (`ir.rs:422`), `generate_header`/`resolve_target`/`HeaderOutput` (`validate.rs:75-114`), `render`/`CHeader`/`CItem` (`emit.rs:22-40,292`), `spell::{c_int_spelling, render_decl, render_type, render_function, symbol_name}` (`spell.rs:17-185`).

Layering is correct: foundation (`span`, `symbol`, `diag`) + middle (`ty`, `ast` for synthetic validator inputs) + no backend/driver/build. `build_header` is deliberately `pub(crate)` so an unvalidated request cannot reach emission (`emit.rs:52-56`) — a good, enforced boundary.

## 3. Architecture and design assessment

**Declaration selection.** Selection is the caller's responsibility by design and the spec allows it (`§8.2`: "implementation-defined as long as it is deterministic and reported"). The library's contribution is that it preserves request order and only reorders complete record *definitions* into dependency order (`emit.rs:130-186`), never the declarations themselves. The driver fixes the rule as "every top-level `extern(C)` declaration in FILE" and reports it on stderr before any lowering failure (`driver/src/gen_c_header.rs:513-526`), which satisfies "deterministic and reported". `Linkage::ExternalExport` is reachable only through the library API (`ir.rs:356-367`) because the P49-10a spelling is open; the driver always produces `Internal` for a bodyful definition (`gen_c_header.rs:361-367`), so `not_emitted` is the operational path and `ExternalExport` is library-only, exercised by `external_export_bodyful_definition_is_emitted`. That is the honest reading of the open detail and it is documented as a SPEC-GAP in three places (`validate.rs:44-51`, `emit.rs:58-64`, and the note in `lib.rs:29-32`).

**Spelling rules.** `spell.rs` implements C declarator composition properly: `declarator` folds `*`/`[]`/`(*name)(…)` suffixes with a `pointer_needs_parens` check (`spell.rs:93-122`), and `render_function` handles the nested-return shape `INNER (*SYMBOL(OWN))(FN_PARAMS)` (`spell.rs:129-153`). Aliases are spelled as concrete fixed-width types rather than the ambiguous keyword (`spell.rs:11-38`), which makes the emitted header target-pinned — a real improvement over emitting `long` and letting the header's own target decide. `symbol_name` mirrors the 49A validator's last-valid-wins `@symbol` rule and says why (`spell.rs:167-176`), with a dedicated test (`duplicate_symbol_override_takes_the_last_like_the_49a_validator`). Include selection is derived from the rendered text (`emit.rs:239-289`) rather than from the type IR, which is a small duplication of knowledge but is self-consistent and tested.

**The 49A table recheck.** This is the crate's core claim (Design §70, §87.40) and it is substantially delivered: `validate.rs` lowers every selected type onto a synthetic `TyCtx`/`TypeTables` and then calls `abi::validate_opaque_record`, `abi::validate_repr_c_record` (which brings E4905/E4906/E4907/E3203), `abi::validate_extern_fn` (E4901/E4902/E4905/E4906/E4908/E4910/E4912/E4911), and `abi::validate_attribute_placement` (E4902) — `validate.rs:86-89,145-274`. No predicate is re-implemented. The `ty_of_at` depth guard reports E4905 rather than silently admitting an over-deep type (`validate.rs:289-304`), which is the right call and is commented as such.

**What it does not yet validate** (beyond the §12.3 items):
- `FunctionDecl` has no ABI field, and `ast_fn` hardcodes `extern_abi: Some(ExternAbi::C)` (`validate.rs:493`). An `extern(native)` *function* therefore cannot be expressed in the request IR at all; `validate_extern_fn` will take the `ExternAbi::C` branch and `native_direct` (E4912) can never fire for a top-level function. The `FnPtrSig.abi` field carries ABI for function pointers (`ir.rs:96-116`), so the omission is specific to the declaration itself. The driver sidesteps it by selecting only `extern(C)` (`gen_c_header.rs:400`), so no wrong header is produced today, but the library cannot model the native boundary.
- `validate_records` skips any record with `fields.is_empty()` (`validate.rs:224-226`), so a complete `@repr(C)` record with no fields is never field-validated, and `validate_records` skips opaque records entirely (`validate.rs:215-217`) on the assumption that `register_records` already validated them — true, but it means the second pass is not a full re-validation.
- Lifecycle (`field_not_c_repr_eligible`, E4907) runs only when the field is otherwise direct-compatible (`ty/src/abi.rs:671-692`), so a field that is *both* position-ineligible and lifecycle-ineligible reports only the position code. That is the 49A predicate's own documented choice, not a 49D defect.
- `§12.3 L6` (the 49A-table recheck) remains open: the crate validates through the validators but has not been re-derived against Table 3.4a cell by cell, and `§12.3 L7` records that tuples/optionals/`distinct`/payload enums have no representation and fail plainly.

**Emission robustness.** `build_header` and `function_item` lean on `debug_assert!` and `filter_map`/`unwrap_or_else` (`emit.rs:93-98, 211-235`). Because `build_header` is unreachable without `generate_header`, the invariant "validated ⇒ spellable" currently holds at runtime, but it is only *asserted* in debug builds.

## 4. Findings

`[P2]` **An `extern(native)` function declaration cannot be expressed in the request IR and is silently validated as `extern(C)`** — `crates/ffi-gen/src/validate.rs:493` (`extern_abi: Some(ExternAbi::C)` is hardcoded in `ast_fn`), and `crates/ffi-gen/src/ir.rs:324-338` (`FunctionDecl` carries no ABI field). `validate_extern_fn` branches on `decl.extern_abi` (`ty/src/abi.rs:457,502,513`), so with the hardcoded C ABI the `native_direct` path (E4912, the narrow v1 native set, §5.4/P49-10c) is unreachable for a selected function. A library caller who selects a native declaration gets it validated against the C table and, if it passes, emitted as an ordinary C prototype — the exact "invented representation" the spec forbids (§8.4). The driver masks this by filtering to `extern(C)` (`driver/src/gen_c_header.rs:400`), which is why no wrong header escapes today. Fix: add an `abi: FunctionAbi` field to `FunctionDecl` (defaulting to `C` for the existing constructors), thread it into `ast_fn`'s `extern_abi`, and report a native declaration outside the representable set rather than accepting it.

`[P2]` **Unspellable fields and parameters are silently dropped, and an unspellable return type becomes `void`; the only guard is a `debug_assert!` compiled out in release** — `crates/ffi-gen/src/emit.rs:91-92` (`filter_map` over `spell::render_decl`), `crates/ffi-gen/src/emit.rs:211-215` (same for parameters), `crates/ffi-gen/src/emit.rs:231` (`render_type(...).unwrap_or_else(|| "void".to_string())`). `spell::base_spelling` returns `None` for position-ineligible shapes (`spell.rs:65-71`) and `declarator` returns `None` when a nested type is unspellable. Today the 49A validator rejects every such case first, so the fallbacks are unreachable; but a released binary silently emits a header with a *missing struct field* or a parameter silently removed or a return type changed to `void` instead of failing, which is a header that compiles and lies about the ABI. Fix: replace the `debug_assert_eq!` at `emit.rs:93` with a real check that returns an error (or a `Vec<Diagnostic>`) from `build_header`, and replace the `unwrap_or_else(|| "void")` with an explicit error path.

`[P3]` **Two selected records sharing one name silently alias to a single synthetic `DefId`, producing two conflicting `struct X { … }` definitions** — `crates/ffi-gen/src/validate.rs:145-165`. The first loop allocates a fresh `DefId` per record declaration and inserts into `self.records` keyed by name, so a duplicate name overwrites the entry and *both* declarations then resolve to the last-allocated `DefId` in the second loop (`self.records[&record.name].def`). Field validation therefore runs against the wrong field list for the first declaration, and `emit::definition_order`'s `position_of` map (`emit.rs:142-146`) also keeps only the last position. The emitted header contains two `struct X { … };` definitions with different bodies — invalid C. This requires duplicate names in the selected set, which the current single-file CLI cannot produce (duplicate top-level names are rejected earlier), so the exposure is library-caller-only. Fix: reject duplicate record names in `register_records` with a dedicated diagnostic (reusing E4905 or a new note) instead of silently aliasing.

`[P3]` **`validate_records` never validates a fieldless `@repr(C)` record** — `crates/ffi-gen/src/validate.rs:224-226` (`if fields.is_empty() { continue; }`). A selected `@repr(C)` record with no fields is skipped entirely, so `abi::validate_repr_c_record` is never called for it. In practice an empty field list cannot produce a field diagnostic, so the practical impact is nil, but the skip also bypasses the SIMD (E3203) and lifecycle (E4907) checks for that record, which are no-ops only because the field list is empty. Fix: either remove the early return (the loop body handles an empty list) or comment the invariant it relies on.

## 5. Spec conformance

Governing spec: `docs/plans/phase-49-ffi-native-abi.md` §8 (49D), §3.4/§3.8 for the spelling and eligibility rules, §9 for the reused E49xx codes, rev 10 (frozen), status Partial via §12.2 I3.

| Spec | Code | Verdict |
|---|---|---|
| §8.1 pipeline + symmetry (same predicates as import) | — | Conformant; `validate.rs:86-89,243-274` calls the real `ty::abi` validators, no parallel predicate. |
| §8.2 selected set, linker visibility, `not_emitted` report | — | Conformant; `Linkage::is_linker_visible` + `build_header`'s `not_emitted` + the informational note (`validate.rs:100-106`). SPEC-GAP correctly recorded for the open P49-10a spelling. |
| §8.3 C spelling / `@symbol` / opaque forward declarations / self-contained header | — | Conformant; `spell.rs`, `emit.rs:303-305`, and the derived include set. Two notes: `isize`/`usize` are lowered to `i64`/`u64` for validation while spelled `intptr_t`/`size_t` (`validate.rs:315-319`, `spell.rs:52-53`) — the validator has no distinct isize/usize kind, so the two spellings are kept consistent only by convention; and `@repr(C)` on a fieldless *enum* is not modelled in `RecordDecl` (only `@repr(iN/uN)` enums appear via `TnType::Enum`). |
| §8.4 validation reuse, E4905–E4908, all-or-nothing | E4905–E4908 | Conformant; tested for all four plus E4901/E4902/E4911. |
| §8.4 implies E4912 for native types outside the v1 set | E4912 | **Not reachable for a selected function** (see §4 P2). Function-pointer `extern(native)` *is* rejected with E4905 (`ty/src/abi.rs:186-192`), tested by `native_function_pointer_is_rejected_with_e4905`. |
| §11.2 49D test categories | — | Conformant for the six listed categories; "opaque pointer forward declaration where valid" is covered. |
| §12.3 L6 — 49A-table recheck | — | **Open**, as recorded; owner 49D, trigger "the completed 49A predicate table". |
| §12.3 L7 — unrepresentable types | — | **Open**, as recorded; the CLI fails plainly (`gen_c_header.rs:32-34`, tested by `gen_c_header_reports_selection_after_lowering_failure`). |

No spec change is proposed.

## 6. Test coverage

**Unit tests in the crate:** none in `src/`. All coverage is in the two integration suites.

**`crates/ffi-gen/tests/header.rs`** (422 lines, 20 tests): emitted shape and exact text for a scalar function with `@symbol`; symbol defaulting to the source name; duplicate-`@symbol` last-wins parity with the validator; complete-record forward + definition; fixed-array field spelling; by-value nesting order (Outer selected before Inner → Inner defined first); pointer cycles resolved by forward typedefs; `c_long` spelling differing per profile (with an `assert_ne!` on the whole header); `size_t`/`ptrdiff_t` spelling and their includes; opaque forward-declaration-only; opaque through a pointer admitted; and the rejection set — E4905 (`Slice<u8>`), E4906 (aggregate by value, parameter), E4908 (opaque by value), E4907 + E4905 (NeedsDrop field), E4902 (`@symbol` on a record), E4902 (empty `@symbol`), E4901 (generic), E4905 (`bool`/`char`), E4905 (unresolved named record); plus linkage visibility (`internal_bodyful_definition_is_validated_but_not_emitted` asserting both `not_emitted` and the note; `external_export_bodyful_definition_is_emitted`) and target resolution (two profiles accepted, `aarch64` → E4909).

**`crates/ffi-gen/tests/fnptr_enum.rs`** (132 lines, 7 tests): `extern(C)` fn-ptr parameter, fn-ptr return with the nested declarator, pointer-to-fn-ptr parenthesization, native fn-ptr → E4905, internal closure → E4905, aggregate in a fn-ptr signature → E4906, `@repr` enum parameter spells the backing integer, non-total enum return → E4911. These are the review-driven additions noted in the file's module doc.

**`crates/driver/tests/translate_c.rs`**: the 49D CLI surface — `gen_c_header_round_trips_translated_source` (49B output → 49D header, the cross-crate integration), symbol/target propagation, E4905 all-or-nothing with no file written, `gen_c_header_selects_only_extern_c_declarations`, bodyful-definition omission reporting, fn-ptr declarators end-to-end, native fn-ptr rejection, `@repr` enum lowering, non-total inbound enum E4911, selection report on lowering failure, the `emit-c-header` alias, default output, and arg hygiene.

**What has no test:**
- A record selected with duplicate names (the P3 above).
- A field whose type is a nested pointer-to-array or other shape that `spell::declarator` cannot render, i.e. the `None` fallbacks in `build_header`/`function_item` — no test pins the "validated ⇒ spellable" invariant that the `debug_assert!` claims.
- `CInt::alias` for every one of the 14 aliases (only `Long`, `ULong`, `SizeT`, `PtrdiffT` are exercised).
- A selected set that mixes records and functions where the record is only reachable through a function signature (the unresolved-named-record E4905 path is tested; a *resolvable* record referenced only by a function is not asserted to be emitted).
- `spell::render_type` for a `Ptr<FixedArray<…>>` (the `pointer_needs_parens` branch) — the branch is implemented but not covered.

## 7. Risks and technical debt

1. **No ABI on `FunctionDecl` (P2, §4).** Owner 49D; §12.3 L6/L7 are the recorded triggers, but this gap is not in the L1–L9 table.
2. **Release-mode silent field/parameter drop (P2, §4).** Owner 49D; trigger any future widening of the `TnType` allow-list or of `base_spelling`.
3. **Duplicate-name aliasing (P3, §4).** Library-caller-only today.
4. **`isize`/`usize` lowered to `i64`/`u64` for validation** (`validate.rs:315-319`) because `ty` has no distinct kind. Correct on both v1 profiles (64-bit pointer), but the equivalence is assumed rather than enforced; a 32-bit profile would silently validate the wrong width. Owner 49A/`ty`; trigger a third target profile.
5. **Include selection by string sniffing** (`emit.rs:239-289`) duplicates the spelling knowledge in `spell.rs`; a new fixed-width spelling must be added in two places. Low impact, but it is the kind of divergence ENG-2.1 warns about.
6. **`dummy_span()` (`SourceId(0)`, zero-length)** is the default span for every programmatically constructed declaration. Any renderer that dereferences it would report file 0, line 1. The 49D CLI prints raw messages (`gen_c_header.rs:545-552`) so it is safe today, but the API hands out a span that is meaningless to `diag::render_human`.

## 8. Recommendations

1. Add `abi` to `FunctionDecl` and thread it into `ast_fn`'s `extern_abi`, so `native_direct`/E4912 is reachable and a native declaration cannot be validated against the C table (fixes the P2 in §4).
2. Convert the two `debug_assert!`/`filter_map` emission fallbacks (`emit.rs:93`, `emit.rs:211-215`, `emit.rs:231`) into real errors from `build_header`, so a validated-but-unspellable declaration fails the run in release builds instead of emitting a lying header.
3. Reject duplicate record names in `register_records` (`validate.rs:145-165`) rather than aliasing them, and add a test.
4. Add unit tests inside `src/` for `spell::{declarator, pointer_needs_parens, render_function}` (including the `Ptr<Array<…>>` parenthesization branch) and for `CInt::alias` across all 14 aliases — spelling is the part of 49D with no direct test.
5. Derive the include set from the `CHeader` IR / `TnType` rather than from the rendered text, or centralize the "fixed-width type name" table in `spell.rs` so `includes_for` cannot drift.
6. Record the `FunctionDecl` ABI gap and the `isize`/`usize` lowering assumption in §12.3 with owners and triggers, alongside L6/L7.
