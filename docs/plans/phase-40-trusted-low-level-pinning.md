# Phase 40 — Trusted Low-Level Operations + Pinning

> **Revision:** 17 · **Spec:** frozen
> **Implementation status:** Done (with recorded deferrals) — rev17 trust-conformance/default/associated-call guards implemented and verified; whole-workspace replay limits are recorded in the delivery. Details: [`docs/status/phase-40.md`](../status/phase-40.md)

<!-- revision-notes -->
> **Revision:** 17 (2026-11-29): without a concrete override, an unprotected slot cannot expose a protected same-named default from another implemented interface.
> **Revision:** 16 (2026-11-29): trust conformance covers default slots and every inherited contract, including a shadowed ancestor slot.
> **Revision:** 15 (2026-11-29): an unprotected interface slot cannot expose a protected implementation; conformance is rejected with E4009.
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 14 (frozen) — rev 14 (A40-10; text only, no behaviour change): §4 states the forms the checker accepts. `raw_copy`/`raw_move` are called on the element type with **addresses as `usize`** (`T.raw_copy(dst, src, bytes)`, as `i32.raw_copy(address_of(xs[0]) + 8, address_of(xs[0]), 8)`), and `assume_aligned(ptr, N)` returns `AlignedPtr<T, N>` (Phase 54 §2.11) with `N` a constant positive power of two (E4003); `Layout` is the `{ size, align }` struct of `alloc` (Phase 50). The frozen-deferral entry for `AlignedPtr` and `Layout` (decision 9) is closed accordingly.
>
> **Revision:** 13 (frozen) - rev 13 extends rev 12's E4012 to the address *derived* from a frame local's: `+`, `-`, `|` and `^` keep it (`let b = a + 8; return b`), and a local assigned such an address carries it (`b = address_of(x) - 4`). Fields, calls and stores are still not followed. No program in the corpus or the standard library changes meaning. CHANGELOG 2026-11-05.
>
> **Revision:** 12 (frozen) - rev 12 gives **E4012** an emitter: returning the address of a frame local (`return address_of(x)`, or a `let a = address_of(x); return a`) is rejected, because the local's storage ends with the function and the address is a bare `usize` the other analyses cannot follow (A40-05). A global, a `static let`, a `managed` local, a class and an address used inside the function are unaffected. The rule is deliberately narrow: it does not follow the address through arithmetic, fields, calls or stores. No program in the corpus or the standard library changes meaning. CHANGELOG 2026-11-05.
>
> **Revision:** 11 (frozen) — rev 11 makes E4011 (`unpin`) follow the structural
> property `T.FixedAfterPin`, not only the value type's own `@fixed_after_pin`
> attribute (G-2). Slices/owned slices do not contribute (phase 37 rev 8). No other
> rule changed.
>
> **Revision:** 10 (frozen) — rev 10 closes §12's `Pinned<T>` open decision:
> it is a **distinct, nameable compiler type** (`TyKind::Pinned`) denoting the
> pinned value/storage state, so it may appear in a type position
> (`write p: Pinned<Node>`); `pin` returns it and `Pinned::get` borrows `T`
> (A40-04, CHANGELOG 2026-10-19). Nameability only — no runtime/ownership
> change; the two resolver compiler-type lists gained `Pinned`.
>
> **Revision:** 9 (frozen) — rev 9 specifies the **`@trusted_access`** declaration
> attribute and gives **E4009** its emitter (A51-01/A50-owning-storage-03, RC-14,
> D8, CHANGELOG 2026-10-17). On a function/method the declaration may only be
> **called** from inside `trusted` code (E4009, reusing the checker's
> `trusted_depth`); the attribute is effective on an **interface method
> declaration** as well as on its implementation, so a call resolved through the
> interface is rejected too. On a **struct** it makes construction and field
> **writes** outside the defining module and outside `trusted` E4009 (reads stay
> free). The `trusted function` declaration itself is unchanged — an
> implementation boundary callable normally unless it also carries the
> attribute — so the collections' public `trusted function`s keep compiling; the
> call-site `trusted call` syntax stays the §12 open decision. Applied in the
> standard library to `IoWriteRegion.commit`/`as_raw_parts`,
> `IoBufferMut.spare_capacity`, and to the `Array`/`String`/`StringSlice`/`Rc`/
> `Layout`/`IoWriteRegion` aggregates.
>
> **Revision:** 8 (frozen) — rev 8 states the unit of each raw count operation: `raw_copy`/`raw_move` count **bytes** (`memcpy`/`memmove`), `raw_offset` and `raw_slice_from_parts` count **elements** of `T`; a clarification with no rule change (CHANGELOG 2026-10-08); rev 7 implements `address_of` on a projected place — a field path (`x.a`, `x.a.b`) or an indexed element (`s[i]`) — so a projection is the address of the place, not of a materialized copy (this is what Phase 50 §6.3.3's bounded sub-view needs; its `io_subview` now uses the plain spelling); no normative rule change — rev 6 reconciles §2/§4's old `raw_ptr_cast`
> spelling with the implemented trusted `Ptr<U>.from_ptr(p)`; no raw cast is
> deferred. rev 5 records an owner/dependency/trigger for each
> frozen deferral and corrects the capability-type design pointer (G09
> disposition; no implementation change). rev 4 renamed the phase from "Narrow
> Unsafe Memory + Pinning" and re-specified it around **`trusted` declarations**
> instead of an `unsafe {}` block
> (`docs/design/trusted-design-alignment.md`), with the address/pinning model of
> `docs/design/address-pinning-relocation.md` (rev 2).

</details>
> **Dependencies:** Phase 38 (metadata), Phase 37 (relocation/construction),
> Phase 16 (owned heap), Phase 15 (Storage Analysis), Phase 12 (Access Analysis)
> **Inputs:** layout, type properties, storage/access analyses
> **Outputs:** `trusted` declarations; explicit `raw_*`/`*_unchecked` operations;
> invariant-carrying types (`Ptr<T>`, `NonNull<T>`, `Layout`, `AlignedPtr<T,N>`);
> `Pinned<T>` / `pin` / `unpin`; trusted-code diagnostics/reporting.
> **Estimate:** 8–12 weeks

---

## 1. Objective

Provide low-level capability **without a broad lexical "safety off" mode**.
TypedNative does not have `unsafe { … }`: it has narrowly scoped **`trusted`
declarations** whose implementation assumes specific compiler-unprovable
invariants, explicit **`raw_*`/`*_unchecked`** operations that look low-level,
and **invariant-carrying types** that move proof obligations out of ordinary
code. A `trusted` declaration is an audit boundary, not a type-system bypass.

The phase also delivers **pinning**: a value/storage state in which a live value's
physical address must be preserved.

---

## 2. Scope

**In scope**
<a id="P40.2.1"></a>
- `trusted function` / `trusted method` declarations (a `trusted` keyword).
- The **`@trusted_access`** declaration attribute: on a function/method the
  declaration may only be called from `trusted` code (**E4009**); on a struct,
  construction and field writes outside the defining module and outside
  `trusted` are **E4009** (reads stay free). It is effective on an interface
  method declaration as well as on its implementation.
- Explicit raw operations: `raw_read`, `raw_write`, `raw_offset`, `raw_copy`,
  `raw_move`, `raw_slice_from_parts`, and address inspection. Trusted pointer
  re-typing is `Ptr<U>.from_ptr(p)`; it does not grant safe dereference.
- Explicit unchecked operations: `get_unchecked`, `from_ptr_unchecked`,
  `assume_aligned` (each documents its exact proof obligation).
<a id="P40.4.17"></a>
- Invariant-carrying types: `Ptr<T>`, `NonNull<T>`, `Layout`, `AlignedPtr<T,N>`,
  `ValidHandle`, `Initialized<T>`, `MappedMemory<T>`.
- Optional future `requires <condition>` contract syntax (open; see §12).
- Trusted-code reporting/policy tooling (`--trusted-report`, `--deny-trusted`,
  `--trusted-budget N`, `tn lint trusted`).
- `Pinned<T>` / `pin(move value)` / `pin(T(…))` / `unpin(move pinned)` with the
  `FixedAddress` / `FixedAfterPin` structural rules (Phase 36/37).
- Integration with Storage Analysis (pinned/fixed-address storage is stable
  address; final storage chosen **before** pin establishment) and with Phase 37
  relocation (pinned and `@fixed_address` values are never relocated).

**Out of scope**
- `unsafe { … }` and `trusted { … }` blocks (no broad lexical modes).
- Arbitrary disabling of type checking; `trusted` keeps all ordinary checks.
- A public `Unpin` trait (the `can_unpin(T)` query is structural).
- Compiler-understood generalized effects (design §57).

---

## 3. Data model

<a id="P40.4.16"></a>
<a id="P40.4.18"></a>
```text
trusted fn F(…) -> R            // audit boundary; ordinary typing still applies
Ptr<T>                          // raw pointer
NonNull<T>                      // non-null invariant carried in the type
Layout = { size: usize, align: usize }
AlignedPtr<T, N>                // alignment invariant carried in the type
Pinned<T>                       // nameable handle type; value/storage state: stable physical address
can_unpin(T)                    // structural compiler query (not user-implemented)
```

Each raw/unchecked primitive defines: preconditions, postconditions, ownership
effects, lifetime effects, alignment requirements, alias requirements, and the
source state after the call (`raw_move` ⇒ source becomes dead).

---

## 4. Interfaces

<a id="P40.4.3"></a>
<a id="P40.4.4"></a>
<a id="P40.4.5"></a>
<a id="P40.4.8"></a>
<a id="P40.4.11"></a>
<a id="P40.4.14"></a>
<a id="P40.4.15"></a>
```text
trusted function from_raw_parts<T>(ptr: NonNull<T>, len: usize): Slice<T>

ptr.raw_offset(index) -> Ptr<T>      // index counts ELEMENTS of T
ptr.raw_read() -> T
ptr.raw_write(value)
T.raw_copy(dst, src, count)          // dst, src: usize addresses; count is BYTES (u64); memcpy
T.raw_move(dst, src, count)          // dst, src: usize addresses; count is BYTES (u64); memmove; source becomes dead
raw_slice_from_parts(ptr, len) -> Slice<T>   // len counts ELEMENTS of T
Ptr<U>.from_ptr(ptr) -> Ptr<U>       // trusted re-typing; preserves address
ptr.address() -> usize
slice.get_unchecked(index) -> T      // requires index < slice.len
NonNull.from_ptr_unchecked(ptr)      // requires ptr != null
assume_aligned(ptr, N) -> AlignedPtr<T, N>   // N: constant positive power of two (E4003); requires address(ptr) % N == 0

pin(move value) -> Pinned<T>         // requires T.Movable
pin(T(…)) -> Pinned<T>               // direct construction in stable storage
unpin(move pinned) -> T              // forbidden when FixedAfterPin
```

**Postconditions**
<a id="P40.4.1"></a>
<a id="P40.4.2"></a>
- `raw_*`/`unchecked` operations are only valid inside a `trusted` boundary
  (or at a `trusted` call site); outside, they are E4001/E4002.
- A declaration carrying **`@trusted_access`** may only be **called** from a
  `trusted` boundary; outside, it is **E4009**. A struct carrying it may only be
  **constructed** and have a field **written** inside its defining module or in
  a `trusted` boundary; outside, either is **E4009**. Reading a field is not
  restricted. The attribute on an interface method declaration has the same
  effect on a call resolved through the interface. The attribute is distinct
  from the `trusted` keyword: a `trusted function` is an implementation boundary
  that remains callable from ordinary code unless it also carries
  `@trusted_access`.
- **Conformance preserves the trust boundary (rev15–17).** An `implements` declaration is
  E4009 when an unprotected interface slot would use a concrete method requiring
  trusted access, including a recognized destructor. Identify both slot and implementation
  in the diagnostic. This applies to required and default slots, every inherited slot
  (even one shadowed by a protected derived declaration), and reuse of an existing method,
  not only newly written bodies. A protected slot may use a less restricted
  implementation. No user-interface name receives special treatment.
  Without a concrete override, a potentially selected protected default of the same name
  anywhere in the type's implemented interface ancestry also makes an unprotected slot
  E4009. A concrete less restricted override is permitted and settles this compatibility
  check. This rule constrains trust exposure without defining default-dispatch ordering.
- `trusted` does not bypass `read`/`write`/`move`; raw access that violates them
  must be explicit.
- `trusted` does not allow use-after-move/double-drop/double-free through
  ordinary typed operations.
- After `pin`, the value cannot be physically relocated; `read`/`write` still
  follow Access Analysis. Pinning is **not** immutability.
<a id="P40.4.6"></a>
- `pin(move v)` requires `T.Movable`; `pin(T(…))` constructs directly in stable
  storage (no live temporary) and is the route for `@fixed_address` types.
<a id="P40.4.7"></a>
- `unpin` is forbidden after pinning when `T.FixedAfterPin` (the structural
  property, not only the value type's own `@fixed_after_pin` attribute); a
  `@fixed_address` live value can never become freely movable.

---

## 5. Algorithm

1. Parse/AST: add the `trusted` keyword on function/method declarations; add
   `raw_*`/`*_unchecked` operations and `Ptr`/`NonNull`/`Layout`/`AlignedPtr`.
2. Typing: `trusted` keeps ordinary inference, arity, generic constraints,
   read/write/move, ownership, drop, control flow, return types, and layout
   checks. Only the documented proof obligations are assumed.
3. Enforce the boundary: raw/unchecked operations outside a trusted context, or
   without the corresponding proof, produce E4001/E4002/E4003/E4004.
4. Lower raw operations to backend primitives on C and LLVM with documented
   alignment/volatility behavior; `assume_aligned` may also inform the optimizer
   (nothing beyond the stated contract).
<a id="P40.5.1"></a>
5. Pinning: model the construction lifecycle (Uninitialized → Initializing →
   Live → Moved/Dropped). Select final stable storage (Stack+Local+Stable,
   Heap+Owned/Region/Traced+Stable) **before** establishing the pin; reject
   promotion-after-pin. `pin(move v)` relocates a live movable value first;
   `pin(T(…))` constructs in place.
<a id="P40.5.2"></a>
6. Drop: whole-object `drop` runs only for `Live` values; recoverable partial
   initialization destroys only initialized fields in reverse order; panic is
   abort in v1 (no user-visible unwind path).
<a id="P40.8.4"></a>
7. Tooling: implement `--trusted-report`/`--deny-trusted`/`--trusted-budget`
   and `tn lint trusted`, and (optionally) debug-mode validation of `get_unchecked`/
   `assume_aligned`/`raw_slice_from_parts` assumptions.

---

## 6. Invariants

1. No broad `unsafe { … }` or `trusted { … }` lexical mode exists.
2. `trusted` does not disable ordinary type checking.
3. `trusted` does not automatically bypass `read`/`write`/`move`.
4. Raw operations remain syntactically explicit; invariants are carried by types
   whenever practical (prove/assume once, reuse safely).
5. Every unchecked/raw operation documents its exact proof obligation.
6. Pinning is a value/storage property; a pinned value is never relocated and
   `pin`/`unpin` respect `FixedAddress`/`FixedAfterPin`.
7. Pinning does not imply immutability; `read`/`write` still apply.
8. Final stable storage is chosen before pin establishment; a pinned object is
   never later promoted by relocation.
<a id="P40.6.1"></a>
9. Trusted/raw operations do not silently revoke pin/fixed-address guarantees.
10. Type erasure prefers generated safe operations; relocation prefers
    `Movable`/`TriviallyRelocatable` before raw copying.
11. Application code (ECS systems, SIMD users) should not require `trusted`.

---

## 7. Diagnostics

<a id="P40.7.1"></a>
<a id="P40.7.2"></a>
<a id="P40.7.3"></a>
<a id="P40.7.4"></a>
<a id="P40.7.5"></a>
<a id="P40.7.6"></a>
<a id="P40.7.7"></a>
<a id="P40.7.8"></a>
<a id="P40.4.9"></a>
<a id="P40.4.10"></a>
<a id="P40.4.12"></a>
<a id="P40.4.13"></a>
| Code | Meaning |
|---|---|
| E4001 | raw operation outside a `trusted` boundary |
| E4002 | unchecked operation requires a trusted proof |
| E4003 | trusted precondition not proven |
| E4004 | invalid trusted conversion |
| E4005 | trusted operation violates a known invariant |
| E4006 | pinned value cannot be relocated |
| E4007 | raw pointer operation requires a valid layout |
| E4008 | overlapping raw move/copy not allowed |
| E4009 | trusted call missing explicit acknowledgment (a `@trusted_access` declaration called, or a `@trusted_access` struct constructed/field-written, outside its defining module and outside `trusted`) |
| E4010 | `@fixed_address` live value cannot be moved/relocated (Phase 37/40) |
| E4011 | `unpin` forbidden for a `FixedAfterPin` type |
| E4012 | the address of a stack local would escape its function (`return address_of(x)`, rev 12; also through `+`/`-`/`|`/`^` and a local assigned such an address, rev 13); select stable storage (global, `static let`, `managed`, class) or reject |
| E4013 | `trusted` declaration rejected by `--deny-trusted` |
| E4014 | `trusted` declaration budget (`--trusted-budget N`) exceeded |
| E4015 | unknown or missing lint name (`tn lint`; the names are `trusted` and, since Phase 51 rev 18, `context`) |

---

## 8. Test plan

<a id="P40.8.1"></a>
<a id="P40.8.3"></a>
| Category | Cases |
|---|---|
| run-pass | trusted `get_unchecked` + safe checked wrapper; a small `Vec`-like structure on the primitives; `pin` a value and observe a stable address; `pin(T(…))` direct pinned construction |
| compile-fail | E4001 raw op outside `trusted`; E4002/E4003 proofs; E4006 relocation of pinned; E4011/E4012 |
| unit | `Layout` alignment honored; `raw_slice_from_parts` round-trip; `assume_aligned` contract |
| tooling | `--trusted-report` lists trusted declarations; `--deny-trusted` fails a project containing them; `--trusted-budget` budget accounting |

---

## 9. Acceptance (DoD)

1. The trusted primitives support `Vec`/`HashMap`/`Arena`/`SmallVec` and ECS
   column internals without any broad unsafe mode.
2. `Pinned<T>`/`pin`/`unpin` prevent relocation while allowing normal access, and
   respect `FixedAddress`/`FixedAfterPin`.
3. Ordinary application code needs no `trusted`; trusted code is small, auditable,
   and reportable.
<a id="P40.8.2"></a>
4. Differential tests agree across C and LLVM for every raw operation.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Trusted scope creep | Fixed primitive list; audit boundary at declarations; trusted-code budget/report. |
| Pinning vs. relocation rules | Final storage chosen before pin; pinned/fixed-address ⇒ relocation rejected (Phase 37). |
| Backend divergence | Differential tests for all raw operations. |
| Assumption abuse | Explicit obligations; debug-mode validation where practical. |

---

## 11. Frozen decisions

1. There is no `unsafe {}` and no `trusted {}` block; trust is a declaration-level
   audit boundary.
2. `trusted` preserves ordinary type checking and Access/ownership semantics.
3. Raw/unchecked operations are explicit and carry documented proof obligations.
4. Invariants should be carried by types (`NonNull`, `AlignedPtr`, `Pinned`, …).
5. Pinning is a value/storage state; pinned values cannot be relocated. Pinning
   does not imply immutability.
6. `@fixed_address` values are constructed in place; live fixed-address values
   are never moved/relocated.
7. `@fixed_after_pin` makes a pin permanent; no public `Unpin` trait.
8. Trusted code is part of the auditable TCB and must be reportable.
9. Frozen deferrals (rev 4; owner/dependency/trigger recorded rev 5):
   `AlignedPtr<T,N>` (landed with const generics: `assume_aligned` returns it, Phase 54 §2.11), `Layout` aggregate
   (landed as the `alloc` struct `{ size, align }`, Phase 50; `T.Size`/`T.Align` remain the layout
   queries), `ValidHandle`/`Initialized<T>`/`MappedMemory<T>` (owner
   **Phase 40** against `trusted-design-alignment.md` §10 invariant-carrying
   types / §30 capability-based APIs: selective use, not universal), `E4009`
   (owner **Phase 40**; dependency: open `trusted call` syntax), `E4012`
   (emitted since rev 12 for the address of a frame local returned from its function; `pin` itself always uses escaping stable storage), and debug-mode
   contract validation (owner **Phase 40**; optional in §5.7).

---

## 12. Open decisions

- Exact `trusted call` syntax and whether `requires <condition>` contracts land
  in this phase or later. (The acknowledgment E4009 requires is the
  **`@trusted_access`** declaration attribute, rev 9; the *call-site* spelling
  that would name the obligation remains open.)
- `trusted module` syntax (module-level audit boundary).
- Capability-based APIs (`RawMemory`, `ForeignMemory`, `MappedGpuMemory`) —
  selective use, not universal.
- **Resolved (rev 10):** `Pinned<T>` is a **distinct, nameable compiler type**
  (`TyKind::Pinned`) that denotes the pinned value/storage state — the handle
  type, not merely an annotation. It may appear in a type position
  (`write p: Pinned<Node>`); `pin` returns it and `Pinned::get` borrows `T`.
- Exact initial alignment/checking intrinsic set.
