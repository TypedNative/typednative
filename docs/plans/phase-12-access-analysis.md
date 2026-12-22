# Phase 12 — Access Analysis

> **Revision:** 4 · **Spec:** frozen
> **Implementation status:** Done — detalhes e histórico: [`docs/status/phase-12.md`](../status/phase-12.md)

> **Revision:** 4 (frozen) — rev 4 (S13, 2026-11-11): a parameter without an access
> modifier holds a **read** access of the argument's place; the caller keeps the value and
> consumption is a `move` parameter (Phase 09 rev 6). §5.7 changes accordingly.
> **Revision:** 3 (frozen) — rev 3 (A12-04, A12-05, A12-06, A12-07): a conflict diagnostic carries two spans (the active access and the use that conflicts) and, for a call, a note about unknown effects; the overlap-point NOTE and the remediation NOTE of §6 are not emitted, and conflicts are reported in body order. `CanonicalPlace` is field-only; an `Index` or `Payload` projection is not canonicalised, and an access through a dynamic index overlaps every access to the same base (§5.5), which is the v1 boundary. Alias groups are `HandleGroups` and call effects come from the Phase 23 `EffectMap` (`check_call_effects`). The reusable conflict matrix is `alias::classify_conflict` / `classify_effect_conflict` (`ConflictResult`), which Phase 47 consumes. No behaviour change.
> **Dependencies:** Phase 11
> **Inputs:** MIR bodies + access regions
> **Outputs:** conflict diagnostics; a conflict matrix result used by later phases
> **Estimate:** 2–3 weeks

---

## 1. Objective

Detect conflicts between coexisting accesses to the same state and reject them. **GC never resolves an access conflict.** This phase implements Level 1 alias reasoning (binding identity + known fields) and conservatively rejects cases it cannot prove safe.

---

## 2. Scope

**In scope**
- Read/read, read/write, write/write conflict detection.
- Move-vs-access conflicts (cooperating with Phase 11).
- Conservative rejection for unprovable cases.
- Span-anchored conflict diagnostics.

**Out of scope**
- Field-sensitive/interprocedural alias precision (Phase 23).
- Loop-specific semantics (Phase 13).
- Resolving conflicts by storage changes (forbidden).

---

## 3. Data model

<a id="P12.3.1"></a>
<a id="P12.3.2"></a>
```text
CanonicalPlace = { base: LocalId, path: List<Projection> }   // identity-level (Level 1)
ActiveAccess = { id: AccessId, kind: Read | Write, place: CanonicalPlace,
                 region: AccessRegion }
ConflictKind = ReadWrite | WriteWrite | MoveAccess
Conflict = { kind: ConflictKind, a: AccessId | MoveSite, b: AccessId,
             overlap: ProgramPoint }
ConflictResult = { conflicts: List<Conflict> }
```

**CanonicalPlace** is used as an identity key. Two places are "same state" if their `CanonicalPlace` is equal OR one is a prefix of the other (conservative: overlapping projections are treated as aliasing). Level 1 does not do field-level disambiguation beyond exact paths; that is Phase 23.

---

## 4. Interfaces

<a id="P12.4.1"></a>
```text
analyze_access(body, regions) -> ConflictResult
```

**Postconditions**
- Every pair of coexisting accesses is classified as compatible or conflicting.
- Conflicts are reported, never silently downgraded.
- No storage decision is consulted.

---

## 5. Algorithm

<a id="P12.5.1"></a>
### 5.1 Build the point map
For each program point `p`, compute the set of active accesses whose region contains `p`:
```text
active_at[p] = { a : p ∈ region[a] }
```

<a id="P12.5.2a"></a>
<a id="P12.5.2b"></a>
### 5.2 Pairwise compatibility at each point
For each point `p` and each pair `(a, b)` of distinct accesses in `active_at[p]`:
```text
if place_overlap(a.place, b.place):
    match (a.kind, b.kind):
        (Read, Read)   -> compatible
        (Read, Write)  -> conflict ReadWrite
        (Write, Read)  -> conflict ReadWrite
        (Write, Write) -> conflict WriteWrite
```
<a id="P12.5.2c"></a>
Deduplicate conflicts by `(a, b)` so a conflict reported across a region appears once, anchored at the first overlapping point.

<a id="P12.5.3"></a>
### 5.3 Place overlap (Level 1)
```text
place_overlap(x, y):
    if x.base != y.base: return false          // different bindings are distinct here
    return paths may overlap: one is a prefix of the other
```
Rationale: if both paths are identical or one is a prefix (e.g., `user` and `user.name`), treat them as overlapping. Field-sensitive precision is Phase 23.

<a id="P12.5.4"></a>
<a id="P12.5.4b"></a>
### 5.4 Move-vs-access
A `Move(p)` at point `q` conflicts with any access `a` whose region contains `q` and whose place overlaps `p`:
```text
conflict MoveAccess (E1103) at q
```
Phase 11 already checks mutation/move; Phase 12 unifies reporting.

<a id="P12.5.5"></a>
### 5.5 Conservative rejection
If a place involves dynamic indices whose value cannot be statically distinguished, treat all such accesses to the same base as overlapping (leading to conflicts). This is intentional: unsafety is never chosen to reduce false positives.

<a id="P12.5.7"></a>
### 5.7 Call arguments (rev 2)
Within one direct call (a function call, a method call whose receiver is the first argument, or an operator resolved as a call), each argument whose parameter is declared `read`, `write` or `move` holds an access of its place for the duration of the call. Two such arguments whose places overlap (§5.3 prefix rule; two element places of one base overlap, §5.5) conflict unless both are `read`:
```text
(Read, Read)                     -> compatible
(Read, Write) or (Write, Read)   -> conflict ReadWrite (E1101)
(Write, Write)                   -> conflict WriteWrite (E1102)
any pair with a Move             -> conflict MoveAccess (E1103)
```
A parameter without an access modifier holds a **read** access of the argument's place: the caller keeps the value, the callee cannot consume it, and consumption is a `move` parameter (Phase 09 rev 6). An argument that is an rvalue result (a call result, an arithmetic result, a literal) is evaluated before the call and designates no place, so it holds no access across the call: `v.push(v.len())` is accepted. The conflict is reported once per pair of arguments, anchored at the call, and its NOTE suggests copying one argument into a local before the call. A receiver counts as the first argument. Dynamically dispatched and closure calls are outside this section; their argument effects follow Phase 23.

<a id="P12.5.6"></a>
### 5.6 GC is not a remedy
The analysis must never consult or change `StorageKind`. Even if an object is traced/managed, a read/write conflict remains an error. This is a documented invariant and is asserted by a test that sets conflicting storage decisions and confirms the same conflict is reported.

---

## 6. Invariants

<a id="P12.6.1"></a>
1. Every reported conflict has an overlap point.
2. Read/read is never a conflict.
3. Conflicts are reported regardless of storage strategy.
<a id="P12.6.4"></a>
4. The analysis is conservative: it may report a false conflict but must never miss a real one.
<a id="P12.6.5"></a>
5. Deterministic ordering of conflicts.

---

## 7. Diagnostics

| Code | Meaning |
|---|---|
| E1101 | conflicting read and write (two spans + overlap note) |
| E1102 | conflicting writes (two spans + overlap note) |
| E1103 | move while an access is active (also between two arguments of one call, §5.7) |

<a id="P12.5.2d"></a>
Each conflict diagnostic names both accesses and includes a NOTE describing the overlapping program point (block/statement), plus a NOTE suggesting ending the earlier access sooner or restructuring.

---

## 8. Test plan

<a id="P12.8.1"></a>
<a id="P12.8.2"></a>
<a id="P12.8.3"></a>
| Category | Cases |
|---|---|
| run-pass | read+read; read then write with no overlap (design §12) |
| compile-fail | read+write overlap → E1101 |
| compile-fail | write+write overlap → E1102 |
| compile-fail | move during read → E1103 |
| invariant | conflict reported even when storage is `HeapTraced` |
| unit | place_overlap prefix rule; dynamic index conservatism |
| unit | conflict dedup and deterministic order |

---

## 9. Acceptance (DoD)

1. The full design §12 access matrix behaves as specified.
2. The GC-independence invariant test passes.
3. Conflicts deduplicated and deterministically ordered.
<a id="P12.9.4"></a>
4. False-positive cases are documented in a "known conservative" list for Phase 23 to improve.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Identity alias false positives | Documented; Phase 23 raises precision without changing the conflict semantics. |
| Point-level cost | Bit-set regions + interval sweeps; acceptable for the MVP. |
| Conflict ordering instability | Canonical sort by (block, index, a.id, b.id). |

---

## 11. Frozen decisions

1. Level-1 canonical places (base + path); prefix = overlap.
2. Read/read compatible; read/write and write/write conflicting; move/access conflicting.
3. Conservative rejection over unsafe acceptance.
4. Conflicts are never resolved via GC/storage.
5. Conflicts reported once, anchored at the first overlap.
6. The arguments of one direct call hold their accesses together (rev 2, §5.7).

## 12. Open decisions

- Field-sensitive alias (Phase 23).
- Loop-carried access region merging (Phase 13).
