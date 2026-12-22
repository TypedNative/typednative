# Phase 37 — Relocation & Generated Type Operations

> **Revision:** 11 · **Spec:** frozen
> **Implementation status:** Done (with recorded deferrals) — detalhes e histórico: [`docs/status/phase-37.md`](../status/phase-37.md)

<!-- revision-notes -->
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 11 (frozen) — rev 11 (A37-04): **E3702** is retired. Its precondition, that the analyses see the operands of `MemCopy`/`Relocate`, is met (`cfg::narrow_rvalue_operands` is `mir::walk::rvalue_operands`, A37-01), and the condition it named — a trivially relocated value still owned at its source — has no reachable form: `relocate` consumes its source, so using it afterwards is **E0801**, relocating it again in a loop is **E0803**, a relocation on one branch leaves a maybe-moved source that its drop flag drops exactly once on each path, and `mir_drops::verify` reports any double drop that could still slip through as the internal **E0903**. Tests `tests/typepack/relocate_use_after_e0801.tn`, `relocate_in_loop_e0803.tn`, `relocate_conditional_drops_once.tn` and the existing `relocate_drop_no_source_drop.tn`. `relocate_range`/`move_range` over raw memory stay the `trusted` caller's responsibility, bounded by E3701/E4101 for non-movable elements. No behaviour change.
>
> **Revision:** 10 (frozen) — rev 10 aligns §3/§4/§7/§8 with the code (A37-05). `TypeOps<T>` and `generated_drop/move/relocate` are conceptual: drop and move glue is emitted per type by the backends from `derive_relocation` (`ty::meta`), and no `TypeOps` value exists. **E3702** and **E3703** have no emitter (reserved; E3702 waits for the analyses to see `MemCopy` operands, A37-04, still open). **E3704** is reported as **E4101** (Phase 41, `relocate_range` of a non-movable element); `move_range` and a direct relocation stay **E3701**. The `@fixed_after_pin` pseudocode of §5 already carried the rev 7/9 rules. No behaviour change.
>
> **Revision:** 9 (frozen) — rev 9 resolves A37-08: the pre-pin `Movable` of a
> `@fixed_after_pin` type follows the inline representation, not a custom move;
> `TriviallyRelocatable=false`, and a post-pin relocation requires a valid custom
> move (design §15/§38). No code change; A37-09 records the `@fixed_address`
> component edge the derivation still misses.
>
> **Revision:** 8 (frozen) — rev 8 applies P37.6.4 to `@fixed_after_pin`: a
> `Slice`/`OwnedSlice` descriptor does not inherit an element's `@fixed_after_pin`
> (the elements do not move with the descriptor; A37-07). Inline containers keep the
> property. No other rule changed.
>
> **Revision:** 7 (frozen) — rev 7 combines an enum's relocation properties over
> its per-variant payload types (`layout::enum_payload_tys`) instead of the
> empty `type_fields_of`, so an enum whose payload holds a `@fixed_address` /
> `@fixed_after_pin` field matches the equivalent struct, and both backends now
> emit tag-dispatching `tn_move_<T>` glue for a movable non-trivial enum (G21;
> no diagnostic or status change). rev 6 records an owner/dependency/trigger for each
> frozen deferral (G09 disposition; no implementation change). rev 5 makes the
> generated per-element range helper
> **overlap-safe** (memmove semantics: backward when the destination is above the
> source, forward otherwise) in both backends. rev 4 adds element-aware range
> relocation and completes the generated move glue's representation coverage.
> `T.move_range`/`T.relocate_range` now select by element type — bulk `memmove`
> for `TriviallyRelocatable(T)`, a generated per-element `tn_move_range_<T>` loop
> calling the `tn_move_<T>` helper for `Movable ∧ ¬TriviallyRelocatable(T)`, and
> rejection of `NonMovable` elements (`move_range` → **E3701**; the Phase 41
> surface keeps `relocate_range` → **E4101**). An access-qualified pack element
> (`TyKind::PackElement`, ABI-equal to its inner type) now recursively moves its
> wrapped element with that element's own glue in both backends. rev 3 adds the
> generated per-type move glue and routes the `relocate(x)` intrinsic through it
> (design §38): a `Movable` but non-`TriviallyRelocatable` value moves field-wise
> (bytewise for trivially-relocatable components, recursively for non-trivial
> movable ones), while trivially-relocatable types lower to `memmove`; non-movable
> types remain **E3701**. rev 2 adopts the 2026-09-17 model: construction, ownership move, and
> physical relocation are **three distinct operations**
> (`docs/design/address-pinning-relocation.md` §3–§6, §38); the derivation adds
> `Copyable`/`FixedAddress`/`FixedAfterPin` and a custom-move rule; `@fixed_address`
> values are constructed in place (destination passing) and are never relocated.
> TODO semantics unchanged for `relocate_range`/glue (Phase 40).

</details>
> **Dependencies:** Phase 36 (properties), Phase 16 (owned heap / drop glue),
> Phase 9 (whole-local move)
> **Inputs:** type properties, `layout_of(T)`, drop glue, MIR
> **Outputs:** `Copyable`/`Movable`/`TriviallyRelocatable`/`FixedAddress`/
> `FixedAfterPin`; move glue; drop-glue integration; `relocate`/`relocate_range`;
> representation-aware derivation; generated `drop<T>`/`move<T>`/`relocate<T>`/
> `copy<T>`; construction lifecycle.
> **Estimate:** 8–12 weeks

---

## 1. Objective

Formalize **physical relocation** independently from semantic ownership moves.
A relocation asks whether a live representation can move from address A to B;
this is distinct from transferring ownership (Phase 9/28). The compiler derives
relocatability from the **physical inline representation**, not merely from
generic parameters, and generates or resolves the corresponding type operations.

---

## 2. Scope

**In scope**
<a id="P37.2.1"></a>

- `TriviallyRelocatable(T)`: `memcpy(dst, src, sizeof(T))` + treat `src` as dead
  is sufficient; no move function required.
- `derive_relocation(T)` per design §29 (authoritative derivation).
- Generated/resolved operations: `drop<T>`, `move<T>`, `relocate<T>`, `copy<T>`.
<a id="P37.2.7"></a>
<a id="P37.2.8"></a>

- `relocate_range<T>` (bulk vs element-by-element vs rejected).
- Move-glue and drop-glue integration (reuse the Phase 16 drop glue).
- Representation-aware rules: heap-backed containers vs inline storage.

**Out of scope**
- Partial/consuming ownership moves (Phase 28) — kept separate.
- Pinning and raw memory (Phase 40).
- Runtime descriptors (Phase 38).

---

## 3. Data model

<a id="P37.2.10"></a>

```text
RelocationInfo = {
    movable: bool,
    trivially_relocatable: bool,
    needs_drop: bool,
    has_custom_move: bool,
    has_custom_relocate: bool,
}

// Conceptual (rev 10): no TypeOps value exists; the backends emit the glue per type.
TypeOps<T> = {
    drop_fn:     Option<fn(*mut T)>,
    move_fn:     Option<fn(dst: *mut T, src: *mut T)>,
    relocate_fn: Option<fn(dst: *mut T, src: *mut T)>,
}
```

---

## 4. Interfaces

```text
derive_relocation(ty) -> RelocationInfo
generated_drop(ty) -> TypeOps.drop_fn
generated_move(ty) -> TypeOps.move_fn
generated_relocate(ty) -> TypeOps.relocate_fn
relocate(dst, src) -> ()
relocate_range(dst, src, count) -> ()
```

**Postconditions**
<a id="P37.4.1"></a>

- `TriviallyRelocatable(T)` ⇒ `Movable(T)` (design §66.14).
- After a trivial relocation of `src`, `src` must not be dropped.
<a id="P37.5.2"></a>

- `@fixed_after_pin` disables automatic trivial relocation after the pin.
<a id="P37.5.1"></a>

- `@fixed_address` ⇒ neither movable nor trivially relocatable.
<a id="P37.9.2"></a>

- A type may be `Movable ∧ TriviallyRelocatable ∧ NeedsDrop` (e.g. a file handle
  whose invariants are address-independent).

---

## 5. Algorithm

`derive_relocation(T)` (design §29):

<a id="P37.5.3"></a>
<a id="P37.5.4"></a>
<a id="P37.5.5"></a>

```text
if @fixed_address:            Movable=false, TriviallyRelocatable=false; return
if @fixed_after_pin:
    TriviallyRelocatable=false
    Movable = (every inline component is Movable)   // pre-pin
    // a post-pin relocation requires a valid custom move
    return
if custom move / relocate:  Movable=true, TriviallyRelocatable=false; return
inspect physical inline representation (layout_of(T)):
    if all inline fields TriviallyRelocatable: Movable=true, TR=true
    elif all inline fields Movable:            Movable=true, TR=false
    else:                                      Movable=false, TR=false
```

Generated operations:
<a id="P37.2.2"></a>

- `TriviallyRelocatable` → `relocate` lowers to `memmove`; `relocate_range` bulk.
- `Movable` but non-trivial → per-element `move_fn`.
- `NonMovable` → reject relocating storage.

---

## 6. Invariants

1. `TriviallyRelocatable` ⇒ `Movable`.
<a id="P37.6.2"></a>

2. `NeedsDrop` does not block trivial relocation.
3. Relocatability depends on physical inline representation (design §66.19).
<a id="P37.6.4"></a>

4. Moving a heap-backed container does not move its elements (design §66.20). A
   `Slice`/`OwnedSlice` descriptor therefore does not inherit an element's
   `@fixed_address` or `@fixed_after_pin`; inline containers keep the property.
5. Partial moves and physical relocation are separate systems (design §66.21).
<a id="P37.6.6"></a>

6. No double-drop or use-after-move after relocation.

---

## 7. Diagnostics

<a id="P37.2.3"></a>
<a id="P37.2.6"></a>
<a id="P37.7.1"></a>
<a id="P37.7.2"></a>

| Code | Meaning |
|---|---|
| E3701 | relocation requested for a `NonMovable` type |
| E3702 | retired (rev 11): double ownership of a relocated value is E0801/E0803 at the user level and E0903 in the verifier (A37-04) |
| E3703 | reserved (rev 10): custom `move`/`relocate` declared but invalid for the representation; no emitter |
| E3704 | retired (rev 10): `relocate_range` on a non-movable element type is **E4101** (Phase 41) |

---

## 8. Test plan

<a id="P37.2.11"></a>

| Category | Cases |
|---|---|
| run-pass | `Vec<T>` (heap-backed) relocates its object without moving elements; `SmallVec<T,4>` depends on `T` |
| compile-fail | E3701 non-movable relocation; E4101 `relocate_range` of a non-movable element (E3703 reserved) |
| unit | `derive_relocation` table incl. `@fixed_after_pin`, `@fixed_address`, custom move |
| run-pass | `FileHandle { drop }` is `Movable ∧ TriviallyRelocatable ∧ NeedsDrop`; no double-drop |

---

## 9. Acceptance (DoD)

1. `derive_relocation` matches the design table.
2. `relocate`/`relocate_range` lower to `memmove` for trivial types and
   per-element move otherwise.
3. Non-movable types are rejected from relocating storage.
4. No double-drop / use-after-move under relocation.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Representation-aware derivation complexity | Derive from `layout_of(T)` inline fields only; document heap-backed exception. |
| Over-permissive trivial relocation | Require `@fixed_address`/custom-move overrides to win. |
| Drop/move glue duplication | Reuse Phase 16 drop glue; generate move glue beside it. |

---

## 11. Frozen decisions

1. Semantic move and physical relocation are separate (design §66.21).
2. `TriviallyRelocatable` ⇒ `Movable` (design §66.14).
3. `NeedsDrop` is independent from trivial relocation (design §66.13).
4. `@fixed_after_pin` disables automatic trivial relocation after the pin
   (design §66.15).
5. `@fixed_address` ⇒ not movable and not trivially relocatable (design §66.17).
6. Relocatability is derived from physical inline representation (design §66.19).

---

## 12. Open decisions

- Surface syntax for custom `move`/`relocate` (if any).
- Whether `copy<T>` is a separate op or only for `Copy` types.
- Default `relocate_range` strategy selection criteria.
- Interaction with `Drop` flags from Phase 28.
