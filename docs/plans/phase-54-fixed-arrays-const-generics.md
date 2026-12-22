# Phase 54 — Fixed Arrays + Const Generics

> **Revision:** 18 · **Spec:** frozen
> **Implementation status:** Partial (rev 18, I1/I2 implemented: named-owner view calls permitted under no-GC when non-retaining; wrapped return loans preserved) - details: [`docs/status/phase-54.md`](../status/phase-54.md)

<!-- revision-notes -->
> **Revision:** 18 (frozen, 2026-11-25; I1/I2; implemented): A named owner may be lent to a proven non-retaining Slice parameter under no-GC (Phase 20 rev 12). Returned loans, including views nested in aggregates, remain tied to the owner; the blanket E2005 rule for named-owner view arguments is superseded. Literal-temporary escape rules and move-only Slice remain unchanged.

> **Revision:** 17 (frozen) — rev 17 (54-B1, 2026-11-20, spec only; design `docs/design/phase54-54b1-owned-slice-design.md`): the builtin owned dynamic array `[T]` (`TyKind::OwnedSlice`) and the view `Slice<T>` (`TyKind::Slice`) are **distinct types** with the same `{ ptr, len }` representation. `[T]` owns its block, is non-`Copyable`, `NeedsDrop` and trivially relocatable; `Slice<T>` owns nothing and has **no drop glue**, and it stays **move-only** in this slice (this supersedes the always-`Copyable` sentence of §2.1 item 5a; the `Copyable` view and the full E5410 alias model are G12-G14). Array literals produce `[T]`; the repetition `[value; N]` produces `[T; N]` (unchanged), and `[T; N]`/`Array<T, N>` are unchanged with `Array<T>` staying the growable library owner. The `[T]` drop runs the initialized elements in reverse order and then releases the block; empty `[T]` is `null`/`0` with no block, and a zero-sized element with `len > 0` stores a non-null sentinel with no block/deallocation but runs its element drops `len` times. `[T]` is **E5308** at a public boundary. A **named** `[T]` owner converts to `read`/`write Slice<T>` with a loan (not a temporary, not E5410) and to `move Slice<T>` with E5410; a **literal** temporary lives to the end of the enclosing statement or compound construct and a result that carries its loan is E5410. `[T]` is not `ConstEligible` (Phase 45 rev 22). The no-GC level 2 of Phase 20 rev 11 is ownership by type; the `[T]` literal stops being an E2005 candidate. No Rust and no fixture is part of this revision; G11 stays open until the implementation and its fixtures land.
>
> **Revision:** 16 (frozen) — rev 16 (A54-17/A54-18, 2026-11-14): §2.6.3's `Copyable` requirement for `[value; N]` gets its own diagnostic, **E5411** (the range becomes E5401–E5411; E5409 stays reserved for `unknown` and E5410 is the view escape). Before this, the rejection was accidental — a non-`Copyable` operand produced **E2510** "cannot move out of a borrowed binding" anchored at **1:1**, because the compiler's own repetition temporary is a `read` local and the MIR borrowed-move check fired on it — and in a generic body it was **not enforced at all** (`function fill<T>(x: T): [T; 3] { return [x; 3]; }` accepted `fill(H(1))` for an `H` with a destructor, building three elements from one value: a hidden clone and three drops of one owning value). The rule is now decided in the checker: a concrete non-`Copyable` element is rejected at the operand naming the type; a bare type parameter is accepted only when the declaration carries a `where T.Copyable` predicate (the body is checked once, before substitution) and a non-`Copyable` instantiation fails at the call with the ordinary **E4201**. The repetition temporary keeps its `read` access, so the lowering's E2510 remains the backstop. Fixtures `tests/arrays/array_repeat_not_copyable_e5411.tn` and `array_repeat_copyable_bound.tn` (`14`); probes A54-17/A54-18; CHANGELOG 2026-11-14.
>
> **Revision:** 15 (frozen) — rev 15 (A54-16, 2026-11-14): **P54.2.6.2 is implemented** and the rev-12 deferral is withdrawn. The rev-12 premise ("v1 has no reachable non-abortive exit from inside an element list") was measured to be false: `try f() else return` is the residual-propagating form, and inside a function whose return type accepts the residual it compiles as an element (`[H(1), try fail() else return]`), as does an element that is a block containing `return`, `break` or `continue`. The rule is now enforced: a component constructed before a later one leaves the function is destroyed, in reverse initialization order, before the exit. The mechanism is the Phase 16 drop-flag machinery: an operand of an aggregate constructor or of an argument list stays an obligation with its own flag, and the `Move` at the constructor clears it on the path that reaches the constructor. This covers `[T; N]`, tuple, struct and enum constructors and `move` arguments. An `abort` is `noreturn` and still destroys nothing (bounds check, division by zero, overflow). Tests `tests/arrays/fixed_array_partial_construction.tn` (`217`) and `aggregate_partial_construction.tn` (`172737`), probe `docs/ledger/probes/A54-16.tn`; CHANGELOG 2026-11-14.
>
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 14 (frozen) — rev 14 (A54-02; owner decision, 2026-11-07): the alias `Array<T, N>` is accepted, with the collision rule decided by arity and by import. When `Array` resolves to the library `alloc.array.Array` (recognised by owning module path, so a user type named `Array` is inert), the **two-argument** spelling `Array<T, N>` is the fixed-size array `[T; N]` — one type, with the same length rules (a literal, a named `const` or a const parameter; a literal of another length is **E5404**). The **one-argument** `Array<T>` stays the owning library struct, unchanged. `Array` is not in the prelude, so without `import alloc.array.Array` the alias is **E0202** as before; nothing is seeded and no literal or `Slice` behaviour changes. This closes the alias half of 54-B2; the owned `[T]` / view `Slice<T>` migration of literals stays 54-B2's. Tests `tests/arrays/array_alias_*.tn`. No other behaviour change.
>
> **Revision:** 13 (frozen) — rev 13 (A54-08): §2.7.2 is made coherent: the permission "or the index is compile-time known" of the original text is withdrawn by the rev 7 rule, so an element move through an index needs an element that is `Copyable` and owns no storage, and a *consuming* use of a non-`Copyable` element is rejected whatever the index (E5408). The `--partial-moves` flag belongs to Phase 28 (partial field moves); it does not make an array element a partial-move sub-place. No behaviour change.
>
> **Revision:** 12 (frozen — rev 12 (A54-16, 2026-11-02): P54.2.6.2 keeps left-to-right literal evaluation and scopes the reverse-order cleanup of a failed partial construction out of v1. The cleanup requirement takes effect when the language can leave an element construction part-way through (the trigger: unwinding, or another non-abortive exit from inside an element list). Until then no path reaches it: `return`/`break`/`continue` are statements and cannot appear in an element list, and a bounds-check failure aborts without running destructors. Fixtures `tests/arrays/array_element_early_exit_e0002.tn` (E0002 for `else return`) and `tests/arrays/try_else_fallback_in_element.tn` pin the v1 boundary. CHANGELOG 2026-11-02.)
>
> **Revision:** 11 (frozen — rev 11 (S08, 2026-10-24, owner option (a)): `[T; N]` is the canonical fixed-size owning array, `[T]` the owned dynamic array and `Slice<T>` the non-owning view; `Array<T, N>` is a planned alias of `[T; N]`, accepted only with 54-B2 (P54-11), which also defines the name-collision rule with the library struct `alloc.array.Array<T>`. P54.2.1.2 reverses rev 4 (`[T; N]` as sugar for a canonical `Array<T, N>`). §3 corrects 'the owning `Array<T>` does not exist today': the library struct exists and runs (Phase 50 §5.5); the blocked part is the source-level migration. CHANGELOG 2026-10-24.)
>
> **Revision:** 10 (frozen — rev 10 generalizes condition 5 (§2.1 item 5a): the permission of a call result whose type is a view is bounded by the declared mode of the argument it derives from (`read self` gives a `read` view, `write self` may give a `write` view); `Array.slice` keeps `read self` and gains a `write self` variant `slice_mut` (an addition to the Phase 50 library surface, recorded there with its own revision); a field inherits the alias and permission of its base (the field path is not tracked: sound, and over-approximate for sibling fields, a recorded gap). rev 9 (frozen — rev 9 turns the access and aliasing of the view into explicit acceptance conditions (§2.1 item 5a: one `Slice<T>`, write capability is an access mode, `Copyable` only after the access analysis extension; an element store through `read` is E1001, landed). rev 8 (frozen — rev 8 unblocks 54-B1 for the *view only*: `Slice<T>` is a non-owning view type with no drop glue, `Copyable` for every `T`, and an owned array converts to it at the Phase 03 §5.9 sites; a view of an owned array whose element needs drop may not outlive the owner (**E5410**); the owned `[T]` literal and its 54-B2 migration stay blocked (§2.1 item 6, §3, §4). rev 7 (frozen — rev 7 states the E5408 decision as drop glue: a consuming element move is refused when the element is not `Copyable` or owns storage that the drop elaboration releases (§2.7 item 2); a range index is a view, not an element move, and a slice or closure value is a non-owning view; the checker used `type_copyable_of` alone, which accepted a `string` element (a Phase 16 heap value). rev 6 assigns **E5409** to the rejected consuming move of a non-`Copy` value into `unknown` (§2.7 item 6); the code is reserved until `unknown` has a runtime representation, and every `unknown` value is rejected with E0704 until then; rev 5 assigns **E5408** to the rejected runtime-indexed element move and records the interim constant-index restriction of §2.7 item 2 (the index sub-place returns a constant-index move to legal); rev 4 withdraws the rev-3 stack/heap distinction: `[T; N]` is **sugar for `Array<T, N>`**, the same `FixedArray(T, N)` identity with no surface storage split. Rev 3 had made the spellings select storage (stack vs heap). Rev 2 resolves the E5401/E3506/E5406 count boundary as reserved-not-emitted plus the one-diagnostic coherence rule, and records the sixteen-increment ledger with 54.1–54.5 landed; 54-B1/B2 stay blocked with Phase 50/S2 owners; no frozen phase is revised by this document)

</details>
> **Dependencies:** Phases 1 (syntax), 3 (types), 22 (generics/monomorphization), 30/31 (vec/mat/SIMD dimensions), 35 (properties), 37 (relocation), 40 (trusted/`AlignedPtr` deferral), 42 (const/meta staging), 43/44 (identity), 45 (`const` value model), 48 (I3 consumes), 49 (C layout), 50/S2 (own the blocked library items)
> **Inputs:** generic declarations with const parameters; `[T; N]` types; array literals; const arguments
> **Outputs:** const-aware generic identity, fixed-array values with ownership/drop/relocation/storage semantics, both-backend lowering, `AlignedPtr<T, N>`
> **Estimated effort:** 12–20w (implementation; this revision specifies only)

## 0. Authority and numbering

The adopted identifier is **Phase 54 — Fixed Arrays + Const Generics**. The historical draft filename `typednative_phase_47_fixed_arrays_const_generics.md` is retained only for link stability; within that document, "Phase 47" means this feature, never the frozen async phase (ledger C1). The numeric label is an identity key, not a dependency rank: Phase 54 precedes Phases 48 and 49 in the dependency DAG.

This revision freezes the decided core: the 25 §62 candidates as amended by the rev-3 ledger §3, with P54-04/05/06/07/08/10/12/13 resolved as recorded there. It performs **no frozen-phase change**: every item in §5 that touches a frozen document names the required future spec change; none is made here. The implementation draft (`docs/design/phase-54-implementation-draft.md`) is input and traceability source, not authority — where it proposes beyond the ledger (e.g. a general const language, slice covariance, an optimizer), §1's exclusions govern.

## 1. Scope, dependencies, and terms

Phase 54 adds **compile-time value parameters** to the generic model and finishes **fixed-size arrays** as first-class values. The central source model is:

```tn
[T; N]             // fixed-size owning array (canonical spelling, S08)
[T]                // owned dynamic array (rev 17: distinct builtin owner, { ptr, len })
Slice<T>            // dynamic non-owning view (rev 17: distinct type, { ptr, len }, no drop)
vec<T, N>           // mathematical vector (Phase 30 owns semantics)
mat<T, R, C>        // mathematical matrix (Phase 30 owns semantics)
```

`N`, `R`, `C` are compile-time const-generic values. `[T; 3]` and `[T; 4]` are distinct types. Layout compatibility never implies type identity.

**MVP exclusions (normative).** This phase excludes, and makes no compatibility promise about: a general compile-time programming language; runtime-dependent lengths; type-checker execution of arbitrary user code; reflection beyond frozen Phases 35/38; slice covariance (v1 non-goal, G16); a new optimizer/MLIR; a monomorphization redesign (Phase 22 stands); const evaluation beyond Phase 42's bounded model; replacing `meta function`; C++-style templates; the source migration of `alloc.array.Array<T>` and the `Array<T, N>` alias (54-B2); symbolic theorem proving for type equality. The 54-B1 representation and the owned/view split are specified by rev 17, not excluded.

**Terms.** A *const parameter* is a generic parameter whose argument is a compile-time value (`const N: usize`). A *const argument* is the value supplied for one. *Canonical* means normalized per §2.3: equal canonical forms are the same argument. A *fixed array* is `N` inline elements of `T`, owning, with compile-time-known length.

## 2. Normative rules (the ready set)

### 2.1 Collection taxonomy and identity (54-R1)

<a id="P54.2.1.1"></a>

1. `[T; N]` is a fixed-size owning collection: `N` inline elements of `T`, no runtime capacity field, compile-time-known length participating in type identity. `[T; 3]` MUST NOT equal `[T; 4]`.
<a id="P54.2.1.2"></a>

2. `[T; N]` is the **canonical** spelling of the fixed-size owning array (rev 11, S08): the one `FixedArray(T, N)` identity, element type and length. No storage distinction is made at the surface (the rev-3 stack/heap split is withdrawn). `[T]` is the owned dynamic array and is not a spelling of `[T; N]` (item 3, §2.1 item 5a). `Array<T, N>` is accepted from rev 14 (two arguments, `Array` imported from `alloc.array`; see the rev 14 note): it was a planned documented alias of `[T; N]` that lands with the owning-`Array` migration (54-B2, planned increment P54-11), and the name collision with the library struct `alloc.array.Array<T>` (Phase 50 §5.5) is resolved there. Until then no alias is seeded. Rev 4's rule (`[T; N]` as sugar for a canonical `Array<T, N>`) is reversed.
<a id="P54.2.1.3"></a>

3. `Slice<T>` is a distinct non-owning contiguous view. The owned dynamic `[T]` and `Slice<T>` MUST remain different types; dynamic length does not imply non-owning semantics. **Rev 17:** both are `{ ptr, len }` (§2.9); `[T]` is the builtin owner (`TyKind::OwnedSlice`, owns its block, has drop glue) and `Slice<T>` is the view (`TyKind::Slice`, no drop glue). The growable library struct `alloc.array.Array<T>` is Phase 50's and is unchanged; the source migration of owning `Array<T>` and the `Array<T, N>` alias stay 54-B2 (§3).
<a id="P54.2.1.4"></a>

4. `vec<T, N>` / `mat<T, R, C>` are mathematical types, not aliases for arrays and not nested-array sugar, even where layout coincides. Phase 30 owns their spelling, constructors, indexing, operators, layout and ABI (§2.12); Phase 54 generalizes dimension substitution only (C5).
5a. **The view (rev 8, 54-R1b).** `Slice<T>` is a type of its own, distinct from the owned dynamic array that an array literal `[a, b]` or an annotation `[T]` denotes.
   - *Ownership (rev 17).* The owned `[T]` is a builtin owner: it owns its block, is **not** `Copyable`, is `NeedsDrop` and is trivially relocatable; its drop runs the initialized elements in reverse order and then releases the block (§2.7 item 3, §2.8). A `Slice<T>` value owns nothing and has **no drop glue**, whatever `T` is. In this slice the view is **move-only** (`Copyable` false): making it `Copyable` needs the access-analysis conditions 3-7 below and is G12-G14; the sentence "`Copy` and `Copyable` as a handle" of the earlier revision is superseded for this slice.
   - *Conversion (rev 17).* An owned `[T]` converts to `Slice<T>` implicitly at the Phase 03 §5.9 sites (argument, annotated `let`, `return`, field, constructor payload); the converse is not implicit. A range projection already yields a view (§2.8 item 3). The loan rule is part of the conversion: a **named** owner at a `read`/`write` parameter is a view with a loan on the owner (not a temporary, not E5410); a named owner at a `move Slice<T>` parameter is **E5410**; a named `let v: Slice<T> = xs` is a view with a loan; a **literal** `[T]` temporary at a `read` argument lives to the end of the enclosing statement or compound construct (Phase 16 §5.1) and a result that can carry its loan and is bound, returned or stored is **E5410**. A non-view result is legal. Only the literal `[..]` is the temporary case.
   - *Escape (E5410).* A view obtained from an owned `[T]` MUST NOT be returned, stored in a value that outlives the owner, or captured by a closure or managed value that outlives it; the owner MUST NOT be moved, dropped or reallocated while the view is live. The rule applies to every element type: it does not rely on the collector (the storage may be released when the owner goes out of scope, and `tn_dealloc` being a no-op today is not a rule). The literal-temporary cases are the conversion bullet's; a named view outliving its owner is E5410, and the existing access conflict codes (E1101/E1102) apply in addition. Existing region rules (E1501 and Phase 23) apply as well.
   - *Access and aliasing (rev 9; acceptance conditions, not notes).* There is one `Slice<T>`. Write capability is an **access mode** (`write buffer`, `let write`), exactly as for any other value; it is not a second type. Soundness therefore depends on the completeness of the access analysis, and the change of `Slice<T>` to `Copyable` MUST NOT land before the following hold (or MUST land together with them):
     1. *Order.* Today `let c = buffer` moves the view (`tables::is_copy` is false for a slice), and that exclusivity is what protects conditions 2 and 4. Making the view `Copyable` removes it, so the analysis extension (3–7) lands first or in the same change.
     2. *A `read` view is read-only (landed, rev 9).* An element store through a `read` binding or parameter is **E1001**, as a field store is. This is independent of the rest and is enforced now (`tests/access/slice_store_through_read.tn`).
     3. *The alias root crosses copies.* A copy `c` of `buffer` is derived from `buffer`: `let write c = buffer` while `buffer` is `write` conflicts (E1102). A copy is not a new root.
     4. *Permission derives from the owner and the source binding.* Owned `[T]` → `Slice<T>` allows writing only when the owner is writable; a struct field inherits the permission of its root binding.
     5. *A call result of view type takes its permission from its source (rev 10).* The permission of the result is bounded by the declared mode of the argument it may derive from: a result of a `read` argument is `read` and may only be bound `read`; a result of a `write` argument may be bound `write`. The exclusivity this needs is the access analysis's: a `write` view of an owner is an active write access of that owner's roots, so any other use of the owner while the view lives conflicts (condition 3 regions). Consequently `Array.slice` (`read self`) stays read-only, and `Array.slice_mut` (`write self`) gives the writable view; `let write view = self.storage.slice()` where `slice` is `read` is rejected (E1001), and `returned_view_let_write` (a `read` source) keeps E1001.
     6. *Concurrency (Phase 47).* A live `read` copy, including one captured by a parallel task, is a read access that conflicts with an active writer of the original; the dispatch treats a captured view with its own mode.
     7. *E5410 and regions.* A `read` copy MUST NOT outlive the owner or the original's write region.
     8. *`unknown`.* A view, or a type that contains one, is outside the scope of `unknown` (§2.7 item 6).
   - *Withdrawal plan.* If the extension of the access analysis proves too heavy, a separate mutable view (provisional name `SliceMut<T>`: no drop, not `Copyable`, exclusive, with a temporary `read` reborrow in argument position) remains the alternative. Its known cost is the library's `write …: Slice<…>` declarations (about 35 in `alloc.io`, the codecs and `Reader`/`ReadAt`) and their interfaces. The decision stays revisable on that criterion.
   - *Out of scope:*
5. Internally the compiler MAY model `DynamicArray(T)` / `FixedArray(T, N)` distinctly; the `[T]` / `[T; N]` overloading is a source-level family, not a shared representation requirement.

### 2.2 Const parameters and the v1 domain (54-R2)

<a id="P54.2.2.1"></a>

1. Generic declarations MAY declare const parameters with the frozen spelling (design §12):
   ```tn
   function sum<T, const N: usize>(values: read [T; N]): T { ... }
   struct Buffer<T, const N: usize> { data: [T; N] }
   ```
   A const parameter is a generic parameter, not a runtime variable: it MUST participate in substitution and MUST NOT become a runtime local merely because a body uses its value.
<a id="P54.2.2.2"></a>

2. The v1 const domain is **`usize` only**. A signed, `bool`, `char`, fieldless-enum, float, pointer, reference, object, string, closure or handle const argument MUST be rejected at the const-parameter boundary (**E5402**). P54-02/P54-03 stay deferred with Phase 54 owners.
<a id="P54.2.2.3"></a>

3. Constants retain their declared scalar type; equality, hashing, mangling and monomorphization use canonical **typed** values. `usize` range and layout checks MUST use the active compilation target, never the host evaluator's width. HOST/TARGET instantiations MUST stay separated per Phase 44 identity; a target-dependent const result MUST NOT share an incompatible cache entry or truncate silently (C7).
<a id="P54.2.2.4"></a>

4. The fixed-array length parameter MUST be a non-negative compile-time integer in the canonical size domain. `[u8; 0]`, `[u8; 1]`, `[u8; 4096]` are valid; `[u8; -1]` MUST be rejected (**E5403**). Overflow while computing a length MUST be rejected (**E0314**, existing).
<a id="P54.2.2.5"></a>

5. Zero-length arrays are valid: `[T; 0]` performs no element construction or destruction, has no valid index, and has zero logical element storage; its alignment follows target layout. Exact ABI size is target-sensitive and is asserted only under `@repr(C)` with `CLayoutEligible` + `CReprEligible` (P54-08; §2.9).

### 2.3 Const evaluation, normalization, equality (54-R3)

<a id="P54.2.3.1"></a>

1. Const-generic arguments consume compile-time values; they MUST NOT define an independent evaluator. Legal producers are the existing bounded model: `const` declarations, `meta function` results within bounds, `T.Size`/`T.Align`, and the Phase 42 staging that already parameterizes `[T; N]` lengths. The four positions — const value, meta result, const parameter, array length — MUST converge on one normalized representation.
<a id="P54.2.3.2"></a>

2. Every const argument MUST pass the pipeline: validate the allowed form → evaluate → normalize → canonical value. The implementation MUST reject: runtime values; effectful expressions; disallowed calls; unresolved names; invalid arithmetic; unrepresentable overflow; target-dependent expressions unless explicitly permitted. A const argument that is not compile-time known in generic position MUST be rejected (**E5407**; distinct from **E4214**, which stays for the legacy `[T; N]` length position).
<a id="P54.2.3.3"></a>

3. Fully concrete const expressions compare by **evaluated value**: `2 + 2` and `4` identify the same instantiation.
<a id="P54.2.3.4"></a>

4. Generic const terms use **conservative canonical structural equality** after a limited normalization pass only: constant folding, overflow-checked arithmetic, elimination of identity operations, canonical literals, normalization of fully-known subexpressions — concretely `N + 0 → N`, `0 + N → N`, `N * 1 → N` (P54-12). The compiler MUST NOT promise commutative reordering or arithmetic inference: `[T; N + 1]` and `[T; 1 + N]` NEED NOT identify, and `N + 1 = 5`-style solving is unsupported (P54-13; explicit const arguments required). An unproven-equivalence mismatch MUST report the ambient type-mismatch diagnostic with a note naming the normalization limit (design §57), not a new theorem-prover.
<a id="P54.2.3.5"></a>

5. Const substitutions join type substitutions in generic identity:
   ```text
   MonoInstanceId = GenericDefId + TypeSubsts + CanonicalConstSubsts
   ```
   Two instantiations differing only in a normalized const argument MUST NEVER share layout, MIR, symbol, array length, metadata, drop glue, or GC descriptor; equivalent canonical arguments MUST deduplicate to one instance. Declaration/type identity precedes physical compilation identity (`GenericInstanceId` vs `PhysicalGenericInstanceId`); backends MAY merge equivalent machine code without changing semantic identity (§48 of the design).

### 2.4 Constraints (54-R3 predicates)

<a id="P54.2.4.1"></a>

Const parameters MAY be constrained by the shared Phase 42 predicate grammar only (`== != < <= > >=`, `! && ||`, parentheses, existing structural predicates), e.g. `where N > 0`. Unknown or unevaluable symbolic constraints MUST NEVER be assumed true; they MUST be checked after substitution before an instance is emitted (P54-01). Invalid concrete arithmetic in a predicate is a diagnostic, not wrapping and not a tie-break rule. Method lookup MUST NOT execute arbitrary user functions to discharge a constraint.

### 2.5 Inference (54-R4)

<a id="P54.2.5.1"></a>

Const arguments MAY be inferred from type structure by structural equations only. `[T; N]` matching `[i32; 4]` infers `T = i32`, `N = 4`. Inference requiring arithmetic solving (`[T; N + 1]` against `[i32; 5]`) is unsupported: the compiler MUST require an explicit const argument rather than grow a solver (P54-13). Uninferrable `N` MUST be rejected with a note to specify it explicitly (**E5406**).

### 2.6 Construction, literals, repetition (54-R5)

<a id="P54.2.6.1"></a>

1. A fixed array MAY be constructed from an element list, contextually typed: `let rgb: [u8; 3] = [255, 128, 64]` MUST contain exactly three `u8`-compatible elements. Too few, too many, incompatible element type, or an uninferred required length MUST be rejected (**E5404** for count; element-type failures use the ambient mismatch rule). An array literal with no fixed-array expected type produces the owned dynamic `[T]` (rev 17), which is a different type from `[T; N]`; a literal that remains a slice intentionally MUST continue through the explicit frozen slice mechanism; Phase 54 MUST NOT make `[T]` and `[T; N]` ambiguous (C3).
<a id="P54.2.6.2"></a>

2. Literal construction evaluates elements **left to right**. A component that was already constructed when a later one leaves the function is destroyed, in **reverse** initialization order, before the exit (rev 15: implemented). In v1 the reachable exits are `try … else return` in a function whose return type accepts the residual, and an element that is a block containing `return`, `break` or `continue`; the `else <expr>` fallback is an expression and stays valid (`tests/arrays/try_else_fallback_in_element.tn`), and `else return <value>` is a syntax error (`tests/arrays/array_element_early_exit_e0002.tn`). An `abort` (bounds check, division by zero, overflow) is `noreturn` and destroys nothing. Move semantics for non-copy components are preserved; a moved value reused during construction is the ambient use-after-move rule. The same rule applies to a tuple, struct and enum constructor and to an argument list, which evaluate their components left to right as well (`tests/arrays/fixed_array_partial_construction.tn`, `tests/arrays/aggregate_partial_construction.tn`).
<a id="P54.2.6.3"></a>

3. The repetition form `[value; N]` evaluates `value` **exactly once**, then initializes `N` elements from it (at `N == 0` the operand is still evaluated once and no element is constructed). It REQUIRES `Copyable<T>`; a non-`Copyable` repetition MUST be rejected with no hidden cloning and no silent user-code invocation (P54-04). The rejection is **E5411** at the operand (rev 16): a concrete non-`Copyable` element names the type, and a bare type parameter is accepted only when the declaration's `where` clause requires `T.Copyable` — the body is checked once, before substitution — so a non-`Copyable` instantiation fails at the call with the ordinary **E4201**. The repetition produces the fixed-size `[T; N]` (unchanged by rev 17); the owned dynamic `[T]` is the type of the element-list literal (§2.6 item 1). A zero-sized `Z` with `ops.Drop` cannot use the repetition (`[Z; 3]` is E5411); the equivalent literal `[Z(), Z(), Z()]` is `[Z]` of length 3 and is the supported spelling.
<a id="P54.2.6.4"></a>

4. A heterogeneous literal is not a tuple: `[1, "hello", true]` is invalid as `[T; N]` unless a common element type exists.
5. Runtime values MAY fill elements (`return [input, input + 1, input + 2]`); only `N` is compile-time.

### 2.7 Ownership, move, drop, relocation (54-R6)

<a id="P54.2.7.1"></a>

1. Whole-array `read` / `write` / `move` follow ordinary semantics: `move values` transfers the complete aggregate (`Live → Moved`); reads and writes project without consuming.
<a id="P54.2.7.2"></a>

2. Indexing produces a projection; its access mode derives from context (`read values[i]`, `write values[i]`, `move values[i]`). Read/write projections MUST NOT consume. Element moves reuse the general partial-move model — no array-specific ownership system (P54-06): v1 permits an element move only when `T: Copyable` and owns no storage (rev 13: the original "or the index is compile-time known" is withdrawn, see below); a runtime-indexed element move MUST be rejected unless a dedicated consuming container operation supplies bookkeeping. A rejected element move is **E5408** (rev 5). Rev 7 fixes the decision: an element is movable through an index only if it is `Copyable` and owns no storage, that is, the drop elaboration (Phase 16) would release nothing for it. A `string` element is therefore refused, though `Copyable` in Phase 28. A slice view is non-owning (§1), and a range index `x[a..b]` yields a view, not an element move. Until the index is a first-class partial-move sub-place, a *consuming* use of a non-`Copyable` element through an index is rejected whatever the index — the constant-index case included (a temporary restriction, lifted when the index sub-place lands); a `read`/`write` projection stays legal and borrows the element rather than copying it.
<a id="P54.2.7.3"></a>
<a id="P54.2.7.4"></a>

3. `[T; N].NeedsDrop = (N > 0 && T.NeedsDrop)` (compiler-derived, not nominal conformance). Construction runs in increasing index order; live elements destroy in **reverse** index order, skipping moved/uninitialized elements; partial-construction cleanup reverses live initialization. An aborting panic promises no unwinding/destructors; cleanup applies to paths that actually clean up (P54-07).
<a id="P54.2.7.3a"></a>

3a. **Owned dynamic `[T]` (rev 17).** `[T]` is non-`Copyable` and `NeedsDrop`: the handle owns its block and the element glue follows `T`. Drop runs the initialized elements in **reverse** index order and then releases the block; the buffer is exact-size (`cap = len`), the length comes from the handle and the element layout from `T`. Empty `[T]` (`len == 0`, `ptr == null`) owns no block: drop neither frees nor runs an element drop. A zero-sized element with `len > 0` stores a non-null sentinel, owns no block and has no deallocation, but its element drops still run `len` times. The view `Slice<T>` has no drop glue in every case (a view is a loan, §2.1 item 5a).
<a id="P54.2.7.5"></a>

4. Array properties derive structurally from the element type and representation, never by shortcut: `Copyable`, `Movable` (under aggregate movement), `ThreadTransferable`, `ThreadShareable` follow `T` (the zero-length vacuous-inheritance question follows the language's existing structural rules, not an array special case); `FixedAddress` elements keep their address-sensitivity inside the array; relocation respects `FixedAfterPin`; non-movable elements prevent illegal relocation. `Size`/`Align` follow layout (§2.9).
<a id="P54.2.7.6"></a>

5. GC metadata: array element tracing MUST be represented in heap `TypeDesc` metadata; generic arrays receive concrete metadata only after monomorphization; nested arrays, slice/handle elements, and the no-traced-values case (no tracing acquired) are all covered. Precise stack maps stay a v1 non-goal (Phase 18 stands); fixed arrays integrate with the existing metadata model rather than reopening it. GC-sensitive coverage MUST run with an aggressive threshold (`TN_GC_THRESHOLD=1`) where applicable.

6. A value of type `unknown` (the dynamic type-identity type of Phase 52 §46) has no runtime representation in the current compiler: both backends reject it with **E0704** (CHANGELOG 2026-10-09). When that representation lands, its first version admits only `Copyable` payloads. A consuming move of a non-`Copy` value into `unknown` is then rejected with **E5409** (rev 6): the box would have to own drop glue that the first version does not define. A `read` use of a `Copy` value copies it and is not a move. `Copy` is the drop-free predicate of Phase 28 and Phase 06 (`tables::is_copy`), not the broader `Copyable` that includes `string`; see docs/design/unknown-runtime-representation-proposal.md §2.2. E5409 is reserved, not emitted, until that representation lands (the E5401 precedent).

### 2.8 Indexing, bounds, slicing, length (54-R7)

<a id="P54.2.8.1"></a>

1. Indexing `values[index]` keeps existing semantics with the static bound known: `0 <= index < N` for fixed, `0 <= index < len()` for dynamic. Runtime indices stay bounds-checked by default; optimizers MAY eliminate provably redundant checks. Unchecked indexing, if any, belongs behind the trusted/low-level API only.
<a id="P54.2.8.2"></a>

2. A constant index outside a concrete fixed length — including index `0` at `N = 0` — MUST fail at compile time after substitution, reporting the index, the array type, and the valid range (design §39). A symbolic length alone MUST NOT make the generic declaration itself an error (§56).
<a id="P54.2.8.3"></a>

3. Range projection MAY create an explicit view: `[T; N]` range projection → `Slice<T>` (and `[T]` range projection → `Slice<T>`), subject to access/lifetime, validating `0 <= start <= end <= len` unless proven statically. There is **no implicit** `[T; N]` → `Slice<T>` coercion in v1; contextual `read` coercion is deferred (P54-05). `[T; N] → [T]` is a view conversion, never a whole-array copy.
<a id="P54.2.8.4"></a>

4. `values.len()` on a fixed array MAY compile to the constant `N`. Type-level length/meta introspection (`meta.array_length` or equivalent) is not frozen here; the compiler MUST nevertheless preserve element type, fixed/dynamic classification, fixed length, and const substitutions canonically (§58).

<a id="P54.2.8.5"></a>

5. **Owned `[T]` and the view (rev 17).** Indexing, iteration and `len` over `[T]` and over `Slice<T>` use the handle's runtime length (`0 <= index < len`) and are bounds-checked; there is no compile-time length. `xs[0]` on an empty `[T]` is the ordinary bounds abort; `for x of []` runs zero times and `[].slice()` is an empty view. No path dereferences the pointer when `len == 0`. A range projection of an owned `[T]` yields a `Slice<T>` (item 3); a range projection of a view yields a view of the same owner.

### 2.9 Layout, ABI, FFI (54-R9)

<a id="P54.2.9.1"></a>

1. `[T; N]` layout is contiguous `N`-element storage: logical size `N * stride(T)` with overflow rejected during layout; alignment ≈ `alignment(T)` subject to target rules. Storage placement (stack or otherwise) is a compiler/backend decision; no rule guarantees stack allocation.
<a id="P54.2.9.2"></a>

2. A normal fixed array with FFI-compatible element and representation MAY participate in C-compatible layout (e.g. a `@repr(C)` struct field mapping to `uint8_t bytes[32]`), subject to Phase 49 `CLayoutEligible`/`CReprEligible` and Phase 32 attribute rules. Dynamic `Array<T>`, `Slice<T>`, optionals/results, class/interface values, and closures MUST NOT be assumed C-compatible.
<a id="P54.2.9.3"></a>

3. Both backends MUST lower every supported fixed-array case from shared type/layout/MIR information: C emits concrete array declarations (nested arrays, array fields, ABI-correct parameters/returns, collision-free const-generic symbols, concrete drop/trace helpers, deterministic output); LLVM emits the matching aggregate/array representation with correct alignment, stride, and per-instance helpers. Observable behavior MUST agree across backends (existing differential infrastructure; no Phase-54-specific runner).

<a id="P54.2.9.4"></a>

4. **Owned `[T]` and view representation (rev 17).** `[T]` and `Slice<T>` are both `{ ptr, len }`: 16 bytes, align 8 on the 64-bit profile, with the length a pointer-width integer. The split is type-level: the C type names, the LLVM named types and the generic-instance keys follow the `TyId` (`ownedslice<...>`/`slice<...>`), never the display text `[T]`, so the two shapes never alias. The frozen C backend gives them distinct names with the same shape; an owner-specific case it cannot spell is **E9003** (backend invariant), never a silent alias. The LLVM GC descriptor of an owned slice describes its elements (`tn_desc_slice`); the view is a pair of raw words and is not allocated. Under the collector the block remains collector-owned; the owned drop frees the elements and calls `tn_dealloc` (a no-op there) after the split.

<a id="P54.2.9.5"></a>

5. **Public boundary (rev 17).** `[T]` is outside the `extern(public)`/`extern(C)` boundary set: a parameter or result is **E5308** (outside the set), never **E5307** (a representable but unimplemented form such as a returned `Slice<scalar>`). `Slice<scalar>` keeps its two-word wire form and inbound validation (Phase 53 §2.15). **`[T]` is not `ConstEligible`**: a local `const` of `[T]` is **E4503**, and a `static let`/global is **E4510** with reason `HeapView` (Phase 45 rev 22); the existing E4508 program-storage path is unchanged.

### 2.10 Control flow and meta integration (54-R10)

<a id="P54.2.10.1"></a>

1. `when (N == 4) { ... } else { ... }` extends Phase 42 `when` to const parameters with staged selection and a final `else`; it MUST NOT introduce a second compile-time control construct.
<a id="P54.2.10.2"></a>

2. A Layer B meta result MAY feed a const-generic argument only if it produces a legal const value within compile-time bounds. Const-generic arguments consume values; they define no independent evaluator.

### 2.11 `AlignedPtr<T, N>` (54-R11)

<a id="P54.2.11.1"></a>

`N` is the alignment const parameter under the same const machinery. `N` MUST be a legal alignment; a non-power-of-two or otherwise illegal `N` MUST fail at compilation (**E5405**). `Layout` integration, pointer/address invariants, and the `trusted` boundary are preserved; representation stays compatible with the existing pointer model. This closes the Phase 40 `AlignedPtr<T, N>` deferral (owner G14; trigger met by this freeze).

### 2.12 `vec`/`mat` compatibility (54-R12)

<a id="P54.2.12.1"></a>

Phase 54 generalizes dimension substitution, not Phase 30 spellings, constructors, indexing, operators, layout or ABI: existing aliases keep their identity; dimensions stay positive in the existing dimension domain (zero-length arrays do not imply zero-dimensional vectors); element/multiplication restrictions stand; the `matN` column-vector convention is unchanged. Any const-generics work MUST regression-test Phase 30 and revisit the Phase 31 `simd_load` surface (C5).

## 3. Blocked slices

<a id="P54.3.1"></a>

| Slice | State | Gate |
|---|---|---|
| 54-B1 `Slice<T>` representation / access-mode integration | **specified (rev 17); implementation pending** | P54-09 closed for the representation, ownership, conversion and drop rules: `{ ptr, len }`, distinct `OwnedSlice`/`Slice`, no drop on the view, the `[T]` drop, the named/literal loan rule with E5410, the ABI E5308 and the no-GC level 2 are in §2.1/§2.7-§2.9 and the design `docs/design/phase54-54b1-owned-slice-design.md`; the `Copyable` view and the full E5410 alias model stay G12-G14 |
| 54-B2 owning-`Array` source migration | blocked | P54-11: unannotated literals now produce the owned `[T]` (rev 17); the owning library struct `alloc.array.Array<T>` exists and runs (Phase 50 §5.5), and the remaining work is its source migration plus the `Array<T, N>` alias (S08) and the name-collision rule. Until then this revision MUST NOT silently redefine `Array<T>` |

54-B1's normative rules are in §2.1/§2.7-§2.9 and the design; the table below only records its state and gate. 54-B2 carries no normative rule here: it is tabled so this revision is not read as specifying a library surface ahead of its decision.

## 4. Invalid cases and diagnostics

New range **E54xx** (fixed-size arrays / const generics; **E5401–E5411** allocated). Existing codes keep their positions and are not extended, with one reuse: constant-OOB indexing uses **E0301** (the existing out-of-range constant-index code, consistent with literal range checks), alongside `[T; N]` non-constant length **E4214**, generic-call arity **E3506**, const-literal overflow **E0314**, and `const`/global evaluation failures **E4213**/**E4502**/**E4503**.

<a id="P54.4.1"></a>

| Failure | Stage and subject | Required result |
|---|---|---|
| Total explicit count differs from the generic list | generic application; the argument list | Reject with **E3506** (existing total-arity rule, unchanged). When this fires for a list that also omits a const parameter, E5406 stays silent — one omission is one diagnostic, not two |
| Const parameter cannot be inferred and was not given explicitly | call with no explicit list (full inference); the parameter, with a note to specify it explicitly or provide an argument whose type contains it | Reject with **E5406** |
| The const-specific count code | — | **E5401 is reserved, not emitted.** The rev-1 §4 row named it for "missing or extra const argument", but every count mismatch is already a total-count mismatch covered by E3506, and every uninferred const is E5406. Carving a const-only count territory would either double-fire with E3506 or redefine a frozen code's scope for zero new information, so the range stays allocated and the code stays silent |
| Const argument of non-`usize` type in v1 | const-parameter boundary; the argument | Reject with **E5402** |
| Negative fixed-array length | type lowering; the length (`R * C` overflow → **E0314**) | Reject with **E5403** |
| Array literal element count differs from `N` | construction; the literal | Reject with **E5404** |
| `AlignedPtr<T, N>` with illegal alignment | type lowering; `N` | Reject with **E5405** |
| Const parameter cannot be inferred and was not given explicitly | call with no explicit list (full inference); the parameter, with a note to specify it explicitly or provide an argument whose type contains it | Reject with **E5406** |
| Const argument not compile-time known in generic position | const-parameter boundary; the argument (division-by-zero names the expression in a note) | Reject with **E5407** |
| A consuming use of an element that is not `Copyable` or owns storage through an index (rev 5; rev 7 decision) | use; the index expression (the first-class index sub-place is the enabler) | Reject with **E5408**; a constant index is rejected too until the index sub-place lands, while a `read`/`write` projection borrows and stays legal |
| A view of an owned `[T]` outlives the owner (rev 8; qualified by rev 17) | use; the escaping expression (return, longer-lived store, closure or managed capture), a `move Slice<T>` argument, or a result that carries a literal temporary's loan | Reject with **E5410**; a named owner at a `read`/`write` parameter is a legal loan, and a literal temporary is legal while it lives to the end of the enclosing statement or compound construct |
| Repetition `[value; N]` of a non-`Copyable` element (rev 16) | construction; the operand — or, for a bare type parameter, the declaration when its `where` clause does not require `T.Copyable` | Reject with **E5411**, naming the element type and stating that the repetition requires `Copyable`; the insertion additionally requires `where T.Copyable`, and the call site then reports the ambient bound failure (**E4201**) |
| A consuming move of a non-`Copy` value into `unknown` (rev 6) | conversion to `unknown`; the value | Reject with **E5409** once `unknown` has a runtime representation; reserved until then, and every `unknown` value is rejected with E0704 |
| Constant index outside the concrete fixed length | use, after substitution; the index, naming the array type and valid range | Reject with **E0301** (out-of-range constant index; includes index `0` at `N = 0`) |
| `[T; N + 1]` expected but `[T; 1 + N]` found (or any unproven equivalence) | type checking; the mismatched type, with the normalization-limit note | Reject with the ambient mismatch diagnostic plus the §2.3 note |
| Runtime index out of bounds | execution; the access | Checked failure per existing bounds rules (never silent UB) |

## 5. Limitations, roadblocks, and assumptions

- **L1.** Resolved by rev 17: the `Slice<T>` representation and view integration are specified (`docs/design/phase54-54b1-owned-slice-design.md`); the implementation is pending. `[T]` and `Slice<T>` are both `{ ptr, len }` and differ by type.
- **L2.** The owning-`Array<T>` source migration and the `Array<T, N>` alias are unspecified (54-B2); an unannotated literal produces the owned `[T]` from rev 17 (implementation pending).
- **L3.** The panic path promises no unwinding/destructors; drop ordering applies to cleanup paths only.
- **L4.** Zero-length ABI size is asserted only under `@repr(C)` eligibility (P54-08).
- **Roadblocks.** 54-B2 and the Phase 50/S2 library contract; the 54-B1 representation, ownership and conversion are specified by rev 17, and their implementation is the recorded slice.
- **Assumptions.** Every rule above restates the rev-3 ledger or a listed design section; where a source leaves a decision open (reflection spelling, ABI size outside `@repr(C)`, solver strength) it is recorded as deferred/implementation-defined rather than chosen.

**Cross-phase obligations (each a separate future spec change; none made here).** Phases 1/3/42 — record the `[T; N]` canonical spelling and the `Array<T, N>` alias identity (C2, S08) and const staging; Phases 30/31 — confirm the C5 generalization boundary with `simd_load` regression; Phase 22 — admit const substitutions into type/monomorphization identity (consistent with canonical substitutions); Phase 45 — const-generic values consume the `const` value model, not global storage; Phase 49 — fixed-array fields satisfy `CLayoutEligible`/`CReprEligible`, direct aggregate calls stay rejected (C6); Phase 50/S2 — the dynamic `Array<T>` source migration and API (C3/C4, P54-11; the 54-B1 representation is specified by rev 17).

## 6. Increments

| Increment | Content | Entry condition |
|---|---|---|
| **I1 — the const core** | §2.2–§2.5 (§2.3 identity first): `const N: usize` parameters, canonical values, substitution identity, inference | none — specified here |
| **I2 — fixed-array values** | §2.1 taxonomy (minus blocked), §2.6 construction, §2.7 ownership/drop, §2.8 indexing/slicing/length | I1 |
| **I3 — properties, layout, backends** | §2.7 property derivation and metadata, §2.9 layout/ABI/FFI, both-backend lowering with differentials | I2 |
| **I4 — `AlignedPtr`, control/meta, compat** | §2.10 `when`/meta, §2.11 `AlignedPtr`, §2.12 vec/mat regression | I3 |
| **I5 — consumer unblocking** | Phase 48 I3 const-generic methods/extensions; Phase 50/S2 migration of the array boundary | I4 plus the 54-B2 gate for the migration half (the 54-B1 rules are specified by rev 17) |

> _Estado de implementação: ver [status](../status/phase-54.md#7-movido-da-spec)._

Draft §26's sixteen slices map onto the five coarse increments as execution order, not as separate normative stages: 54.1–54.5 → I1 (landed); 54.6–54.8 → I2; 54.9–54.11 → I3; 54.12–54.13 → I4; 54.14–54.15 → I5; 54.16 is the full regression gate (§7). Carried caveats (not new rules): `struct_instance_fields`/`enum_payloads` stay keyed on type arguments alone until I2's nested-const work; `rewrite_type` copies a symbolic const term rather than substituting through it; `ty::const_`/`meta` convergence onto `const_generic` is its own slice; the `[T; N]` / `Array<T, N>` alias (S08) dual spelling is a Phase 1/3/42 §5 hook.

The 16-slice execution breakdown (draft §26) lives in the implementation Plan, which references — never restates — these rules. An implementation ambiguity MUST point back to the governing rule above and either resolve through the §5 hook or record a blocker.

## 7. Evidence

> _Estado de implementação: ver [status](../status/phase-54.md#7-movido-da-spec)._

Required coverage on landing (draft §§23/67, gates A–J): const-identity distinctness/dedup (`Foo<i32,4>` vs `Foo<i32,8>`); `[i32; 0/1/4]`, nested, struct/tuple/generic/traced/drop arrays; exact/too-few/too-many literal counts; expected-type inference; non-copy moves; evaluation order; constant/runtime indices; const-OOB rejection; runtime bounds failure; full/sub/nested slices; `Size`/`Align`/`Copyable`/`Movable`/`TriviallyRelocatable`/`FixedAddress`/`FixedAfterPin`/`NeedsDrop` over representative elements; C + LLVM + differentials for every run-pass case; compile-fail per §4 row; `AlignedPtr<T,1/2/8/16>` plus invalid; `const N` / meta-result / const-parameter convergence; associativity-neutral `N+0`/`0+N`/`N*1` normalization with `N+1` vs `1+N` conservatism; inference success/failure; repetition once-evaluation incl. `N == 0`; reverse-order destruction incl. partial construction; `TN_GC_THRESHOLD=1` tracing; Phase 48 I3 end-to-end (parse→run); Phase 50 boundary explicitness.

Phase 54 is **Done** when gates A–J (draft §25) all pass with that coverage plus the §24 cross-phase regression suite (Phases 22/30/31/35/37/40/42/45/48/49/50/51, with attention to the recorded `ty::is_copy` / structural-`Copyable` `Slice<T>` discrepancy, owner Phase 01/54).

## 8. Risks

Duplicated constant representations across Phase 42/attributes/type-args/instantiation (mitigation: one canonical representation and conversion boundary); `Foo<T,4>` / `Foo<T,8>` identity aliasing (mitigation: const substitutions in the canonical key before any surface work); array/slice conflation (mitigation: explicit value representation plus differentials before library migration); C/LLVM divergence (mitigation: shared type/layout/MIR info, differentials per operation); const-evaluation over-expansion into an interpreter project (mitigation: bounded Phase 42 model, reject the rest).

## 9. Frozen decisions

The 25 §62 candidates are adopted with the ledger §3 amendments: #2/#4/#5/#10 apply with P54-04/08/10; #6 retains Phase 30 ownership of `vec`/`mat`; #22–#25 apply with the Phase 49 `CLayoutEligible`/`CReprEligible` and Phase 50 representation cross-references. P54-04 (`[value; N]` once-evaluation + `Copyable` gate + `N == 0` evaluation), P54-05 (no implicit array-to-slice coercion), P54-06 (element-move conservatism), P54-07 (increasing construction / reverse destruction / partial-construction reversal), P54-08 (zero-length storage/alignment/ABI boundary), P54-10 (one `FixedArray(T,N)` identity, `[T; N]` retained spelling, `Array<T,N>` canonical), P54-12 (folding + `N+0`/`0+N`/`N*1` only), P54-13 (no `N+1=5` solving) are resolved as written in §2.

## 10. Open decisions

**Rev 17.** P54-09 (`Slice<T>` representation and view integration) is **closed** by the 54-B1 design: distinct `OwnedSlice`/`Slice`, `{ ptr, len }`, no drop on the view, the owned drop, the named/literal loan rule and the no-GC level 2. P54-11 (owning-`Array` migration and the `Array<T, N>` alias) remains **open (bounded)** with the Phase 50/S2 owner; it blocks only §3's 54-B2 row and the §6-I5 migration half, not the core. **OPEN-54-B1-1 (accepted, recorded):** `[T]` allocates through `tn_alloc`/`tn_alloc_desc` (and never through `with_allocator` or a user allocator), while `String.new`/`with_capacity` and the library owners use the `DefaultAllocator` facade; a global counting allocator therefore does not observe `[T]` literals. Reopen on the first `Array<T> -> [T]` conversion, or when a program's global allocator must observe `[T]` literals. P54-01 (predicate-grammar additions), P54-02 (signed consts), P54-03 (`bool`/fieldless-enum consts), P54-12 (normalization beyond §2.3) are **deferred** with Phase 54 owners and demonstrated-need triggers. Nothing else from §61 remains open.

## 11. Readiness

**Core READY.** Type identity, substitution, `usize` evaluation, the bounded predicate contract, ownership/bounds/destruction, and the Phase 49 layout boundary are decision-grade and may proceed to the implementation Plan. **BLOCKED only:** the 54-B2 library source migration (the 54-B1 representation, ownership and conversion are specified by rev 17), which needs the Phase 50/S2 contract. The Plan MUST NOT write normative rules for it.

## Appendix A. Draft traceability (implementation draft §§1–30 → this spec)

§1 purpose → §§1–2; §2 goals 1–16 → §§2/7 (goal 15 migrates via 54-B2); §3 non-goals → §1 exclusions; §4 state/closure → §0/§5; §5 strategy chain → §6 order; §§6–9 (54.1–54.4 const core) → §§2.2–2.5; §10 (54.5 value semantics) → §§2.1/2.7–2.9; §11 (54.6 literals) → §2.6; §12 (54.7 index/slice) → §2.8; §13 (54.8 ownership) → §2.7; §14 (54.9 GC) → §2.7; §15 (54.10 `AlignedPtr`) → §2.11; §§16–17 (54.11–54.12 backends) → §2.9; §18 (54.13 Phase 42) → §2.10; §19 (54.14 Phase 48 I3) → §6-I5 (consumer, not specified here); §20 (54.15 Phase 50/S2) → §3 blocked; §21 pipeline checklist → §6 entry rule (end-to-end or incomplete); §22 diagnostics → §4; §23 test matrix → §7; §24 regression → §§5/7; §25 gates A–J → §7 DoD; §26 increments 54.1–54.16 → §6 (coarse) + Plan (execution); §27 first slice → Plan (const-identity vertical slice first); §28 risks → §8; §29 DoD → §7; §30 bridge-phase position → §1 (non-normative).


<a id="P54.2.1.5b"></a>
## I1/I2 borrowed-result contract (2026-11-25)

A named owner may be lent to a proven non-retaining Slice parameter under no-GC (Phase 20 rev 12). Returned loans, including views nested in aggregates, remain tied to the owner; the blanket E2005 rule for named-owner view arguments is superseded. Literal-temporary escape rules and move-only Slice remain unchanged.
