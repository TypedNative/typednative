# Phase 39 — Tuple Packs + Distinct Types + Zero-Sized Types

> **Revision:** 6 · **Spec:** frozen
> **Implementation status:** Done — detalhes e histórico: [`docs/status/phase-39.md`](../status/phase-39.md)

<!-- revision-notes -->
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 6 (frozen) — rev 6 aligns Phase 39 with the code (A39-04, A39-07). `items: (Ts...)` is not a tuple-of-pack form (parentheses group, so it is **E3502**); the working forms are `(i32, Ts...)` and `Query<…>`-derived tuples. The `distinct` diagnostics now spell the forms `T.distinct(x)` and `x.underlying()` instead of the removed `distinct::<T>`. **E3901** is the destructuring-arity error for every tuple pattern (`let`, `match` arm, `for`) and for a tuple pattern against a value that is not a tuple; tests `tuple_arity_match_e3901.tn`, `tuple_arity_for_e3901.tn`, `tuple_pattern_non_tuple_e3901.tn`, `tuple_pattern_non_tuple_match_e3901.tn`. Only message text changed in the compiler.
>
> **Revision:** 5 (frozen) - rev 5 documents **E3902** as the family of `distinct` conversion errors (A52-04): a `distinct` assigned to or from its base or another `distinct` without an explicit conversion, and `distinct::<T>`/`underlying()` applied to a type with no such representation (a non-`distinct` type, or an enum that is not a fieldless `@repr` enum). No behaviour changed.
>
> **Revision:** 4 (frozen) — rev 4 resolves A39-02: operators on a `distinct` value.
> Arithmetic, bitwise and unary operators are not defined (E0301); `==`, `!=` and ordering
> are defined between two values of the same `distinct` type and yield `bool`; a different
> `distinct` type, or the base type, on the other side is E0301. No behaviour changed.

> **Revision:** 3 (frozen) — rev 3 resolves A39-08 (owner option A): a `read`/`write`
> tuple element is constructed only from an rvalue; naming a place remains **E0301**.
> A `move` element still consumes the place. Option B (a borrow element) would need a
> tuple region, an escape rule, a `Ref` element in MIR and a pointer representation in
> codegen; A39-08 stays design-open. No other rule changed.
>
> **Revision:** 2 (frozen) — rev 2 adds `for (p, v) of` destructuring and
> completes the phase.

</details>
> **Dependencies:** Phase 38 (metadata), Phase 35 (type packs)
> **Inputs:** type packs, tuples, type identity
> **Outputs:** variadic tuples, tuple-pack expansion, destructuring, `distinct`
> strong types, zero-sized types.
> **Estimate:** 6–9 weeks

---

## 1. Objective

Improve library ergonomics once the generic metadata infrastructure is stable:
variadic **tuple packs** (so `Query<...>` produces a tuple item type),
**distinct** strong types, and **zero-sized types** (ideal for tag components).

---

## 2. Scope

**In scope**
- Variadic tuples and tuple-pack expansion: `Query<...>` → `(read Position,
  write Velocity, read Health)` item type.
<a id="P39.5.1"></a>
<a id="P39.5.2"></a>
<a id="P39.5.3"></a>
- Destructuring in `for`/`let`/patterns: `for (p, v, h) of query { … }`.
- `distinct Name = T`: ABI-equal to `T`, type-distinct from `T` and from other
  distinct types.
- Zero-sized types (ZSTs): `struct Player {}` has `TypeId`, attributes,
  interfaces, and identity but may require no per-instance storage.

**Out of scope**
- Compiler-owned `Query`/`Entity`/etc. (ECS stays a library).
- Unsafe memory / pinning (Phase 40).
- Full variadic generics beyond tuple construction/expansion.

---

## 3. Data model

```text
TuplePack = List<TyId>                 // with optional access qualifiers
DistinctType = { name: Symbol, base: TyId }
Zst = TyId with layout_of(ty).size == 0
```

---

## 4. Interfaces

<a id="P39.4.1"></a>
```text
expand_tuple_pack(pack) -> List<TyId>
tuple_of(pack) -> TyId
distinct_type(name, base) -> TyId     // ABI = base, identity = distinct
layout_of(distinct) == layout_of(base)
```

**Postconditions**
<a id="P39.3.1"></a>
- A tuple generated from a pack preserves element order and access qualifiers.
- A `read`/`write` element is constructed only from an rvalue; naming a place is
  **E0301**. A `move` element consumes the place. (A tuple value has no borrow
  region; A39-08.)
- `distinct` is ABI-identical to its base but not interchangeable in the type
  system.
<a id="P39.2.4"></a>
- Operators on a `distinct` value (A39-02): arithmetic, bitwise and unary operators
  are **not defined** (E0301; use `underlying()` and re-wrap with `Name.distinct(...)`).
  `==`, `!=`, `<`, `<=`, `>`, `>=` are defined between two values of the **same**
  `distinct` type, compare as the base type does, and yield `bool`. Mixing two
  `distinct` types, or a `distinct` value and its base type, is E0301.
- A ZST has a `TypeId`, attributes, and interfaces, and needs no per-instance
  bytes (size 0).

---

## 5. Algorithm

1. **Tuple packs**: expand a type pack into a tuple type at the use site; support
   destructuring patterns.
2. **Distinct**: introduce a nominal identity over a base representation;
   `distinct` values coerce only explicitly; ABI equals the base.
<a id="P39.3.4"></a>
3. **ZST**: allow size-0 structs; ensure `layout_of` returns 0; make array/column
   storage of a ZST zero-sized; preserve identity/attributes/interfaces.

---

## 6. Invariants

<a id="P39.2.1"></a>
1. `distinct Name = T` is ABI-equal to `T` and type-distinct (design §40).
<a id="P39.2.3"></a>
2. `Entity != u64 != ArchetypeId != ComponentId` even when all are `u64`.
<a id="P39.3.3"></a>
3. ZSTs retain identity/attributes/interfaces with zero storage.
4. Tuple-pack expansion preserves order and qualifiers.

---

## 7. Diagnostics

<a id="P39.2.2"></a>
<a id="P39.3.5"></a>
<a id="P39.7.1"></a>
| Code | Meaning |
|---|---|
| E3901 | tuple pattern arity mismatch (`let`, `match` arm, `for`), or a tuple pattern against a non-tuple value (rev 6) |
| E3902 | `distinct` conversion error: assigned to/from its base (or another `distinct`) without an explicit conversion; or `distinct::<T>`/`underlying()` applied to a type with no such representation (rev 5) |
| E3903 | invalid ZST usage (e.g. address-dependent operation on a ZST) |

---

## 8. Test plan

<a id="P39.7.2"></a>
| Category | Cases |
|---|---|
| run-pass | `Query<...>` tuple item; `for (p, v) of query`; `distinct Entity = u64` |
| compile-fail | E3901/E3902 |
| unit | ZST layout is 0; distinct ABI == base |

---

## 9. Acceptance (DoD)

1. Tuple packs expand and destructure.
2. `distinct` is ABI-equal and type-distinct.
3. ZSTs are usable as tag components with zero per-instance storage.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Tuple-pack growth | Reuse Phase 35 packing; keep expansion deterministic. |
| `distinct` conversion ergonomics | Explicit conversion only; document. |
| ZST address semantics | Forbid address-dependent ops on ZSTs. |

---

## 11. Frozen decisions

1. Distinct types are ABI-equal to their base and type-distinct.
2. Zero-sized types retain identity and metadata.
3. Tuple packs preserve order and access qualifiers.
4. ECS remains a library; tuples/packs are general-purpose.

---

## 12. Open decisions

<a id="P39.2.6"></a>
- Whether `distinct` supports explicit conversion syntax or an intrinsic.
- Whether ZSTs may appear in address-sensitive contexts at all.
- Tuple-pack destructuring exhaustiveness rules.
