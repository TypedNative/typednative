# Phase 13 — Loop Access Semantics

> **Revision:** 9 · **Spec:** frozen
> **Implementation status:** Done (with recorded deferrals) — detalhes e histórico: [`docs/status/phase-13.md`](../status/phase-13.md)

<!-- revision-notes -->
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 9 (frozen) — rev 9 (BLK-3 slice 2, 2026-11-19): a `for write` over a **custom** iterator (Phase 24 rev 27, §5.6.3) is not a store-back: the element is a place returned by the iterator's `next`, so it is written in place and no exit path of the body owes a write-back; the collection form holds a write loan on the collection for the whole loop. The store-back of rev 3/4 is unchanged and applies to the builtin `Slice` and fixed-array `for write`; `Range` stays E1301. No code changes meaning. CHANGELOG 2026-11-19.
>
> **Revision:** 8 (frozen) — rev 8 (A13-03, A13-04, A13-06): E1303 and E1302 were already retired in rev 7 (the codes are E2401 and E1101/E1102). The §3/§4 loop model (`CollectionAccess`, `analyze_loop_access`) is conceptual: loops are checked by the general access mechanism of Phase 12 plus `for` lowering, and `mir_loops::LoopInfo` is the Phase 34 vectorisation model, unrelated to it. No behaviour change.
>
> **Revision:** 7 (frozen) — rev 7 names the codes actually emitted (CR-analyses-14): struct `for...in` is rejected with **E2401**, Phase 24's iteration-protocol code, not the E1303 this phase listed (never emitted, retired), and a `for write` conflict is reported as **E1101/E1102** by the shared Phase 12 mechanism, which invariant 5 already required — the E1302 row is retired too. §5.5, §7, §8 and the DoD follow. No rule of the analysis changed; the diagnostic table now describes what the compiler reports.
>
> **Revision:** 6 (frozen) — rev 6 (A11-04) makes a loop-carried access region the set of program points at which its binding is live (`{ p : h ∈ live(p) }`, Phase 11 P11.5.1, plus the definition point), not the set of blocks: the block set of rev 2 stays only as the fallback of a closure-extended region (union). rev 5 states that the parenthesized-condition rule (phase 01 rule 8, E0014) applies to conditions only: `for x of xs` and `for write x of xs` have no condition and are written without parentheses (S05). rev 4 runs the `for write ... of` element
> **store-back on every exit of the body** — the normal end, a `continue`, a
> `break`, a `return`, and the `try ... else`/`?` residual returns — not only at
> the normal end (A13-02; RC-20). The element the body is currently on is
> written back and elements the body never visits stay untouched; the
> per-iteration element and loop-carried collection access regions are
> unchanged. rev 3 lowers `for write ... of` element
> **store-back** (G22; phase-04 rev 3 / phase-06 rev 3), so mutations through a
> `for write` binding update the collection; the per-iteration element and
> loop-carried collection access regions are unchanged. rev 2: a loop-carried
> access region is the set of basic blocks in which its binding is live
> (liveness `live_in`/`live_out`), not a linear interval running past the loop,
> so a completed loop's collection or element access no longer conflicts with a
> later sequential access on the same collection. The conflict matrix is
> unchanged.

</details>
> **Dependencies:** Phase 12, Phase 4
> **Inputs:** MIR bodies containing lowered loops
> **Outputs:** loop-aware access regions; `for write` validation; collection non-consumption guarantees
> **Estimate:** 2 weeks

---

## 1. Objective

Extend access analysis to loops. `for...of` defaults to a `read` element access and never consumes the collection; `for write ... of` requires a genuinely mutable collection with no conflicting aliases; `for...in` iterates indices/keys. `for move` is absent (Phase 25).

---

## 2. Scope

**Surface (rev 5).** The parenthesized-condition rule covers the conditions of `if`, `while` and `match`. The `for` forms have no condition, so `for x of xs` and `for write x of xs` take no parentheses; this is the intended surface, not an inconsistency.

**In scope**
- Per-iteration access regions for loop element/property accesses.
- `for write ... of` validation.
- Non-consumption guarantee for default `for...of`.
- `for...in` index/key semantics.

**Out of scope**
- Custom iterators (Phase 24).
- `for move` (Phase 28).
- Struct field reflection (never; must error).

---

## 3. Data model

<a id="P13.3.1"></a>
```text
LoopAccessKind = ElementRead | ElementWrite | IndexRead

CollectionAccess = {
  collection: CanonicalPlace,
  kind: LoopAccessKind,
  element_region: AccessRegion,     // points inside the loop body for one element
  loop_header: BlockId
}
```

<a id="P13.3.2"></a>
`ReadElement(collection, index)` and `Len(collection)` are the MIR primitives produced by Phase 4 lowering.

---

## 4. Interfaces

<a id="P13.4.1"></a>
```text
analyze_loop_access(body, regions) -> { collection_accesses, conflicts }
```

**Postconditions**
<a id="P13.4.2"></a>
- The collection itself is never moved by a default `for...of`/`for...in`.
- A `for write` element access is validated against the collection's mutability and existing aliases.
- Loop-carried effects on the collection are summarized as a region covering the loop body.

---

## 5. Algorithm

### 5.1 Identify collection accesses
Scan loop bodies for `ReadElement(collection, index)`:
```text
for each such occurrence:
    kind = ElementRead  if the surrounding for had access None/Read
           ElementWrite if the surrounding for had access Write
```
<a id="P13.5.1"></a>
Map back to the `for` construct using the lowering metadata (HIR attaches the loop's access to the inserted `ReadElement`).

<a id="P13.5.2a"></a>
<a id="P13.5.2b"></a>
<a id="P13.5.2c"></a>
<a id="P13.5.2d"></a>
### 5.2 Iteration semantics
```text
for...of (default):
    element access is read-only
    collection is NOT moved; a live read region covers the loop body per iteration
for write ... of:
    element access is a write region
    requires:
      (a) the collection binding is mutable (owner) OR a write access exists;
      (b) no conflicting access to the same collection is live in the loop body;
      otherwise E1301/E1302
for...in:
    produces the index/key; treated as ElementRead of the index; collection not moved
```

### 5.3 Region construction
<a id="P13.5.3a"></a>
- The element access region is the handle local's live range inside the loop body (one iteration), extended across the backedge only if the handle is created once and reused (frozen: the handle is re-created per iteration, so the region is per-iteration).
<a id="P13.5.3b"></a>
- The **collection** access region spans the entire loop (from `Len` to loop exit) because the collection must remain valid throughout iteration.
- If the collection is also accessed elsewhere during the loop (e.g., `ReadElement` plus a direct `WriteAccess`), Phase 12's pairwise check runs with these regions and reports conflicts.
<a id="P13.5.3c"></a>
- **Representation (rev 6).** Because a loop-carried access region wraps the back edge, a single linear `[start, end]` program-point interval cannot represent it without extending past the loop exit. A loop-carried region is therefore the set of program points at which its binding is live (Phase 11 P11.5.1, from the backward dataflow over the CFG with back-edges to a fixpoint), plus the binding's definition point. Two loop-carried regions overlap iff they share a point; a loop-carried region and a linear region overlap iff the linear region contains one of its points. The collection region thus ends at loop exit and never conflicts with an access of a later sequential loop; a conflicting access inside the loop body shares a live point and is still reported by the Phase 12 matrix (§5.4). A point after which the binding is dead (for example after its last use and before a `break`) is not in the region (A11-04). **rev 2 (superseded for the representation, kept for the rule):** the block set in which the binding is live. It remains only as the conservative fallback when a closure captures the binding and extends the region: the region is then the union of the block set, the blocks of the point set, and the blocks spanned by the extension (A11-04, rev 6).

### 5.4 Mutation of the collection during iteration
<a id="P13.5.4a"></a>
Writing to the collection (not an element) while a default `for...of` is active is a `Write` vs `Read` conflict → E1101 through the general mechanism. If a `write` element access exists and a conflicting collection access is live, E1302.

<a id="P13.5.4b"></a>
**rev 9 (BLK-3 slice 2).** The store-back below belongs to the builtin collections. A `for write` over a custom iterator (Phase 24 rev 27) binds the element as a place returned by the iterator's `next`; there is nothing to write back, on any exit.

**rev 3 (G22), rev 4 (A13-02).** The `for write` element binding is a by-value `ReadElement` copy, so the lowering writes it back into the collection (a bounds-checked `Slice` element store, the write counterpart of `ReadElement`). The store-back happens on **every** exit of the body — its normal end, a `continue`, a `break`, a `return`, and the exits through `try … else`/`?` — so no exit path silently discards the mutation of the current element: the element the body is currently on is written back, and elements the body never visited stay untouched. The store-back creates **no** new access region: the element binding is still not a place-access, and the collection's `for write` region is still the binding's loop-carried live-point set (§5.3, rev 6). A `Range` has no element place to store into, so `for write` over a `Range` is the separate open case A13-01, not an exception to this rule.

<a id="P13.5.5"></a>
### 5.5 `for...in` on structs
<a id="P13.5.5b"></a>
`for field in user` where `user` is a struct is rejected because struct fields are not enumerable: the collection type must be `Array`, `Slice`, or `Range` for `for...in` in the MVP. **The diagnostic is Phase 24's E2401** ("type is not iterable (missing/builtin protocol)", P24 §7), which the checker reports at the `for` collection; this phase contributes the rule, not the code (rev 7, CR-analyses-14: the table used to name E1303, which is emitted nowhere and is retired).

<a id="P13.5.6"></a>
### 5.6 `for move`
Not lowered at all (frontend E0010); there is nothing to analyze.

---

## 6. Invariants

1. Default `for...of`/`for...in` never moves the collection.
2. `for write ... of` requires a genuine mutable access and no conflicting live access.
3. `for...in` never implies reflection; structs are rejected with **E2401** (rev 7).
<a id="P13.6.4"></a>
4. Collection access regions cover the whole loop; element regions cover the body.
<a id="P13.6.5"></a>
5. Conflicts are reported by the Phase 12 mechanism, not by special cases that hide them.

---

## 7. Diagnostics

| Code | Meaning |
|---|---|
| E1301 | `for write` without mutable access to the collection |
| E1101/E1102 | conflicting access with a `for write` element/collection access — reported by the **Phase 12 mechanism** (invariant 5), not a loop-specific code; the E1302 this table used to list is retired and emitted nowhere (rev 7) |
| E2401 | `for...in` on a non-iterable (e.g., struct) type — Phase 24's iteration-protocol code, reported at the `for` collection (rev 7) |

---

## 8. Test plan

<a id="P13.8.1"></a>
<a id="P13.8.2"></a>
<a id="P13.8.3"></a>
| Category | Cases |
|---|---|
| run-pass | `for value of values` then use `values` (not consumed) |
| run-pass | `for write value of values { value.field = ... }` |
| run-pass | `for index in values` yields indices |
| compile-fail | struct `for field in user` → E2401 (`tests/access/for_in_struct.tn`) |
| compile-fail | `for write` over an immutable collection → E1301; an aliased one → E1101/E1102 |
| compile-fail | mutate the collection inside a default `for...of` → E1101 |
| mir-check | element region per iteration; collection region spans the loop |

---

## 9. Acceptance (DoD)

1. All design §53 loop cases behave as specified.
2. Struct `for...in` fails with **E2401** (Phase 24's iteration-protocol code; rev 7).
3. `for...of` non-consumption verified with a use of the collection after the loop.
4. Loop conflicts are reported by the shared Phase 12 machinery.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Region precision across iterations | Frozen per-iteration element handles + collection-spanning region. |
| Confusing element vs collection mutation | Separate canonical places; tests for each. |
| Custom iterables creeping in | Explicitly Phase 24; only builtins here. |

---

## 11. Frozen decisions

1. Element access is per-iteration; collection access spans the loop.
2. Default loop access is `read` and never consumes.
3. `for write` requires mutable, unaliased collection access.
4. Only `Array`, `Slice`, `Range` are iterable in the MVP.
5. Struct `for...in` is an error.

## 12. Open decisions

- Key iteration for future `Map` (post-MVP).
- Custom iteration protocol (Phase 24).
