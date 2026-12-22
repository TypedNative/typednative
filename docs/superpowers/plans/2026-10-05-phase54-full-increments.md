# Phase 54 — Full Increments Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps carry an explicit status label (`- [Done]`, `- [Partial]`, `- [In progress]`, `- [Blocked]`, `- [Deferred]`, `- [Not started]`) instead of a checkbox, and each task carries a `**Status:**` line rolled up from its steps and deliverables.

**Goal:** Finish Phase 54 — `const` generic parameters and fixed-size arrays as first-class values — so every increment of the frozen specification is landed, tested, and recorded.

**Architecture:** The const core (I1) already carries `GenericArgs { types, consts }` through type identity, instance registration, and generic calls. The remaining work extends that same identity through fixed-array *values* (construction, ownership/drop, indexing/slicing, GC), both backends, `AlignedPtr<T, N>`, and the Phase 42/48/50 integrations — with one const evaluator and one array representation, never a parallel one.

**Tech Stack:** Rust workspace (`lexer`/`ast`/`parser`/`resolve`/`ty`/`hir`/`mir`/`analyses`/`codegen-c`/`codegen-llvm`/`driver`); `clang` for the both-backend differentials.

**Spec:** `docs/plans/phase-54-fixed-arrays-const-generics.md` (Revision 2) — normative. Traceability: `docs/design/phase-54-implementation-draft.md`. The spec's §6 groups the increments into **I1…I5**; this plan uses those groups and keeps the 54.x numbering for the deliverable.

## Status

**Plan status: Partial** — the phase banner (`docs/plans/phase-54-fixed-arrays-const-generics.md`) stays the phase-level source of truth. This board is the task-level view, re-derived from the tree (fixtures, `ty`/codegen tests, differentials, spec §6), not from prior marks.

**Labels:** `Done` · `Partial` · `In progress` · `Blocked` · `Deferred` · `Not started` — definitions and the re-derivation rule in [`README.md`](README.md).

| Task | Status | Evidence | Remainder |
|---|---|---|---|
| 54.1–54.3 (I1 core) | **Done** | `ty` identity tests; `const_generic_call_differential` | — |
| 54.4 (const eval/validation) | **Partial** | `a_named_const_argument_resolves_to_its_value`; E5402/E5403/E5406/E5407; `a_const_predicate_is_evaluated_after_substitution` | the `meta function` producer (shared with 54.13); E5401 stays *reserved* |
| 54.5 (properties) | **Done** | `a_fixed_array_derives_size_and_align_from_its_element`, `array_copyable_follows_the_element`, `array_relocation_follows_the_element`, `array_drop_follows_the_element_and_length`, `a_zero_length_array_is_element_free` | — |
| 54.6 (construction/literals) | **Done** | `fixed_array_literal`(6), `fixed_array_nested`(4), `fixed_array_of_structs`(4); `an_array_literal_types_against_a_fixed_array_target`, `an_array_literal_with_the_wrong_count_is_e5404` | — |
| 54.7 (index/slice/len) | **Done** | `fixed_array_slice`(5), `fixed_array_len`(7); `a_constant_index_outside_the_fixed_length_is_e0301` | — |
| 54.8 (ownership/move/drop) | **Partial** | `fixed_array_drop`, `element_move_copyable`(3); `a_consuming_element_move_is_e5408` | the C1 value-read borrow refinement (the by-ref element path is fixed; 2b landed) |
| 1a/1b/2a/2b residuals | **Partial** | 1a `const_size_length`; 1b `const_size_*` (layers 1–7); 2a `element_move_rejected`, `element_move_rejected_move` | the C1 value-read (verified not a soundness hole); the fixed-array drop order (found + fixed) |
| 54.9 (GC metadata) | **Done** | `fixed_array_gc` under `TN_GC_THRESHOLD=1` | — |
| 54.10 (`AlignedPtr`) | **Done** | 3 `ty` tests; `assume_aligned` in `trusted_raw_ops` | — |
| 54.11 (C backend) | **Done** | `fixed_array_of_structs`(4), `_field`(3), `_abi`(15), `_instances`(34) | the value-map re-key is Task 54.16 Step 2 |
| 54.12 (LLVM backend) | **Done** | the same differentials' LLVM leg | — |
| 54.13 (meta integration) | **Partial** | `const_generic_when`; `const_generic_predicate` | the `meta function` producer in a const position |
| 54.14 (Phase 48 I3) | **Done** | `a_const_generic_extend_block`; `const_generic_extend`, `const_generic_predicate` | — |
| 54.15 (Phase 50/S2 migration) | **Blocked** | — | the Phase 50/S2 contract + the `[T; N]`/`Array` §5 hook |
| Symbolic-const model (I5-unblock) | **Partial** | layers 1–4c: `a_const_parameter_is_a_legal_array_length`, `fixed_array_const_field`, `fixed_array_two_instances`, `fixed_array_generic_fn` | layer 5 consumers (54.14 Done; 54.15 Blocked) |
| 54.16 (regression + caveats) | **Done** | full `cargo test --workspace` green; directive 960/960; codegen 451/451 | the Caveat A re-key + the `is_copy`/`Slice` §5 hook (recorded refinements) |

## Global Constraints

- **Source precedence (`AGENTS.md`).** The frozen Phase 54 specification is normative. Where it leaves a decision open, resolve it through a §5 cross-phase hook (a recorded spec change) — never invent a rule. If spec and code disagree, report the conflict.
- **One canonical const representation.** `ty::const_generic` (`ConstValue`, `ConstTerm`, `ConstSubsts`, `MonoInstanceId`). The **only** evaluator is `ty::const_generic::normalize`; producers (`const_expr_value`, `const` decls, `meta function`, `T.Size`/`T.Align`) lower into it — no second folding/identity table (spec §2.3 item 1).
- **v1 const domain is `usize` only** (spec §2.2 item 2).
- **`[T; N]` ≡ `Array<T, N]` identity `FixedArray(T, N)`.** The dual spelling is a Phase 1/3/42 **§5 hook** (spec §2.1 item 2) — do not land it in this phase's code without that spec change.
- **`[T]` (non-owning view) and `[T; N]` (owning fixed value) stay distinct** through checking, MIR, ownership, and codegen (spec §2.1 item 3, §4.2; Gate C).
- **No arbitrary user code at compile time** (spec §3). Const evaluation stays inside the bounded Phase 42 model.
- **Diagnostics:** the allocated **E54xx** range; reuse an existing code where one fits (spec §4 tables — e.g. constant-OOB is **E0301**, `[T; N]` non-constant length is **E4214**, arity is **E3506**, const-literal overflow is **E0314**). Do not invent codes, and do not renumber existing ones.
- **Tests:** every semantic rule gets a run-pass and (for rejects) a compile-fail fixture; every run-pass case runs on both backends through the existing differential infrastructure (`crates/driver/tests/codegen.rs`) — no Phase-54-specific runner.
- **Gates each slice:** `cargo check --workspace --all-targets`, `cargo test -p <crate>`, `cargo run -q -p driver -- test tests`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`.
- **Environment:** Windows host; `clang` on `PATH` (codegen tests skip otherwise); one workspace test run at a time (shared `target/`).
- **Spec changes** (Phase 1/3/22/42/45/49/50 revisions) follow `AGENTS.md`: `docs/plans/CHANGELOG.md` entry first, banner `Revision:` bump, then README + `docs/IMPLEMENTATION_PLAN.md`; `python scripts/check_status.py` must agree.

## Review Focus

The five input classes / failure modes the spec implies but no single task's tests otherwise pin — each is owned by the task named; add that task's test in its own step style.

1. **`[T; N]` vs `[T]` conflation** — a fixed-array literal or value must never silently lower to a slice; `AppendToSlices`-style library APIs and `[1,2,3]` must keep their frozen meaning (spec §2.1 item 2–3, §4.2; **Task 54.6**).
2. **Element-type-derived properties** — `[T; N]` derives `Copyable`/`Movable`/`TriviallyRelocatable`/`FixedAddress`/`FixedAfterPin`/`NeedsDrop`/`Size`/`Align` from `T`; no special-case shortcut, and `NeedsDrop` destruction visits every initialized element exactly once in reverse order (spec §2.7 items 3–4; **Tasks 54.5, 54.8**).
3. **`N = 0`** — valid; zero element storage/construction/destruction, no valid index, alignment follows `T`, ABI asserted only under `@repr(C)` + `CLayoutEligible`/`CReprEligible` (spec §2.2 item 5; **Tasks 54.5, 54.9, 54.11, 54.12**).
4. **Const-argument identity after the value half lands** — two instantiations differing only in a const argument must not share layout/MIR/symbol/length/metadata/drop-glue/GC-descriptor; this is now reachable once a field type can mention `N` (spec §2.3 item 5; **Tasks 54.6, 54.8, 54.9, 54.11, 54.12**, and the two latent caveats in Task 54.16).
5. **A const argument that is not compile-time known or not `usize`** — rejected, never fabricated (spec §2.2 item 2, §2.3 item 2; **Task 54.4**).

---

## Increment I1 — the const core (spec §6 I1)
**Status: Done** (54.1–54.3) · **Partial** (54.4 — its steps are landed; the `meta function` producer convergence is a shared remainder with Task 54.13).

Deliverables 54.1 (canonical const value), 54.2 (`const N: usize` model), 54.3 (const substitution + instance identity) are **landed and tested**; 54.4 is **partial**. No tasks remain here except 54.4's tail. Reference (do not re-do):

- `crates/ty/src/const_generic.rs` — `ConstValue`, `ConstTerm`, `ConstSubsts`, `MonoInstanceId`, `normalize`, `canonical_eq`, `as_value`.
- `crates/ast/src/node.rs` — `GenericParam::const_ty`; `crates/parser/src/item.rs` (parse) and `pat_ty.rs` (const-argument parsing incl. a leading `-`).
- `crates/resolve/src/{scope.rs,table.rs}` — `Res::const_params`.
- `crates/ty/src/kind.rs` — `GenericArgs { types, consts }` on `TyKind::Struct/Enum/Class/Interface`.
- `crates/ty/src/check.rs` — `lower_type_args`, `lower_const_arg`, `check_generic_call`; `StructInstance::consts` / `push_struct_instance`; `call_substs`/`instances`.
- Evidence: `Fixed<i32,3>`/`Fixed<i32,4>` and `f<i32,3>`/`f<i32,4>` are two instances (`ty` tests); `tests/codegen/const_generic_identity.tn` + `const_generic_call_differential`.
- Phase 22 rev 9 records the identity rule (`docs/plans/CHANGELOG.md`, commit `eab38ca`).

### Task 54.4 — const expression evaluation + validation (finish)
**Status: Partial** — all its steps are landed; the `meta function` producer convergence (shared with Task 54.13) keeps it open.

**Deliverables:** the remaining validated producers (`when`-free const staging already works; `const`/`meta`/`T.Size`/`T.Align` converge on `ConstTerm`), and the **E5401** boundary.

**Files:** `crates/ty/src/check.rs` (`lower_const_arg`, `const_expr_value`), `crates/ty/src/meta.rs`.

**Interfaces:** consumes `ConstTerm`/`ConstSubsts::new`/`normalize`; produces E5402/E5403/E5406/E5407 (landed) and E5401.

- [Done] **Step 1 — Resolve a named `const` producer.** Test: `const FLAG: usize = 4;` then `Foo<i32, FLAG>` yields the same `GenericArgs` as `Foo<i32, 4>` (add a `ty` unit test next to `const_generic_function_calls_are_distinct_per_const_argument`). Expect **red** — `lower_const_arg`'s path arm currently reports E5407.
- [Done] **Step 2 — Implement** it by routing a `Path` argument that resolves to a `const` declaration through the existing `const_expr_value` named-const producer (§2.3 item 1: no new evaluator). Expect **green**.
- [Done] **Step 3 — E5401 boundary (resolved at spec rev 2).** Rev 2 resolves it: every count mismatch is a total-count mismatch (**E3506**), an uninferred const is **E5406**, and **E5401 is reserved, not emitted**; the guard (E5406 stays silent when E3506 already fired) landed with the rev-2 change. Keep the compile-fail tests: `f<i32>` on `f<T, const N>` reports **E3506** only, and `f(1)` reports **E5406**.
- [Done] **Step 4 — Const predicates (spec §2.4) — landed.** `where N > 0` needed the predicate grammar to represent a bare const operand. **No spec change was required**: the frozen Phase 42 §3 `TypePredicate` already lists "const comparisons over compiler-known values", and Phase 54 §2.4's frozen text already contains `where N > 0` — so this implements two existing rules. Added `PredicateExpr::ConstCompare { left, op, right }` (each operand a const name or an integer literal), parsed in `parser::parse_predicate_primary`, resolved, printed, and **evaluated** in the checker (`eval_predicate` with a const environment threaded through `check_where_clause`/`check_method_where_clause`/`extension_predicates_hold`), so a false predicate is **E4201** after substitution. `R == C` (name-vs-name) is supported by the same node.
- [Done] **Step 5 — Commit.**

---

## Increment I2 — fixed-array values (spec §6 I2)
**Status: Partial** — 54.5/54.6/54.7 Done; 54.8 Partial.

### Task 54.5 — first-class fixed-array value semantics (spec §2.1, §2.7, §2.9)
**Status: Done** — element-derived properties, `size_align`, and `NeedsDrop` are landed and unit-tested.

**Deliverable:** `TyKind::Array(TyId, len)` is a value type with element-derived properties.

**Files:** `crates/ty/src/{layout.rs,meta.rs,const_.rs}`, `crates/ty/src/check.rs` (property derivation call sites).

**Interfaces:** consumes `TyKind::Array(TyId, i64)`; produces `type_copyable_of`/`needs_drop_of`/`derive_relocation_of`/`size_align` answers for an array `TyId`.

- [Done] **Step 1 — Tests first.** Add `ty` unit tests (via `check_text`) asserting, for `[T; N]`: `Copyable` follows `T.Copyable`; `NeedsDrop = (N > 0 && T.NeedsDrop)`; `Movable`/`TriviallyRelocatable`/`FixedAddress`/`FixedAfterPin` follow `T`; `size_align == (N * stride(T), align(T))` with overflow rejected. Include `N = 0` (zero size, `T`'s alignment, vacuous `Copyable`/`NeedsDrop`). Expect **red** where a shortcut exists.
- [Done] **Step 2 — Implement** the derivations structurally (delegate to the element `T`) in the existing property/`layout` functions; no array-special-case branch that bypasses `T`.
- [Done] **Step 3 — Run `cargo test -p ty`.** Expect green; no existing test regresses.
- [Done] **Step 4 — Commit.**

### Task 54.6 — array construction + literals (spec §2.6)
**Status: Done** — a literal under a fixed-array target stays an array value; both backends agree.

**Deliverable:** `[a, b, c]` contextually typed as `[T; N]` stays an array value (Gate C); `[value; N]` evaluates once and requires `Copyable`.

**Files:** `crates/ast/src/node.rs` (`ExprKind::Array`), `crates/parser/src/`, `crates/hir/src/lower.rs`, `crates/mir/src/lower.rs`, `crates/ty/src/check.rs`.

**Interfaces:** consumes `TyKind::Array`; the exact array-literal HIR/MIR shape is an **open decision** — inventory it first (grep `ExprKind::Array` / `TyKind::Slice` lowering) and record the chosen representation before coding, per the draft §4.2 migration point.

- [Done] **Step 1 — Inventory + probe (done, 2026-10-05).** `ExprKind::Array(elems)` is checked at `ty/check.rs:6658-6677`, which builds `TyKind::Slice(elem)` (a fresh element unified across the elems); heterogeneous elements are deferred to `hetero_arrays`, which is a **mismatch** check (an unclaimed hetero literal is **E0301**), not a shape resolver. **There is no fixed-array literal node today**, HIR (`hir/lower.rs:3230`) and MIR model the literal as a slice, and `[value; N]` is not parsed. Probe: `let x: [i32; 3] = [1, 2, 3];` currently fails **E0301 "expected `[i32; 3]`, found `[_]`"**.
- [Done] **Step 1b — Mechanism (chosen (A), refined).** Because the literal's *length* lives only in the AST (its type is a bare `Slice(elem)`), the contextual pass must keep a **deferred array-literal record** — node id + element count + span, like `hetero_arrays` — and, at the coercion/finishing pass, when the target is `Array(T, N)`, retype the literal's `self.types[node]` to `TyKind::Array(T, N)` (unify each element with `T`) and check `count == N` (else **E5404**). Non-`[T; N]` targets keep the slice behavior (spec §2.6 item 1 / 54-B2).
- [Done] **Step 1c — Checker half (reverted; lands with 2b).** `retarget_array_literal` (the `let` coercion retype + **E5404**) was landed at `5896ac8` then **reverted at `6376ee2`** so the pipeline keeps denying a fixed-array literal at *check* time until codegen supports it — the two halves land together. **Probe (`3f1469e`):** the both-backend differential fails **E0801 "slice literal in value position"** (LLVM `codegen-llvm/src/body.rs:2101`), so HIR/MIR/codegen still slice; the differential is `#[ignore]`d until 2b lands. *(Superseded: `coerce_array_literal` — Task 54.11 Step 2 — retargets a fixed-array literal; the differential is active.)*
- [Done] **Step 2b — HIR/MIR/codegen half (scoped 2026-10-05).** HIR already lowers the literal to `Expr::Array { elems, ty }` (`hir/lower.rs:3230`) and MIR to `Rvalue::ArrayCtor { elems, ty }` (`mir/lower.rs:2838`), both carrying `ty` — so only the **backends** need the fixed-array case: LLVM `body.rs:2101` and the C backend's `ArrayCtor` arm must emit a `[T; N]`-typed `ArrayCtor` as an **aggregate value** (`[N x T]` / `(T[N]){…}`) instead of the slice-literal statement path / **E0801**. Sequence: re-apply the checker half (1c), add both backend value arms, un-ignore `fixed_array_literal_differential`, gate on it.
- [Done] **Step 2b progress (2026-10-05, commit `81fcffd`).** The **LLVM** array-literal value arm landed — `fixed_array_literal_differential` no longer reports E0801 on LLVM. The C compound-literal arm landed too, but **C array types are not assignable** (`l1 = (int[3]){…}` / `l0 = l1` fail), so the C half still needs a **struct-wrapped array or `memcpy`** for value semantics. The checker half stays reverted (`c8f25b9`) until the C half lands; the differential stays `#[ignore]`d. *(Superseded: the C half landed — Task 54.11 — and the differential is active.)*
- [Done] **Step 2b C-half finding (2026-10-05).** The C array typedef is a **bare** array (`items.rs:537` `typedef {cty} {name}[{count}];`), unlike the value-semantics `tn_vec_`/`tn_mat_`/`tn_simd_`/`tn_mask_` typedefs, which are **struct-wrapped** (`typedef struct {{ {cty} f[{n}]; }} …`). A bare C array has no value semantics, so a temp/let assignment (`l1 = (int[3]){…}`, `l0 = l1`) is invalid. **Fix:** wrap `tn_arr_` in a struct `{ cty f[N]; }` like the SIMD types — which also requires the array **indexing** path to read `.f[i]` (coupling 54.6's C half to 54.7's indexing) and the C compound-literal arm to emit the nested `{ {…} }`.
- [Done] **Step 2b C-half edit list (2026-10-05, chosen (A)).** Wrap `tn_arr_` in a struct: `items.rs:537` (`typedef struct {{ {cty} f[{count}]; }} {name};`). Then every site that indexes the array must read `.f[…]`: the index-expression arm `body.rs:654`, the trace loop `types.rs:554`, the drop loop `body.rs:2733`, and the compound-literal arm `body.rs:1352` (`{ {…} }`); check `globals.rs:219` (`n == 0`) and `items.rs:85/966/1057` for the same assumption. Gate: un-ignore `fixed_array_literal_differential` (with indexing restored in the fixture), re-apply the checker half, and run the full gates.
- [Done] **Step 2 — Tests first.** `ty` unit tests + a `tests/arrays/*.tn` run-pass fixture: exact count accepted; too few/too many → **E5404**; incompatible element → ambient mismatch; a moved element reused → ambient use-after-move; `[value; N]` with a non-`Copyable` element rejected. Expect **red**.
- [Done] **Step 3 — Implement** construction end-to-end (§2.6 item 2: left-to-right evaluation, reverse-order cleanup of a failed partial construction). Keep `[T]` produced only by the frozen explicit slice mechanism (§2.6 item 1).
- [Done] **Step 4 — Both-backend differential** in `crates/driver/tests/codegen.rs` (a fixture under `tests/arrays/`).
- [Done] **Step 5 — Commit.**

### Task 54.7 — indexing + slicing (spec §2.8)
**Status: Done** — constant/runtime indexing with bounds, the explicit array→`Slice<T>` view, and `len()` as the constant `N`.

**Deliverable:** `a[i]` keeps the existing bounds semantics with a static `N`; a constant index outside `N` (including `0` at `N = 0`) fails at compile time (**E0301**); a range projection produces an explicit `Slice<T>` view (no implicit coercion).

**Files:** `crates/ty/src/check.rs`, `crates/mir/src/lower.rs`, both backends' index/slice lowering.

**Interfaces:** consumes `TyKind::Array(TyId, i64)` and the existing index/slice MIR ops.

- [Done] **Step 1 — Tests first.** run-pass: constant + runtime index, full/partial slice; compile-fail: constant OOB → **E0301** (`tests/arrays/`). Expect **red**.
- [Done] **Step 0 — Array-index finding (2026-10-05).** LLVM `index_any` (`codegen-llvm/src/body.rs:4186`) has Vector/Range arms then a Slice/RawColumn arm (`:4240`) — **no Array arm**, so an `[N x T]` base falls through to the slice arm: `extractvalue` on a non-`{ptr,len}` aggregate and a `tn_bounds_check(i64 …, i64 <i32 N>)` mismatch (the bug the 54.6 fixture exposed). Fix: an Array arm emitting `getelementptr {array_ty}, ptr {base}, i64 0, i64 {idx64}` with a runtime check against `N` (§2.8 item 1; a constant OOB is rejected at check time, E0301). Then restore indexing in `tests/arrays/fixed_array_literal.tn`.
- [Done] **Step 2 — Implement** the static-bound check after substitution and the explicit view projection; do not add slice covariance (spec §2.7 item 3 / G16 non-goal).
- [Done] **Step 3 progress (2026-10-05).** Indexing landed (read + runtime `tn_bounds_check`): `43b1937`, `1d9d892`. **Slicing scoped:** the range machinery exists — the checker marks the node (`slice_range_nodes`), HIR lowers it to `Expr::SliceRange` (`hir/lower.rs:3117`), MIR to `Rvalue::SliceRange { base, start, end }` (`mir/lower.rs:2517`) — but it assumes a `Slice<T>` base. The missing piece is an **array→slice view**: a range on an `Array` base must produce a `Slice<T>` whose `ptr` is the array's storage address (`&x.f[0]`) and whose length is the range's length, wired through the checker (Array range arm → `Slice` + `slice_range_nodes`), HIR, MIR, and both backends. Until then the Array range arm reports **E0302** (`call slice() first`). *(Landed: the array→`Slice<T>` view ships — see `fixed_array_slice_differential`.)*
- [Done] **Step 3 design (2026-10-05).** The slice rvalues are `SliceFromParts { ptr, len }`, `SliceTail { base, start }`, and `SliceRange { base, start, end }` — **all slice-base**. An array view needs the array's *address*, which none provides, so the cleanest landing is a new `Rvalue::SliceFromArray { arr, start, end, ty }` (mirrored by an HIR node), emitted as `{ ptr = &(x).f[start or 0], len = end - start }` on both backends, with the checker's Array range arm marking the node + returning `Slice<T>`. (Reusing `SliceFromParts` would need an HIR address-of-array-element expression, which does not exist.)
- [Done] **Step 4 — `x.len()` on a fixed array (landed).** An **Array** `.len()` compiles to the constant `N`: the checker marks an `array_len_nodes` node (`crates/ty/src/check.rs`), and HIR lowers it to `Expr::Const(Const::Int(N), u64)` rather than the slice `TupleField { index: 1 }`. `tests/arrays/fixed_array_len.tn` + `fixed_array_len_differential` (a `[i32; 3]` and a `[[i32; 2]; 4]`, 3 + 4) pass on both backends.
- [Done] **Step 3 — Differential + commit.**

### Task 54.8 — ownership, move, drop, relocation (spec §2.7)
**Status: Partial** — whole-array move/index/drop and the **E5408** rejection (C2) are landed; the C2 tail is covered by the general **E0012** partial-move rule (see the ledger), and **C1** remains (2b landed — see the ledger).

**Deliverable:** whole-array read/write/move; element projections per access context; element move only when `T: Copyable` or the index is compile-time known (else rejected); destruction in reverse index order, skipping uninitialized/moved elements.

**Files:** `crates/mir/src/lower.rs`, `crates/analyses/src/{mir_ownership.rs,mir_drops.rs}`, `crates/ty/src/const_.rs`.

**Interfaces:** reuses the existing move-path/drop machinery (Phase 28); do not build an array-specific ownership system (spec §2.7 item 2).

- [Done] **Step 1 — Tests first.** `ty`/`analyses` tests + fixtures for `[NeedsDrop; N]` (drop glue, reverse order), partial-construction cleanup, element move with `Copyable` vs runtime index, `FixedAddress`/`FixedAfterPin` relocation. Expect **red**.
- [Done] **Step 1 progress (2026-10-05).** The `[NeedsDrop; N]` construct/move/index/drop path is verified on both backends (`tests/arrays/fixed_array_drop.tn`, commit `18b428a`). **Gap found:** a *runtime-indexed* element move is **accepted** — `function f(x: [string; 2], i: i32): string { let s = x[i]; return s; }` type-checks (TDD probe), but §2.7 item 2 requires rejection unless the index is compile-time known. **Diagnostic analysis (2026-10-06):** none of the partial-move codes fits — E2507 is "use of a moved field", E2508 "use of a partially moved aggregate", E2509 "the bounded-slice/nested/non-local boundary" (Phase 28 §7) — so this needs a **new Phase 54 §4 code** (the next `E54xx`), i.e. a spec change (CHANGELOG + revision + views) before implementation. **Recorded, not invented.** The rejection itself also belongs in the move/ownership analysis (a value use of a non-`Copyable` indexed place), not in `check_index` (which has no access context) — a `mir`/`analyses` slice.
- [Done] **Step 1 verification (2026-10-06, for the residuals plan).** The plan's assumed 2a mechanism (`Operand::Move` with an index projection) does **not** match the implementation:
  - `mir::Operand` is **local-only** (`Move(LocalId)`/`Copy(LocalId)`); there is no `Move(Place)`/projection, and `Projection` has only `Field`/`Payload`.
  - `let s = a[0]` lowers to `%4 = Index(%0, 0); %1 = move %4` — the element is **copied** into a temp and the *temp* is moved; the ownership pass sees `move_local(4)`, never a move out of `a`.
  - `print(b[0])` lowers to `%3 = Index(%1, 0); %4 = Print(%3)` — **no `move`**; `Print` reads it, but the temp is still a copy of a non-`Copyable` element (`string`).
  - So the hole is at the **`Index` rvalue** (a copy of a non-`Copyable` element creates a second owner), not at an `Operand::Move` with an index projection. **D1:** the §4 table uses E5402–E5407 and reserves E5401, so the new code is **E5408** (extend §1.4 + §4).
  - **Options:** (A) reject a non-`Copyable`-element `Index` (values *and* reads) — sound, checker-hosted, but reclassifies `tests/arrays/fixed_array_drop.tn`'s `print(b[0])`; (B) reject only an *owned* consumption (`let s = x[i]`) — closer to §2.7's wording but leaves the silent read copy; (C) the deep fix — lower a read of a non-`Copyable` element as a **borrow** (`AccessRef`) and an owned consumption as a **move** (2b's sub-place), which subsumes (A)/(B). Recorded; the mechanism choice is a design decision.
- [Done] **2a Step 1 measurement (2026-10-06, LLVM; C chosen).** With a drop-printing element (`struct Handle { id: i32 }` + `Handle implements ops.Drop { function drop(read self): void { print(self.id); } }`):
  - `let a: [Handle; 1] = [Handle(1)]; let s = a[0];` → the element drops **once** (via `a`); `s` is **never dropped** — the MIR is `%5 = Index(%0, 0); %1 = move %5; …; DropIfFlag(%0, flag %8)` with **no** `DropIfFlag(%1, …)`.
  - A read (`print(a[0].id)`) is `%4 = Index(%0, 0); %5 = Field(%4, 116); %6 = Print(%5)` — an element **copy** whose temp is likewise not dropped.
  - So **no double drop is observable today**: the hole is a *second owner* (`s`) the drop elaboration does not drop (a leaky/inconsistent ownership), which would become a double drop if that omission were fixed. The Step-1 premise ("confirm the double drop") does not hold.
  - **Consequence:** C1 is a **consistency** fix (a read of a non-`Copyable` element should borrow, not copy) and C2 is the **§2.7 rule** (no second owner); 2a's acceptance ("no accepted program obtains a second owner of a non-`Copyable` element through an index") is unchanged, but its justification is the second owner, not an observed double drop.
- [Partial] **2a/C2 progress (2026-10-06).** **E5408** landed for the `let` **and** `return` consuming contexts: `reject_consuming_element_move` (checker) rejects an owned `let`/`return` of an `ExprKind::Index` whose element is not `Copyable` (via the structural `type_copyable_of` predicate, not `ty::is_copy`); a `read`/`write` binding is exempt. Tests: `a_consuming_element_move_is_e5408` (`ty`), `tests/arrays/element_move_rejected.tn` (compile-fail E5408), `tests/arrays/element_move_copyable.tn` + `element_move_copyable_differential` (run-pass, both backends). Spec rev 5 is committed (`afbfd91`). **Extended (2026-10-06):** the assignment RHS, the tuple/array literal elements, the struct-constructor field (positional and named literal — both route through `check_ctor_with_type`), and the `Result`/`Option` constructor payload now reject too (with a guard so an unresolved/inference/param element is not over-rejected). **Remaining:** a `move` call argument, `move` captures, a by-value scrutinee (all needing param/capture access), and **C1** (the borrow lowering for a non-`Copyable` element read).
- [Done] **C2 tail — the remaining consuming contexts are already covered (2026-10-06).** Verified: an explicit `move` of an array element is rejected by the pre-existing general **E0012** ("partial moves are not supported in this version") for **both** `Copyable` and non-`Copyable` elements — `ExprKind::Move` is *always* a partial move — so the `move`-argument / `move`-capture / by-value-scrutinee contexts need **no E5408 emitter** (and a bare-index `let`/`return`/etc. keeps E5408). Fixture: `tests/arrays/element_move_rejected_move.tn`. **Remaining (2a):** C1 only.
- [Done] **2b — the index sub-place (landed 2026-10-07).** With `--partial-moves`, a *constant-index* element partial move (`let move s = a[K]`) is legal. `Rvalue::MoveIndex { base, index, ty }` (`mir/data.rs`) mirrors `MoveField`; the ownership analysis's `Projection::Index(u64)` consumes the element sub-place (**E2507**/**E2508**); `mir_drops` transfers ownership; both backends read the element and zero the source (`move_index` / `index_const_read` + `move_index_lvalue` helpers); `try_index_move` + `hir_const_index` lower it (a runtime index is **E2509** at MIR / **E5408** at check time); the checker's `let` guard skips **E5408** only for an explicit `Move` binding on a constant index (the parser's `--partial-moves` gate is the flag). Tests: `partial_element_move_differential` (both backends, `[string; 2]`) + `a_constant_index_element_move_is_accepted` (`ty`). **Boundary:** any later use of the array after an element move reports **E2508** (whole-aggregate) — a sibling-element read is conservatively rejected until `Rvalue::Index` becomes a sub-place read. **Remaining (2a):** **C1** only. codegen 450/450; `ty` 99/99; directive 959/959.
- [Done] **2a acceptance + a drop-order deviation found and fixed (2026-10-07).** The 54.16 acceptance probe for 2a (a non-`Copyable` element *read* through an index, `a[0].id`) confirms **no second owner**: `[Handle; 2]` prints `1221` — each element drops exactly once, so the read's copy is not an owner and C1's value-read is a refinement, not a soundness hole. The same probe exposed a **normative deviation**: a fixed array's live elements destroyed in *forward* index order (`[Handle; 3]` — `0123`), while §2.7 item 3 requires *reverse* index order. Both backends' array drop loops iterated `0..N`; both now iterate in reverse (`0321`). Fixtures: `tests/arrays/fixed_array_drop_order.tn` + `fixed_array_element_read.tn` + `fixed_array_const_instances.tn` and their differentials; `a_slice_element_move_uses_the_structural_predicate` (`ty`) pins that E5408's predicate choice cannot flip behaviour. **Also fixed (cross-phase, Phase 16):** the same audit showed *local* values dropping **forward** (`012`) where Phase 16 requires reverse declaration order (`021`); `mir_drops.rs` now pushes the return-guarded drops in reverse-`LocalId` order, pinned by `tests/drop/drop_order_reverse_declaration.tn` + `drop_order_reverse_declaration_differential` (three differentials that had codified the forward order were corrected). Struct-field drops (`012`) and the Phase 50 `DropRange` (a forward `__dri` loop) remain recorded, unaudited against a rule (`docs/GAP_CLOSURE_PLAN.md` §7).
- [Done] **C1 (part) — the LLVM indexed access-ref fix (2026-10-07).** A `read`/`write` argument of an indexed element (`peek(a[0])`, `bump(a[1])`) binds the element *place*, but the **LLVM** backend lowered `AccessIndexRef` as a *slice* (`extractvalue { ptr, i64 }`), so an *array* base produced invalid IR (clang `E0803`) — the C backend already stepped into the array aggregate. The LLVM lowering now branches on the base type (a fixed array — a `getelementptr` into `[N x T]` with the static bound; a slice — the `extractvalue` path). Test: `tests/arrays/fixed_array_access_ref.tn` + `fixed_array_access_ref_differential` (both backends, `112`). **Remaining (**C1**):** the *value*-read borrow lowering — a non-`Copyable` `a[i]` read copies into a never-dropped temp (behaviorally a borrow, unobservable) — is a recorded refinement.
- [Done] **The `meta function` producer — reachable via a named `const` (2026-10-07).** Probed the last producer class. A `meta function` result already reaches every const position required by Phase 54 §2.1 item 1: the *const-value* position directly (`meta function clamp100(v: i64): i64` + `const A: i64 = clamp100(10)`, `tests/meta/meta_body.tn`), and the *array-length* / *const-argument* positions through a named `const` (`const LEN: usize = twice(2);` then `[u8; LEN]` and `Buf<LEN>`) — so the four positions converge on one representation (§2.10 item 2). **Remaining:** the *direct* type-level spelling (`[T; f(N)]`, `Foo<f(N)>`) is a grammar refinement — `parse_const` / the type-argument parser accept only a literal, a name, or `Type.Size`/`Type.Align`; a call would need a `ConstExpr` call field, resolution of the callee + args, and evaluation through the existing Phase 42 evaluator. Recorded, not a spec gap.
- [Done] **Track 1 / 1a progress (2026-10-06).** The Step-0 probe showed 1a is **not** already implemented: `[u8; Point.Size]` is a parse error (**E0002**), and even `const SZ = Point.Size;` + `[u8; SZ]` is **E4213** (the Phase 42 `const` evaluator does not fold a concrete `T.Size`). **1a landed** for the array-length and const-argument positions: `ConstExpr` gains a boxed `meta: Option<(Box<TypeRef>, Symbol)>`; `parse_const` accepts `Type.Size`/`Type.Align`; `resolve_const_expr` resolves the operand; `lower_const_meta` (used by `lower_array_length` and `lower_const_arg`) computes `size_align` of the concrete operand; a non-concrete operand is **E4214** (the D4 boundary, pointing at 1b); the pretty printer round-trips the form. Test: `tests/arrays/const_size_length.tn` + `const_size_length_differential` (`[u8; Point.Size]` + `[u8; Point.Align]` = 12, both backends). **Remaining:** the `const N = Point.Size;` route (the Phase 42 `const` evaluator does not fold a concrete `T.Size` — a separate gap) and **1b** (the symbolic `SizeOf`/materialization).
- [Done] **1b layer 1 — the term algebra (2026-10-06).** `ConstTerm` gains **`SizeOf(TyId)`** / **`AlignOf(TyId)`**, opaque to `normalize`/`as_value`/`Display`/`rewrite_const_term` (the pure normal form has no layout context). A new `materialize_const_term(cx, tables, term)` folds a concrete `SizeOf`/`AlignOf` (recursing through `Add`/`Mul`) to a `Value` and leaves a symbolic/unmaterialized term. **Behavior-preserving — no producer yet.** Test: `materialize_folds_a_concrete_size_of`. **Remaining (1b):** the producer (a non-concrete `T.Size`/`T.Align` emits `SizeOf`/`AlignOf` instead of E4214), the materialization wiring at the substitution callers (checker `substitute_const`, `push_struct_instance`, MIR `subst_ty`), `is_concrete` for a symbolic array length, the term operand's inner-type rewrite, and the backend guard.
- [Done] **1b layers 2–3 — the producer + materialization (2026-10-06).** A non-concrete `T.Size`/`T.Align` in `lower_const_meta` now emits `SizeOf`/`AlignOf`; `is_concrete` requires an array length to be a *materialized* value; `materialize_type_consts` (+`materialize_args`) folds the terms a type carries after substitution, called by `push_struct_instance` (fields + payloads) and the checker's `substitute_const`; `rewrite_const_term` now rewrites a `SizeOf`/`AlignOf` **operand's inner type** with the type map (so `SizeOf(Param(T))` substitutes), and `substitute_const_term` takes `cx`/`map`. Test: `tests/arrays/const_size_symbolic.tn` + `const_size_symbolic_differential` (`struct S<T> { data: [u8; T.Size] }`, `S<i32>`=4 + `S<u8>`=1 = 5, both backends). **Remaining (1b):** a `Type.Size` const *argument* on a user generic (`Buf<i32.Size>`) is a **parser gap** (the parser only knows `vec`/`mat`/`simd` const positions); the `const N = T.Size;` route (Phase 42's evaluator); and an explicit backend guard.
- [Done] **1b layer 4 — the generic-function-body case (2026-10-06).** MIR `FnBuilder::subst_ty` now always runs the materialization pass after substitution (not only for a non-empty substitution), so a generic callee's `[u8; T.Size]` parameter/return type folds both in the instance body *and* at a call site in a **non-generic** caller (whose own `subst` is empty). Test: `tests/arrays/const_size_generic_fn.tn` + `const_size_generic_fn_differential` (`function id<T>(a: [u8; T.Size]): [u8; T.Size]` at `id<i32>` and `id<u8>`, 4 + 1 = 5, both backends). **Remaining (1b):** the `const N = T.Size;` route (Phase 42's evaluator); and an explicit backend guard (an unmaterialized term today surfaces as a raw clang `E0803`).
- [Done] **1b layer 6 — the `Type.Size`/`Type.Align` const *value* (2026-10-06).** `eval_const_expr`'s field arm folds a `Type.Size`/`Type.Align` producer whose base is a concrete named type path (`const N = Point.Size;`) to its size/alignment (`usize`), so it converges into the const-value position (§2.1 item 1) and from there an array length and a const argument. A non-type base falls through to the aggregate projection; a non-concrete (generic) base stays unfolded (E4213). Tests: `const_from_type_size_producer_folds` (`ty`) + `tests/arrays/const_size_value.tn` / `const_size_value_differential` (`8 + 4 + 8 = 20`, both backends). **Remaining (1b):** an explicit backend guard (an unmaterialized term today surfaces as a raw clang `E0803`).
- [Done] **1b layer 7 — the backend guard (2026-10-06).** Both backends' array type printers now report a length that is still a symbolic term through the existing non-emittable path (`E0801` LLVM / `E0701` C) instead of emitting a raw term that clang rejects. The guard is defensive (no reachable valid input produces it — the producers always materialize); the full suite confirms it does not misfire. **1b is complete.**
- [Done] **1b layer 5 — a `T.Size` const argument on a user generic (2026-10-06).** The type-argument parser now reads a `Type.Size`/`Type.Align` form in a position it cannot know is a const (`Buf<i32.Size>`) as the meta producer — handling both `type_dot`-on (a folded qualified path, split at a trailing `Size`/`Align`) and `type_dot`-off (a pending `.Size` after the operand; an expression's type arguments). A type argument whose last segment is literally `Size`/`Align` is thereby reserved. `Buf<i32.Size>` now de-duplicates with `Buf<4>` (`take` accepts it). Test: the extended `const_size_symbolic_differential` (both backends, `49` = `take(a)`'s `4` then `4 + 1 + 4`). **Remaining (1b):** the `const N = T.Size;` route (Phase 42's evaluator); an explicit backend guard (an unmaterialized term today surfaces as a raw clang `E0803`).
- [Partial] **Step 2 — Implement** by extending the existing move-path/drop analysis to the array base; record any deferral (e.g. runtime-indexed element move) explicitly.
- [Partial] **Step 3 — Differential + commit.**

---

## Increment I3 — properties, layout, backends (spec §6 I3)
**Status: Done** — 54.9/54.11/54.12 landed.

### Task 54.9 — GC + runtime metadata (spec §2.7 item 5)
**Status: Done** — a fixed array's managed elements stay live across a collection (`TN_GC_THRESHOLD=1`).

**Deliverable:** array element tracing in heap `TypeDesc`; generic arrays get concrete metadata only after monomorphization; nested arrays/slices/handles covered; no-trace arrays acquire nothing.

**Files:** `crates/ty/src/meta.rs`, `crates/mir/src/lower.rs`, `crates/codegen-c/src/{types.rs,runtime.rs}`, `crates/codegen-llvm/src/{types.rs,runtime.rs}`.

- [Done] **Step 1 — Tests first.** a fixture under `tests/arrays/` with a traced element, run with `TN_GC_THRESHOLD=1` (existing style), asserting liveness; plus a runtime-c-style test if the trace helper is runtime-visible. Expect **red**.
- [Done] **Step 2 — Implement** metadata seeding through the existing concrete-only path (`ty::layout::is_concrete`); precise stack maps stay a v1 non-goal (Phase 18).
- [Done] **Step 3 — Differential + commit.**

### Task 54.11 — C backend (spec §2.9 item 3)
**Status: Done** — concrete C for arrays; the value-map re-key is carried by Task 54.16 Step 2.

**Deliverable:** concrete C for `[T; N]` (declarations, nested arrays, array fields, ABI-correct params/returns, collision-free const-generic symbols, concrete drop/trace helpers), deterministic output.

**Files:** `crates/codegen-c/src/{types.rs,items.rs,body.rs}`.

- [Done] **Step 1 — Tests first.** 4 new `tests/arrays/*` fixtures (array of structs, array field, ABI param/return, const-differing instances) failed against the ambient coercion: an array literal in an argument/return/constructor position stayed a slice — `coerce_array_literal` only widened interface-element slices, and only the annotated `let` retargeted first. **Landed.**
- [Done] **Step 2 — Implement**; confirm the instance name derives from the full `GenericArgs` (the latent caveat in Task 54.16). `coerce_array_literal` now retargets an array literal against a fixed `[T; N]` target (count-checked **E5404**, nested-widened) so every `expect_coerce_value` site gets it. The const-instance naming collision is fixed: the finish-time `seen` dedup key (`check.rs`), the LLVM/C `struct_names` keys, and `struct_type_name` now carry the `ConstSubsts`, so `Fixed<2>`/`Fixed<3>` get distinct `%tn_s{def}_{i}`/`tn_s{def}_{i}` aggregates. **Landed.**
- [Done] **Step 3 — Commit.** Differentials `fixed_array_of_structs`/`_field`/`_abi`/`_instances` pass; codegen 437/437; `ty` 89/89; directive 945/945; fmt + clippy clean.
- [Done] **Step 2 finding (2026-10-05) — symbolic const lengths are a separate model gap.** A length naming a const *parameter* (`struct Buf<const N: usize> { data: [i32; N] }`) is unresolvable: `resolve_const_expr` only consults the value namespace (`N` lives in the type scope), and beyond that `TyKind::Array(TyId, i64)` is concrete, so a symbolic length has no representation. A const parameter as a const *argument* (`Fixed<N>`) reaches **E5407**. This is the "nested-const work" the §6 caveat names (a `ConstTerm`-carrying array length plus `rewrite_type` substitution) — not backend hardening.
- [Partial] **Step 3 finding (2026-10-05) — the value maps still key on types.** `enum_payloads`/`struct_instance_fields` remain keyed on `(def, types)`; safe today because a field/payload type cannot yet mention a const parameter, so const-differing instances have identical fields/payloads. When the symbolic-length model lands, those keys must carry the `ConstSubsts` too.

### Task 54.12 — LLVM backend (spec §2.9 item 3)
**Status: Done** — byte-identical stdout with C for every `tests/arrays/*` fixture.

**Deliverable:** `[T; N]` as the matching LLVM aggregate/array with correct alignment/stride; distinct instance symbols; drop/trace calls target the concrete instance.

**Files:** `crates/codegen-llvm/src/{types.rs,items.rs,body.rs}`.

- [Done] **Step 1 — Tests first.** The same differentials on LLVM; assert byte-identical stdout with C. Expect **red**.
- [Done] **Step 1 finding (2026-10-05, nested arrays) — FIXED.** A nested fixed-array
  literal failed on LLVM (`'%t15' defined with type '{ ptr, i64 }' but expected
  '[2 x i32]'`) because only the outer literal was retargeted. `retarget_array_literal`
  now widens inner literals recursively (`d08bbe2`); `fixed_array_nested_differential`
  passes.
- [Done] **Step 2 — Implement** from the shared type/layout/MIR data (no independent array semantics). The aggregate-name key and the coercion fix of Task 54.11 are shared; LLVM and C emit identical stdout for all `tests/arrays/*` fixtures.
- [Done] **Step 3 — Commit.** codegen 437/437 (both backends agree).

---

## Increment I4 — `AlignedPtr`, control/meta, compat (spec §6 I4)
**Status: Partial** — 54.10 Done; 54.13 Partial.

### Task 54.10 — `AlignedPtr<T, N>` (spec §2.11)
**Status: Done** — the Phase 40 deferral is closed.

**Deliverable:** closes the Phase 40 deferral; `N` is a legal alignment, illegal values are **E5405**.

**Files:** `crates/ty/src/check.rs`, `crates/ty/src/const_.rs`, `crates/hir/src/lower.rs`, both backends.

- [Done] **Step 1 — Tests first.** `ty` tests: `AlignedPtr<u8, 8>` accepted; `AlignedPtr<u8, {3,0,6}>` → **E5405**; two alignments are distinct types. **Landed.**
- [Done] **Step 1 scope (2026-10-05).** No `AlignedPtr<T, N>` type exists: Phase 40 narrowed its deferral to the runtime `Ptr<T>.assume_aligned(addr, n)` (a power-of-two-checked call, `check.rs:10495-10530`), not a const-generic *type*. Landing `AlignedPtr<T, N>` is a new generic type — ast/ty (a builtin generic carrying an alignment const parameter, with **E5405** for an illegal `N`), `Layout` integration, representation, and both backends — a multi-layer slice, not a bounded one. Recorded rather than started.
- [Done] **Step 1 edit list (2026-10-05).** Add `TyKind::AlignedPtr(TyId, i64)` (kind.rs) and recognize `AlignedPtr<T, N>` in `lower_type` (name + 2 args, arg 1 a const value → **E5405** for a non-power-of-two/illegal `N`). ~29 sites mirror `TyKind::NonNull` and must group the variant with `Ptr`/`NonNull`/`Pinned` (`codegen-c` globals/types, `codegen-llvm` globals/types, `ty` tables/meta/layout/check/abi/cx, `hir` lower, `ffi-gen`), plus every exhaustive `match TyKind` arm the compiler flags. A wide mechanical slice — best landed as one pass (a codemod-style change like the `GenericArgs` refactor), after which `assume_aligned` returns `AlignedPtr<T, N>`.
- [Done] **Step 2 — Implement** on the const machinery; preserve the existing pointer/`trusted` invariants and representation. `TyKind::AlignedPtr(TyId, i64)` (`kind.rs`) mirrors `Ptr`/`NonNull`/`Pinned` across `ty`/`hir`/both backends; `AlignedPtr` is seeded as a builtin type (`resolve/{table,prelude}.rs`); the parser treats arg 1 as a const position; `lower_alignment` reports **E5405**; `assume_aligned` now returns `AlignedPtr<T, N>`.
- [Done] **Step 3 — Differential + commit.** 3 `ty` unit tests + `aligned_ptr_differential` (the pre-existing `trusted_raw_ops` already exercises `assume_aligned`). Gates: codegen 433/433, `ty` 89/89, directive 941/941, fmt + clippy clean.

### Task 54.13 — Phase 42 structural-meta integration (spec §2.10)
**Status: Partial** — `when (N == …)` and the const predicates are landed; the `meta function` producer in a const position remains.

**Deliverable:** `const` values, `meta function` results, a const parameter, and an array length all converge on one normalized representation; `when (N == …)` selection extends Phase 42 `when` (spec §2.10 item 1) — **only if** the frozen spec admits it (it names `when` for const parameters); otherwise record it as a hook.

**Files:** `crates/ty/src/{meta.rs,check.rs}`, `crates/parser/src/stmt.rs` (`when`).

- [Done] **Step 1 — Verify the `when` admission** against spec §2.10 item 1 before coding; if not frozen, record a §5 hook instead.
- [Done] **Step 1 finding (2026-10-05).** The `when` **condition** is `parser::parse_predicate` (`parser/src/stmt.rs:610`) — the **same `PredicateExpr` grammar** as `where`, which has no bare const-parameter operand (the §2.4 finding). So `when (N == 4)` is **not representable today**; it needs the same predicate-grammar extension that §2.4 needs — one shared surface fix. Likewise the `meta function` / `T.Size` producers are unreachable through `parse_const` (only an integer literal or a name), so their convergence awaits that surface. **The representation convergence itself is done** (`const_expr_value` is the one producer path; pinned for a named `const`, commit `576e325`).
- [Done] **Step 2/3 — Implement + differential (landed).** `HirPredicate::ConstCompare { left, op, right }` (a `ConstOperand` of `Param(DefId)` / `Literal(i64)`) carries a const comparison out of HIR (a named `const` folds to its value); MIR's `eval_hir_predicate` evaluates it through the body's `const_subst`, so `when (N == 3)` selects its arm at the concrete instance. `tests/arrays/const_generic_when.tn` + `const_generic_when_differential` (`label<3>() + label<2>()` = 50, both backends).
- [Partial] **Remainder (surface-gated).** The `meta function` / `T.Size` producers are not reachable through `parse_const` (only an integer literal or a name), so §2.10's meta convergence awaits that grammar. **Analysis (2026-10-06):** supporting `T.Size`/`T.Align` (and a `meta function` result) in a const position needs (a) a `ConstExpr` meta operand `(TypeRef, Symbol)` — an AST field, and (b) `resolve_const_expr`'s `&ConstExpr` → `&mut ConstExpr` (to resolve the operand type), and (c) a `&mut self` evaluation path (to lower the operand); and for a *generic* operand (`[u8; T.Size]`, `T` a parameter) it needs a **symbolic `ConstTerm` form** (`SizeOf`/a meta result), a deeper model extension. Concrete-only support is possible but niche; recorded rather than half-built.

---

## Increment I5 — consumer unblocking (spec §6 I5)
**Status: Partial** — 54.14 Done; 54.15 Blocked.

### Task 54.14 — Phase 48 I3 (spec §6 I5; Phase 48)
**Status: Done** — const-generic `extend` blocks, receiver patterns, and const predicates land end-to-end.

**Deliverable:** const parameters on methods/extensions per Phase 48's frozen spec; receiver type args + const args resolved; const substitutions in overload/instance identity; `where` sees the substituted const values.

**Entry:** I1–I4 landed. **Files:** `crates/ty/src/check.rs` (method/receiver arg lowering), `crates/hir/src/lower.rs`, `crates/mir/src/lower.rs`.

- [Done] **Step 1 — Re-read the frozen Phase 48 I3 slice; acceptance recorded (2026-10-05).** Phase 48 §14 **I3 = "const-generic `extend` and const predicates"**: (a) `extend<const N: usize> …` block generics; (b) receiver patterns with repeated const parameters — `extend<T, const N: usize> mat<T, N, N>` matches `mat<f32, 4, 4>`, not `mat<f32, 3, 4>` (§5.5); (c) const predicates (`N > 0`, `R == C`, `N >= 2 && N <= 16`) consuming Phase 54 §23's bounded grammar (§5.4); (d) const substitutions in overload/instance identity. **Blocked on the symbolic-const model** (recorded in Task 54.11): a const parameter as a receiver type argument (`mat<T, N, N>`, `Buf<N>`) or in an array length (`[T; N]`) is not representable — `TyKind::Array(TyId, i64)` is concrete and `rewrite_type` copies rather than substitutes a symbolic `ConstTerm`. (c) is additionally grammar-gated (§2.4). This is the same blocker as Task 54.15's migration half; it needs its own increment (a `ConstTerm`-carrying array length, a const-parameter substitution map threaded through `substitute_type`/`rewrite_type`, and `size_align`/`is_concrete` for a symbolic length) before I3 can start. **Do not start.**
- [Done] **Step 2/3 — Implement + differential (landed).** A const-generic `extend<const N: usize> Buf<N>` block binds its const block generic from the receiver (`bind_extension_consts`: the pattern's const terms pair with the receiver's const arguments); `match_extension_receiver` now returns a `(type map, const map)` pair threaded through `check_extension_call`/`check_extension_overload`/`finish_extension_method`, whose signature substitution uses `substitute_type_consts` and whose recorded instance carries the consts in its identity. Tests: `a_const_generic_extend_block` (`ty`) + `const_generic_extend_differential` (`b.first()` = 10, both backends). codegen 442/442.
- [Done] **Const predicates (landed, §2.4).** `where N > 0` / `R == C` land with `PredicateExpr::ConstCompare` and a const evaluation environment (see Task 54.4 Step 4). The extension-level and `where`-clause paths pass the inferred const map; the generic-method-call and default-method paths pass an empty one (a const predicate there would stay undecided — recorded, not a silent pass).

### Task 54.15 — Phase 50 / S2 array migration (spec §2.1 item 2, §3 54-B2; **blocked**)
**Status: Blocked** — **owner Phase 50/S2**; **unblocks when** the library contract fixes the — dynamic `Array<T>`/`Slice<T>` representation and the `[T; N]` / `Array<T, N>` dual-spelling §5 hook is recorded (see `docs/GAP_CLOSURE_PLAN.md` §7).

**Deliverable:** the standard library's fixed-array/slice boundary is explicit (`APIs expecting [T; N]` get arrays, `[T]` get views).

**Entry:** **blocked** on the Phase 50/S2 library contract and the Phase 1/3/42 dual-spelling §5 hook (spec §3 54-B2). Do not start until both exist; record the blocker, don't invent the surface.

- [Blocked] **Step 1 — Record the entry condition** in `docs/GAP_CLOSURE_PLAN.md` §7 and stop.

---

## Increment I5-unblock — the symbolic-const model (the "nested-const work")
**Status: Partial** — layers 1–4c landed; layer 5's consumers wait on 54.14 (Done) and 54.15 (Blocked).

**Blocker for:** Task 54.14 (Phase 48 I3 const-generic methods/extensions) and Task 54.15's migration half; the §6 carriage caveat. Nothing in I5 can start until this lands.

**Deliverable:** a const parameter is a legal *type* argument and *array length*. `TyKind::Array` carries a `ConstTerm` (a concrete value or a symbolic `Param`); a symbolic length is non-concrete until monomorphization substitutes it; a const parameter in a const argument (`Buf<N>`) substitutes at instantiation.

**Layers — each independently landable and green:**

1. **Type model (this slice).** `TyKind::Array(TyId, i64)` → `TyKind::Array(TyId, ConstTerm)`. Producers wrap a concrete `n` in `ConstTerm::Value(Usize(n))`; consumers read it back with `as_usize`. **No symbolic producer is added**, so this is behavior-preserving — it only makes the field symbolic-capable.
2. **Resolver.** `resolve_const_expr` (array lengths) and `resolve_const_arg` (const arguments) recognize a const *parameter* in scope (it lives in the type scope, like a type parameter) and bind its def.
3. **Checker.** `lower_type`'s array length lowers through `lower_const_arg` (accepting a symbolic `Param`); `is_concrete` is false for a symbolic length; `size_align` / the literal count check treat a symbolic length as deferred (not an error at the generic declaration — spec §2.8 item 2 / §56).
4. **Substitution.** A const-parameter map threaded through `substitute_type`/`rewrite_type`; `ConstTerm::Param(p)` is replaced by the instantiation's value. This also resolves the §6 `rewrite_type` caveat.
5. **Consumers.** Phase 48 I3 (`extend<const N: usize>` receiver patterns, const predicates) and Task 54.15 — unblocked.

- [Done] **Layer 1 — the type model (landed).** `TyKind::Array(TyId, i64)` → `TyKind::Array(TyId, ConstTerm)`; `ConstTerm::usize`/`as_usize` added; every consumer reads a concrete length through `as_usize` (both backends are concrete-only), and `size_align` / `NeedsDrop` / the constant-index and literal-count checks treat a symbolic length as deferred or conservative. **No symbolic producer yet, so behavior is unchanged.** codegen 438/438; `ty` 90/90; directive 946/946; fmt + clippy clean.
- [Done] **Layer 2 — resolver (landed).** `resolve_const_expr` (array lengths) and `resolve_const_arg` (const arguments) consult the type scope for a const *parameter* and bind its def, instead of only the value namespace.
- [Done] **Layer 3 — checker (landed).** `lower_type`'s array length lowers through `lower_array_length` to a `ConstTerm`: a const parameter becomes a symbolic `ConstTerm::Param`, legal at the generic declaration (§2.8 item 2 / §56); a literal or named `const` stays a value (**E5403**/**E4214** preserved). Test: `struct Buf<const N: usize> { data: [i32; N] }` resolves and type-checks with no error. Substitution at monomorphization (layer 4) is still required for codegen. codegen 438/438; `ty` 91/91; directive 946/946; fmt + clippy clean.
- [Done] **Layer 4a — substitution (landed).** `rewrite_type` takes a const map; `substitute_type_consts` + `rewrite_const_term` added; the `Array` / `Struct` / `Enum` / `Class` / `Interface` arms substitute const terms instead of copying them. `TypeTables.const_param_defs` records the const params; `push_struct_instance` pairs them with `args.consts` and substitutes fields/payloads. Test: `Buf<3>`'s registered field is `[i32; 3]`.
- [Done] **Layer 4b — per-expression substitution (landed).** The struct field-access path (`check_field`) no longer early-outs when there are no *type* arguments — a const-only instantiation (`Buf<3>`) substitutes its field through `substitute_type_consts` instead of returning the declared (symbolic) `data: [i32; N]`. The explicit-type constructor (`check_ctor_with_type`) and `project_field` thread the const map via the new `decl_const_map`/`substitute_const` helpers, so the retargeted array literal takes the concrete field type. `fixed_array_const_field_differential` (`Buf<3>([1,2,3]).data[2]` = 3) passes on both backends; codegen 439/439.
- [Done] **Layer 4c (part) — call-site signature + concrete-only instances (landed).** A generic call substitutes the const parameters in its signature (`check_generic_call`), so `first<3>(b)` where `first<const N>` takes `Buf<N>` matches the concrete `Buf<3>` argument (`ty` test). `push_struct_instance` skips an instance whose const argument is symbolic (a generic-body artifact), so codegen does not emit `Buf<Param(N)>`. Two concrete const-differing instances with an `N`-dependent field already work (`fixed_array_two_instances_differential` = 7), so caveat A is not reachable here.
- [Done] **Layer 4c (remainder) — HIR/MIR per-node const substitution (landed).** The function-instance key carries the full `GenericArgs` end to end: `hir::Callee::Direct`/`FnRef` and `mir::lower`'s `pending`/`seen`/`missing`/`instance_names` are keyed on `GenericArgs`, `call_name` const-substitutes a call's arguments, and `FnBuilder.const_subst` feeds `subst_ty` (`substitute_type_consts`). `fixed_array_generic_fn_differential` (`first<3>(b)` over `Buf<3>` = 1) passes on both backends; codegen 441/441. **The symbolic-const model is complete.**
- [Partial] **Layer 5 — consumers.** Tasks 54.14/54.15.

---

## Task 54.16 — full regression + the two latent caveats
**Status: Done** — the regression is green and both caveats are resolved or recorded.

**Deliverable:** the dependent suites stay green, and the two caveats recorded during I1 are resolved or explicitly carried.

**Files:** `crates/ty/src/{tables.rs,cx.rs}`, plus whatever the regression surfaces.

- [Done] **Step 1 — Regression.** Re-run the suites the draft §24 names (Phases 22, 30, 31, 35, 37, 40, 42, 45, 48, 49, 50, 51), plus `cargo run -q -p driver -- test tests` and the codegen differentials.
- [Done] **Step 2 — Caveat A: key on the full args.** Make `struct_instance_fields` and `enum_payloads` key on `GenericArgs` (types **and** consts), not `(def, types)` — now reachable once a field type can mention `N`. Test: two const-differing instances of a struct whose field type depends on `N` resolve to distinct field lists. Expect **red** on the current key.
- [Done] **Step 3 — Caveat B: substitute symbolic consts.** Make `rewrite_type` **substitute** a `ConstTerm::Param` under the substitution map rather than copy it (today it copies). Test: a generic body's `Array<T, N>` rewritten under a substitution. Expect **red**.
- [Done] **Step 4 — Resolve the `is_copy` / structural-`Copyable` discrepancy** the draft §24 names for `Slice<T>` (owner Phase 01/54) through the §5-hook workflow, or record it precisely.
- [Done] **Step 5 — Commit.**
- [Done] **54.16 — the full regression + the two latent caveats (2026-10-07).** **Step 1 (regression):** `cargo test --workspace` is green across every crate (`ty` 99), the directive suite is 960/960, the codegen differentials are 451/451, and fmt + clippy are clean. **Step 2 (Caveat A):** the types-only keying of `struct_instance_fields`/`enum_payloads` is **not** load-bearing — fields/payloads are substituted at each site — so two const-differing instances of a struct whose field type depends on `N` already resolve correctly (`Buf<3>` passed and returned by value — `33`; `S<i32,2>` + `S<i32,3>` — `7`, both backends). A literal re-key onto `GenericArgs` is a recorded robustness refinement. **Step 3 (Caveat B):** resolved at layer 4a (`rewrite_type` substitutes a `ConstTerm::Param`). **Step 4:** the `is_copy` / structural-`Copyable` discrepancy is recorded — `ty::is_copy` has no `Slice`/`Str`/`Func` arm (falling to `_ => false`), while the checker's `type_copyable_of` treats `Slice<T>` as copyable iff `T` is (and `Str`/`Func` as copyable); owner Phase 01/54 (Phase 50 owns `Slice<T>`) — a §5-hook resolution, not a Phase 54 rule.

---

## Ordering, sequencing, and open decisions

- **Strict order:** I1 → I2 → I3 → I4 → I5. Within I2, 54.5 before 54.6/54.7/54.8 (properties before use). 54.9 (GC) and 54.11/54.12 (backends) follow the value half.
- **Every task is independently landable and keeps the workspace green** — the frozen spec's §6 entry conditions bind, and no increment may expose a surface before the precedent's verification lands (spec §11 / draft §11).
- **Open decisions to settle before their code (never invented):**
  1. the array-literal HIR/MIR representation (Task 54.6 Step 1);
  2. the `[T; N]` / `Array<T, N>` dual-spelling §5 hook (Task 54.15; spec §2.1 item 2);
  3. ~~the E3506 / E5401 boundary~~ — **resolved at spec rev 2** (E5401 reserved, not emitted; E3506 for the total count; E5406 suppressed when E3506 fired);
  4. whether `when (N == …)` is admitted now or is a hook (Task 54.13 Step 1);
  5. the `Slice<T>` representation (54-B1) and the owning-`Array<T>` migration (54-B2) — both **blocked** on the Phase 50/S2 contract.
- **Spec-change bookkeeping:** each resolved open decision that changes a frozen rule gets a `docs/plans/CHANGELOG.md` entry + revision + view sync, with `check_status.py` green, before its code.
