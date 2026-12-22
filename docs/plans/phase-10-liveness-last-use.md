# Phase 10 — Liveness / Last-use

> **Revision:** 2 · **Spec:** frozen
> **Implementation status:** Done — detalhes e histórico: [`docs/status/phase-10.md`](../status/phase-10.md)

> **Revision:** 2 (frozen) — rev 2 (A10-04): `place_storage_markers` does not exist and no pass produces `StorageLive`/`StorageDead`. The variants are declared in `mir::Stmt` and every analysis and the verifier accept them, but liveness (`last_use`, `first_def`, `loop_carried`) is the only output of this phase; scope ends come from `LocalDecl::scope` (Phase 16). The "one `StorageLive`/`StorageDead` per local" invariants and the mir-check rows describe the intended marker pass, which is deferred until a consumer needs the markers. No behaviour change.
> **Dependencies:** Phase 9
> **Inputs:** MIR bodies
> **Outputs:** liveness sets, last-use points, precise `StorageLive`/`StorageDead` placement
> **Estimate:** 1–2 weeks

---

## 1. Objective

Compute where each local is live and where its **last use** occurs. This is the foundation for non-lexical lifetimes (Phase 11) and for precise storage live/dead ranges. The analysis must be correct in the presence of loops and multiple predecessors.

---

## 2. Scope

**In scope**
- Use/def extraction from MIR places.
- Backward liveness fixpoint.
- Last-use computation.
- Re-placement of storage markers.

**Out of scope**
- Access-region computation (Phase 11) — though this phase produces the liveness primitives Phase 11 consumes.
- Dead-code elimination (Phase 29).

---

## 3. Data model

<a id="P10.3.1"></a>
```text
BitSet = fixed-size bitvector indexed by LocalId

Liveness = {
  live_in:  Map<BlockId, BitSet>,
  live_out: Map<BlockId, BitSet>,
  use:      Map<BlockId, BitSet>,     // upward-exposed uses
  def:      Map<BlockId, BitSet>,     // definitions
  last_use: Map<LocalId, (BlockId, stmt_index)>,   // final use before redefinition
  dead_on_exit: Set<LocalId>
}
```

### Use/def semantics
<a id="P10.3.2"></a>
- A **use** of a place `{local, proj}` is a use of `local` (sub-local precision deferred).
<a id="P10.3.3"></a>
- A **def** of a local is an assignment to it, `Move` into it, `StorageLive`, or a call destination.
<a id="P10.3.4"></a>
- `Move(src)` counts as a use of `src` and a def of the destination.
- `Ref(place, _)` counts as a use of the place's local.
<a id="P10.3.5"></a>
- Access markers (`ReadAccess`/`WriteAccess`) count as uses of the place local; `EndAccess` does not.

---

## 4. Interfaces

<a id="P10.4.1"></a>
<a id="P10.4.2"></a>
```text
compute_liveness(body) -> Liveness
place_storage_markers(body, liveness) -> body'      // NOT IMPLEMENTED (rev 2): no producer of StorageLive/Dead
```

**Postconditions**
<a id="P10.4.3"></a>
- `live_in[b] = use[b] ∪ (live_out[b] \ def[b])`.
- `live_out[b] = ∪_{s ∈ succ(b)} live_in[s]`.
<a id="P10.4.4"></a>
- Every local has at most one `StorageLive` and one `StorageDead`.
- A local's storage region contains all points where it is live (conservative is allowed but the goal is minimal).

---

## 5. Algorithm

### 5.1 Extraction
<a id="P10.3.6"></a>
Walk statements in order per block:
```text
for each stmt: record uses before defs for that stmt
```
<a id="P10.3.7"></a>
For a block, `use[b]` = locals used before being defined in `b`; `def[b]` = locals defined anywhere in `b`.

<a id="P10.5.2"></a>
### 5.2 Backward fixpoint
```text
live_out[b] = ∅ for all b
repeat until stable (iterate blocks in reverse RPO):
    live_out[b] = ∪ live_in[s] for s in succ(b)
    live_in[b]  = use[b] ∪ (live_out[b] \ def[b])
```
Loops converge because the lattice (sets) is finite and the transfer is monotone.

### 5.3 Last use
<a id="P10.5.3"></a>
For the *purpose of non-lexical access regions*, the last use of a local `l` is the last program point (in execution order) at which `l` is used before it is no longer live. Compute per block in forward order:
```text
last_use[l] = max index i such that l ∈ uses(stmt_i) and l ∉ live_out_after(stmt_i)
```
<a id="P10.5.3b"></a>
Implementation: a backward scan within each block using `live_out` at block end, recording the first (i.e., latest) use encountered where the local is not live afterward.

<a id="P10.5.4"></a>
### 5.4 Storage marker placement
- `StorageLive(l)` placed at the earliest point `l` becomes live (usually its definition or the block entry where it first becomes live).
- `StorageDead(l)` placed immediately after `last_use[l]`.
- If a local is live on a backedge, its `StorageLive` must dominate the backedge (place in the loop preheader or entry).
- Never place `StorageDead` on a path where the local may still be live.

### 5.5 Special cases
- A local never used: no `StorageLive`/`StorageDead` (or both in the entry block for uniformity).
- A local whose live range spans the whole function: `StorageLive` in entry, `StorageDead` before every `Return`.
- Multiple returns: `StorageDead` insertion must handle each exit path; a common approach is a single exit block or per-return marker insertion.

---

## 6. Invariants

1. `live_in`/`live_out` are consistent with the dataflow equations.
2. Every use is within the local's storage range.
3. `StorageDead` never occurs before a use on any path.
4. At most one `StorageLive`/`StorageDead` per local (`StorageDead` may be duplicated per exit path only if the representation allows it; frozen: a single normal exit block, so one each).
<a id="P10.6.5"></a>
5. Deterministic results.

---

## 7. Diagnostics

<a id="P10.7.1"></a>
No user-facing diagnostics. Failures are internal (`E9xxx`). If `StorageDead` would be placed before a use, that is an ICE (analysis bug).

---

## 8. Test plan

<a id="P10.8.1"></a>
<a id="P10.8.2"></a>
<a id="P10.8.3"></a>
<a id="P10.8.4"></a>
| Category | Cases |
|---|---|
| unit | straight-line live ranges; use-after-def |
| unit | diamond join; loop with backedge |
| unit | multiple returns |
| mir-check | every use lies between `StorageLive` and `StorageDead` |
| mir-check | no `StorageDead` before a use on any path |
| property | liveness fixpoint equals a brute-force path enumeration on small CFGs |

---

## 9. Acceptance (DoD)

1. All liveness tests pass.
<a id="P10.9.2"></a>
2. Storage markers bracket live ranges precisely for the corpus.
3. Brute-force cross-check on small CFGs.
4. Deterministic output.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Loop/backedge correctness | Reverse-RPO fixpoint + brute-force cross-check. |
| Multiple-return marker placement | Normal exit block (frozen) simplifies placement. |
| Sub-local precision missing | Explicitly deferred; whole-local granularity for the MVP. |

---

## 11. Frozen decisions

1. Whole-local liveness granularity.
2. A single normal exit block so each local has one `StorageDead`.
3. Access markers count as uses of the place local.
4. Last-use is the primitive consumed by Phase 11.

## 12. Open decisions

- Sub-local liveness for field precision (Phase 23 may refine).
