# Phase 19 — Automatic GC Fallback

> **Revision:** 3 · **Spec:** frozen
> **Implementation status:** Done (with recorded deferrals) — detalhes e histórico: [`docs/status/phase-19.md`](../status/phase-19.md)

> **Revision:** 3 (frozen) — rev 3 (A19-04, A19-05): the phase classifies (`StorageEntry` carries the decision and the note) but does not rewrite: `Promote`/`CopyValue` of §5.3/§5.5 have no implementation, so "promotion" is a label in the report and a managed->local boundary is rejected with **E1501** (Phase 15); **E1901** is reserved and never emitted. Rewriting is deferred to the phase that introduces promotion. No behaviour change.
> **Dependencies:** Phase 15 (storage), Phase 18 (GC)
> **Inputs:** MIR with unresolved storage decisions
> **Outputs:** explained promotion to `Heap + Traced`; managed/local promotion/copy; notes
> **Estimate:** 2 weeks

---

## 1. Objective

When no deterministic storage strategy can be proven, the compiler may fall back to managed storage — but **only with an explicit, human-readable explanation**. This preserves the language's ergonomics without silently hiding a semantic choice (design §16).

---

## 2. Scope

**In scope**
- Promotion of unresolved values to `Heap + Traced`.
- Managed → local boundary resolution: promote, copy, or reject.
- `PERFORMANCE NOTE` diagnostics.
- Interaction with the default vs strict mode (strict enforced in Phase 20).

**Out of scope**
- The collector itself (Phase 18).
- Strict-mode errors (Phase 20).
- Alias precision (Phase 23).

---

## 3. Data model

<a id="P19.3.u1"></a>
<a id="P19.3.u2"></a>

```text
Promotion = {
  local: LocalId,
  from: StorageDecision,
  to: StorageDecision,
  reason: StorageReason,
  explanation: string
}

BoundaryAction = Promote(local) | CopyValue(local) | Reject(local)
```

---

## 4. Interfaces

<a id="P19.4.u1"></a>

```text
resolve_fallback(body, decisions) -> { rewrites, promotions, errors }
```

**Postconditions**

<a id="P19.4.p1"></a>

- Every unresolved value is either deterministically classified or promoted to traced with an explanation.

<a id="P19.4.p2"></a>

- Managed→local boundary relations are resolved (promote/copy/reject).

<a id="P19.4.p3"></a>

- Every promotion yields exactly one `PERFORMANCE NOTE`.

---

## 5. Algorithm

<a id="P19.5.1"></a>

### 5.1 Fallback trigger
After Phase 15's decision procedure, any value classified `Unprovable` becomes `Heap + Traced`:
```text
if decision == Unprovable:
    decision = Heap + Traced
    promotions.add({ reason: RequiresTracing, explanation: describe(local) })
```

<a id="P19.5.2"></a>

### 5.2 Explanation text
Produce the design §16 style:
```text
note:
  `state` escapes through returned closure `handler`.

  selected storage:
  Heap + Traced
```
The explanation names the value and the escape/aliasing reason from Phase 14.

<a id="P19.5.3a"></a>
<a id="P19.5.3b"></a>
<a id="P19.5.3c"></a>

### 5.3 Managed → local resolution (design §19)
For a traced object `A` holding a reference to a `Local` `B`:
```text
if B can be promoted (B escapes into managed storage and promotion is safe):
    action = Promote(B)
elif is_value_type(B) and copying is semantically equivalent:
    action = CopyValue(B)          // copy the value into A's storage
else:
    action = Reject(B)             // error E1901
```
- `is_value_type(B)` means `B` is `Copy` or an immutable value whose identity is not observable.
- Promotion raises `B`'s storage to at least `Heap + Owned` (or traced if needed).

<a id="P19.5.4"></a>

### 5.4 Mode interaction
- **Default mode:** implicit promotion/copy allowed; each emits a note.
- **Strict mode (Phase 20):** implicit promotion/copy disabled; the same situation becomes an error with remediation.

<a id="P19.5.5"></a>

### 5.5 Applying rewrites
```text
Promote(B):      B.storage = Heap + Owned/Traced; adjust Alloc, Drop, roots
CopyValue(B):    materialize a copy into A's field; B keeps its storage
Reject(B):       report E1901
```

---

## 6. Invariants

<a id="P19.6.1"></a>

1. No silent fallback: every traced promotion has a note.

<a id="P19.6.2"></a>

2. The fallback never resolves an access conflict.

<a id="P19.6.3"></a>

3. Managed objects never retain invalid references after resolution. A raw integer address (`address_of`, `Ptr<T>`) is not a reference here: its validity is a Phase 40 `trusted` obligation (rev 2; see Phase 15 §6 item 3).

<a id="P19.6.4"></a>

4. Deterministic promotion decisions.
5. Strict mode is a policy switch over the same procedure (Phase 20).

---

## 7. Diagnostics

<a id="P19.7.P1900"></a>
<a id="P19.7.E1901"></a>
<a id="P19.7.N1902"></a>

| Code | Meaning |
|---|---|
| P1900 | `PerfNote`: `<value>` requires managed storage; reason + selected strategy |
| E1901 | reserved (rev 3): the boundary is reported as **E1501** (Phase 15); no safe resolution for a managed→local reference (default mode would promote/copy; if neither is possible) |
| N1902 | `Note`: a value was copied to satisfy a boundary |

---

## 8. Test plan

<a id="P19.8.1"></a>
<a id="P19.8.2/3"></a>
<a id="P19.8.4"></a>
<a id="P19.8.5"></a>
<a id="P19.8.6"></a>

| Category | Cases |
|---|---|
| run-pass | a value requiring managed storage compiles and emits a `PerfNote` |
| run-pass | promotion of a local to owned storage at a managed boundary |
| run-pass | copy of a value type at a managed boundary |
| compile-fail | unresolvable boundary → E1901 |
| snapshot | note text format |
| invariant | access conflicts are never affected by fallback |

---

## 9. Acceptance (DoD)

1. Fallback compiles and explains in default mode.
2. Promotion/copy/reject decisions implemented.
3. Notes are snapshot-tested and match the design's format.
4. Same case is convertible to a strict-mode error in Phase 20.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Over-promotion causing GC pressure | Documented; alias precision (Phase 23) reduces it. |
| Ambiguous value-type copying | Conservative: only copy when identity is not observable; else promote or reject. |
| Note spam | One note per promoted binding; deduplicate by binding. |

---

## 11. Frozen decisions

1. Unresolved storage → `Heap + Traced` with a note.
2. Boundary resolution order: promote → copy → reject.
3. Copied only when identity is unobservable.
4. Fallback never masks access conflicts.
5. Strict-mode conversion is deferred to Phase 20.

## 12. Open decisions

- Precise promotion cost model (optimization; Phase 29).
- Whether to expose a per-binding suppression mechanism (post-MVP).
