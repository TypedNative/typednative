# Phase 11 — `read` / `write`

> **Revision:** 7 · **Spec:** frozen
> **Implementation status:** Done — detalhes e histórico: [`docs/status/phase-11.md`](../status/phase-11.md)

<!-- revision-notes -->
> **Revision:** 7 (frozen) - rev 7 (BLK-3 slice 3, 2026-11-19, Phase 41 rev 15): §5.1 and §5.7 gain the **confined receiver access**: a receiver declared `read self.path` or `write self.path` is accessed on that field path only, for the call and for the place a place-returning call yields; the access conflict matrix (Phase 12) compares field paths as it already does for field places, so accessors of one owner with disjoint paths are usable together. Without a path the access is the whole receiver (rev 6). Implemented 2026-11-19 (BLK-3 slice 3): `Param.path`, `TypeTables::receiver_paths`, the loan path in the MIR place binding.
>
> **Revision:** 6 (frozen) - rev 6 (2026-11-18, BLK-3 slice 1, Phase 41 rev 13): §5.7 gains the
> **place** binding. `let write v = <call -> write T>` binds the callee's storage, not a copy
> (P11.5.7a): `v`, `v.f` and `v[i]` read and write the storage, `v = value` destroys the old
> target once and writes the new, and the binding owns nothing (it is never dropped). It is a
> `write` access for every rule in this phase - so it cannot be moved, returned or stored into an
> owning place (E2510) - and the borrow it holds lasts as long as the place, so a second write on
> the receiver (a `push`) is E1102, reading the owner is E1101, and moving the owner is E1101/E1103 while the place is live.
> No other rule changes.
>
> **Revision:** 5 (frozen) - rev 5 (S16, 2026-11-11) adds §5.8, the call-site access
> mark: `f(write x)` is a spelling checked against the callee's declared access (E1004
> for a mark it does not back, W1101 for an unmarked `write` argument). Requiring the
> mark is a later decision measured against the corpus. No other rule changed.
> **Revision:** 4 (frozen) — rev 4 (S15, 2026-11-11) adds §5.7, the binding vocabulary:
> `let` is an owner and a mutable place, `let read` a read access, `let write` a write view
> (an alias, not a permission an owner needs), `let move` a consuming binding and `const` a
> folded constant. No rule changed; the section states what the checker and the analyses
> already enforce (Phase 03 §5.5b).
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 3 (frozen) — rev 3 (A11-05, A11-06): `EndAccess`, `ReadAccess`, `WriteAccess` and `StorageLive` are declared in `mir::Stmt` and accepted by the verifier and the analyses, but no lowering produces them: an access region is computed from the live range of the handle local (Phase 10), and `place_end_access` does not exist. The "one `EndAccess` per `AccessId`" invariants describe the intended marker pass. Code split: **E1001** is a mutation through a `read` access (a single access); **E1101**/**E1102** are conflicts between two accesses (Phase 12). No behaviour change.
>
> **Revision:** 2 (frozen) — rev 2 aligns the spec to the implementation (no
> normative behavior change): the move-during-access diagnostic is E1103 (the
> code emits E1103; E1003 has no emitter).

</details>
> **Dependencies:** Phase 10
> **Inputs:** MIR bodies with access handles
> **Outputs:** non-lexical access regions, `EndAccess` placement, access contracts enforced
> **Estimate:** 2–3 weeks

---

## 1. Objective

Implement `read` and `write` as **semantic intentions with non-lexical lifetimes**. Their extent is defined by last use, not lexical scope. `read` observes without mutation; `write` requires logical exclusivity. Representation (pointer vs by-value) is deliberately **not** decided here.

---

## 2. Scope

**In scope**
- Access regions derived from liveness/last-use.
- `EndAccess` insertion at region end.
- Contract enforcement: immutability of `read`, exclusivity of `write` (overlap detection completed in Phase 12).
- Move-during-active-access rejection.

**Out of scope**
- Full conflict analysis across accesses (Phase 12).
- Loop element access (Phase 13).
- Codegen representation decisions (Phase 8 already uses handles; ABI stays).

---

## 3. Data model

<a id="P11.3.1"></a>
<a id="P11.3.2"></a>
```text
AccessDecl = { id: AccessId, kind: Read | Write, place: Place }
AccessRegion = Points(Set<ProgramPoint>)      // program points where the access is live
ProgramPoint = { block: BlockId, index: integer }
```

An access handle is represented in MIR as a local whose defining rvalue is `Ref(place, kind)` and which is marked by a `ReadAccess`/`WriteAccess` statement. The handle local's **live range** (from Phase 10) is the access region.

---

## 4. Interfaces

<a id="P11.4.1"></a>
<a id="P11.4.2"></a>
<a id="P11.4.3"></a>
```text
access_regions(body, liveness) -> Map<AccessId, AccessRegion>
place_end_access(body, regions) -> body'          // NOT IMPLEMENTED (rev 3): no producer of EndAccess
verify_access_contracts(body) -> List<Diagnostic>
```

**Postconditions**
- Every `AccessId` has exactly one `EndAccess`.
- An `EndAccess` is placed immediately after the last use of the handle local (non-lexical).
- No statement inside a `read` region mutates the accessed place.
- No `Move` of the accessed place occurs while its region is live.

---

## 5. Algorithm

<a id="P11.5.1"></a>
### 5.1 Region computation
```text
for each handle local h with AccessDecl a:
    region[a] = { p : h ∈ live(p) } ∪ { last_use(h) }
```
<a id="P11.5.1b"></a>
Because `h`'s liveness ends at `last_use(h)`, the region naturally ends at last use regardless of lexical scope. Loop back-edges extend the region across the loop when `h` is live on the backedge.

### 5.2 `EndAccess` placement
Insert `EndAccess(a)`:
- immediately after the last use of `h`, if the last use is in the same block;
- otherwise at the first point on each successor edge where `h` is no longer live (commonly at the end of the block containing the last use).

Frozen simplification: since Phase 10 guarantees one `StorageDead` per local via a single normal exit, `EndAccess` is inserted just before `StorageDead(h)` when the handle does not cross a loop backedge; for loops, it is inserted at the block where `h` is last live on the exit edge.

<a id="P11.5.3a"></a>
<a id="P11.5.3b"></a>
### 5.3 Contract checks
```text
for each ReadAccess a on place p:
    for each point in region[a]:
        if stmt mutates p (Assign to p or a projection of p; WriteAccess to p):
            error E1101
for each WriteAccess a on place p:
    if a Move of p occurs in region[a]:
        error E1103
```
Overlap between distinct accesses of the same place is checked in Phase 12.

<a id="P11.5.4"></a>
### 5.4 Read/read
Multiple `read` regions on the same place may coexist — no error at this phase.

<a id="P11.5.3c"></a>
<a id="P11.5.3d"></a>
### 5.5 Move semantics interaction
A `Move` of `p` while any access region on `p` is live is rejected (E1103). This is the `Move + active access` rule.

<a id="P11.5.6"></a>
### 5.6 Representation note
The region is pure semantics. Whether codegen passes a pointer, register, by-value copy, handle, or other equivalent is an ABI decision and must not be encoded in the region.

### 5.7 Binding vocabulary (rev 4)
<a id="P11.5.7"></a>

Five forms; the difference is which of them **owns** the value and which is a **view** of
someone else's place.

| Form | Owns the value? | A mutable place? | Rule |
|---|---|---|---|
| `let x = e` | yes | yes | the default binding: an owner, assignable, a mutable receiver |
| `let read x = e` | no (a read access over the place or value it was given) | no | assignment is E0305; a store through it, or lending it as `write`, is E1001 |
| `let write x = e` | no (a write view: an alias of `e`'s place) | yes, through the view | needed when the binding is **not** the owner; an owner needs no `let write` to call a `write self` method |
| `let write v = <call -> write T>` (rev 6) | no - it binds the **place** the call returned (P11.5.7a) | yes, through the place | the storage, not a copy: `v.f = 1` writes it and `v = value` destroys the old target once |
| `let move x = e` | yes (it consumed `e`) | yes | only where the move is allowed (Phase 28) |
| `const NAME = e` | no storage; the value is folded | no | Phase 42 / Phase 45 |

`let write` adds a **capability over another place**, not permission to mutate one's own
value: `let xs = Array<i32>.new(); xs.push(3);` is legal and is the form to teach. A library
example writes `let` for its owners.

<a id="P11.5.7a"></a>
**The place binding (rev 6).** A call whose callee declares `-> write T` (Phase 41 rev 13,
P41.3.8) yields a place; `let write v = call()` binds it. The binding is a `write` access for
every rule above and below: moving it, returning it or storing it into an owning place is
**E2510** for a payload with drop glue, and the borrow it holds lives until its last use, so a
second write on the receiver is **E1102**, and reading or moving the owner while the place is
live is **E1101** (a move also **E1103** at the binding). Only the `let write` form consumes the result: any other use of the call is
E4110 (the result is not a value).

**The confined receiver access (rev 7).** A method whose receiver is declared `read self.path` or
`write self.path` (Phase 41 rev 15) accesses that field path of its first argument, for the call and
for the place it returns - not the whole argument. The conflict matrix compares paths as for any field
place: `row.position()` (`read self.position`) and `row.velocity()` (`write self.velocity`) are
disjoint and may be used together, in either order; two bindings on the same path, or one on a
prefix of the other, are E1102 (or E1101 against a read).

### 5.8 The call-site access mark (rev 5)
<a id="P11.5.8"></a>

An argument passed to a `write` parameter may be marked at the call site:

```tn
function bump(write x: i32): void { x = x + 1; }
function main(): void { let n = 1; bump(write n); print(n); }   // 2
```

The mark is a **spelling**, not a permission and not a type: the parameter's declared
access still decides what the call does, and the marked argument is the same place,
lowered the same way. What it buys is visibility - with S13 an unmarked parameter
borrows, so a call that changes nothing and a call that changes the caller's value were
spelled alike.

<a id="P11.5.8a"></a>
**Checked now, required later (S16).** The mark is accepted and checked when present;
requiring it is a separate decision, measured against the corpus (about 417 call sites in
252 of the 1915 fixtures pass to a non-receiver `write` parameter, so requiring it is a
migration).

| Situation | Result |
|---|---|
| `write` parameter, argument marked `write` | accepted |
| `read` or `move` parameter (including the unmarked form, which is a `read` access, S13), argument marked `write` | **E1004** |
| `write` parameter, argument unmarked | **W1101** (lint; the build still succeeds) |
| no declared access (`extern` declaration without access information) | nothing is compared |

A receiver is never marked (`xs.push(3)`): its access comes from the method declaration.
The mark is syntax only, so lowering is unchanged.

---

## 6. Invariants

1. One `EndAccess` per `AccessId`.
<a id="P11.6.2"></a>
2. Access regions are exact last-use extents (non-lexical).
3. A `read` region contains no mutation of its place.
4. A `write` region contains no mutation via a different conflicting access (Phase 12).
<a id="P11.6.5"></a>
5. No move while an access is live.
6. Representation is independent of access; no pointer type is assumed.

---

## 7. Diagnostics

| Code | Meaning |
|---|---|
| E1001 | mutation through a read access |
| E1002 | internal: dangling/duplicate access end |
| E1004 | a `write` mark on an argument whose parameter takes a `read`/`move` access (rev 5) |
| E1103 | move of a place while an access is active |
| W1101 | an unmarked argument to a `write` parameter (lint, rev 5) |

---

## 8. Test plan

<a id="P11.8.1"></a>
<a id="P11.8.2"></a>
<a id="P11.8.3"></a>
<a id="P11.8.4"></a>
| Category | Cases |
|---|---|
| run-pass | `read` then use; multiple reads |
| run-pass | read last-used, then write begins (design §12 non-overlap) |
| compile-fail | mutation through `read` → E1001 |
| compile-fail | move while read active → E1103 |
| mir-check | `EndAccess` immediately after last use |
| unit | region crosses a loop backedge correctly |

---

## 9. Acceptance (DoD)

1. All access-lifecycle tests pass.
2. `EndAccess` placement verified for straight-line and loop cases.
3. Contract checks reject the specified invalid programs.
4. Representation is not observable in the analysis output.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Region precision with loops | Liveness-based regions; loop tests. |
| EndAccess placement ambiguity | Frozen single-exit rule + verifier. |
| ABI leaking into semantics | Explicit invariant + review checklist. |

---

## 11. Frozen decisions

1. Access extent = handle live range (last-use based, non-lexical).
2. Exactly one `EndAccess` per access.
3. `read` is immutable inside its region; `write` is exclusive.
4. Move during a live access is an error.
5. ABI/representation is out of scope for access.

## 12. Open decisions

- Sub-place (field-precise) access regions (Phase 23).
- Whether multiple read regions are merged for representation (optimization; Phase 26).
