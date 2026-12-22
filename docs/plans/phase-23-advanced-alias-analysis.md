# Phase 23 — Advanced Alias Analysis

> **Revision:** 8 · **Spec:** frozen
> **Implementation status:** Partial (rev 8, I1/I2 implemented: aggregate return aliases, stores and indirect-target loan unions; non-return retention summaries) - details: [`docs/status/phase-23.md`](../status/phase-23.md)
> **Revision:** 8 (frozen, 2026-11-25; I1/I2; implemented): Return-alias summaries include operands embedded in constructed aggregates. Calls propagate those origins and indirect calls use the union of every possible target. A constructed independent owner does not become a loan merely because its elements were passed in; consumers distinguish owning results from borrowed components.


> **Revision:** 7 (frozen) — rev 7 (A23-03; decision, 2026-11-07): the storage refinement of §5.5 is deferred. P23.5.5.1 is permissive ("can be classified"), and its cases are already covered by Phase 14's interprocedural escape summaries: a closure passed only to a callee whose parameter does not escape, and every `Copy` or by-reference local, are `Stack + Local` (`--explain-memory`). The one case left is an instance of a `class` that never escapes (`let c = Counter(3)` passed only as `read`), which stays `Heap + Traced` ("class/interface handle requires managed storage"); moving it to the stack needs stack allocation of class objects, which changes layout, vtable placement, `address_of` identity (Phase 25) and the collector's roots in both backends. That is a feature of its own, owned by this phase, with the trigger "a measured allocation cost of non-escaping class instances". `refine_storage` stays unimplemented and §5.5 is a recorded deferral, not a requirement. No behaviour change.
>
> **Revision:** 6 (frozen) — rev 6 (A23-05): §3/§4/§12 describe the sketch: `AbstractLoc.path` holds field `DefId`s only (no `Index`/`Downcast`), `AliasSet`/`compute_alias` do not exist (they are `HandleGroups` and the `EffectMap` of `compute_effect_map`), `refine_access` is `mir_access::check_call_effects`, and the fixpoint is over the call graph without SCC condensation. `refine_storage` is not implemented: `mir_storage` does not consult the `EffectMap` (A23-03 stays open). No behaviour change.
> **Dependencies:** Phase 12 (access), Phase 15 (storage), Phase 17 (closures)
> **Inputs:** MIR bodies + call graph
> **Outputs:** field-sensitive abstract locations, points-to sets for handles, interprocedural effect summaries
> **Estimate:** 5 weeks

## Notas de revisão (normativas)

- **rev 2.** Rev 2 realizes place-level `FnEffects` (formal-param field-path sets + `fresh`), the deterministic `ConflictResult` query, and call-effect consumption in access checking (existing E1101/E1102 cover call-effect conflicts; no new codes). Summaries are `Map<DefId, FnEffects>` unioned across monomorphized instances.
- **rev 3.** Closures and unresolved callees stay `Unknown`, and program-storage effects are unchanged.
- **rev 5.** Conflicts between the arguments of one direct call are governed by Phase 12 §5.7, not by the callee effect summaries. The summaries and their consumption are unchanged; dynamically dispatched and closure calls keep their rules in this phase.

---

## 1. Objective

Increase alias precision so that Access Analysis produces fewer false conflicts and Storage Analysis classifies more values as deterministic (owned/region) instead of traced. This phase implements **Levels 2–3** of the design's incremental alias plan. It must remain **sound**: it may include extra aliases, never omit a real one.

---

## 2. Scope

**In scope**
- Field-sensitive abstract locations.
- Points-to sets for `read`/`write`/access handles and closures.
- Interprocedural effect summaries (`reads`, `modifies`, `escapes`).
- Feeding refined alias information into Phases 12 and 15.

**Out of scope**
- Full points-to analysis for arbitrary pointer arithmetic (no pointers in the language).
- Context-sensitive analysis (future).
- Concurrency data-race analysis (future).

---

## 3. Data model

<a id="P23.3.u1"></a>
<a id="P23.3.u2"></a>
<a id="P23.3.u3"></a>

```text
ProjectionSlice = Field(DefId) | Index | Downcast(VariantIndex)
AbstractLoc = { base: LocalId, path: List<ProjectionSlice> }

AliasSet = Set<AbstractLoc>

FnEffects = {
  reads:    AliasSet,      // abstract locations whose values are read
  modifies: AliasSet,      // abstract locations modified
  escapes:  AliasSet,      // abstract locations escaping (return/store/capture)
  fresh:    Set<LocalId>,  // locals allocated in the callee and returned
}
```

`AbstractLoc` canonicalizes places: `user.name` is `{base: user, path: [Field(name)]}`, while `user` is `{base: user, path: []}`. A place's alias set is the set of abstract locations it may denote.

---

## 4. Interfaces

<a id="P23.4.u1"></a>
<a id="P23.4.u2"></a>
<a id="P23.4.u3"></a>

```text
compute_alias(body, effects) -> Map<Place, AliasSet>
compute_effects(call_graph) -> Map<DefId, FnEffects>       // SCC fixpoint
refine_access(conflicts, alias) -> conflicts'
refine_storage(decisions, alias) -> decisions'
```

**Postconditions**
- Alias sets are conservative supersets of the true points-to sets.
- Effects are conserved under recursion (fixpoint).
- Refined access/storage results are no less safe than Level 1.

---

## 5. Algorithm

<a id="P23.5.1"></a>

### 5.1 Field-sensitive locations
```text
abstract_loc(place):
    return { base: place.local, path: canonical_path(place.proj) }
```
Canonicalization: collapse consecutive `Field` projections into a path; treat dynamic `Index` uniformly as a single `Index` marker (may alias any element handled separately).

### 5.2 Points-to sets

<a id="P23.5.2.1"></a>
<a id="P23.5.2.2"></a>

For each place/operand:
```text
alias(p) = { abstract_loc(p) }
alias(handle h) = alias(place it references)      // Ref(place)
alias(closure env field) = alias(source capture)
alias(returned value of a call) =
    for each callee that may flow a param to the return: union of alias(arg)
    plus fresh locals (if the callee returns a fresh allocation)
```

<a id="P23.5.2.3"></a>

Loops: iterate to a fixpoint.

### 5.3 Interprocedural effects
Build the call graph; compute SCCs; iterate:
```text
for each function f in reverse topological order:
    effects[f] = summarize(f) using effects[callees]
    reads/modifies/escapes accumulate monotonically
```

<a id="P23.5.3.1"></a>

- Direct call: union callee effects, translated through argument aliases.

<a id="P23.5.3.2"></a>

- Virtual/interface call (rev 3): the receiver operand contributes the effect
  bounded by the dispatch contract's declared receiver access (interface
  method contract, or resolved base class method for a virtual call; E2502
  bounds all implementers/overrides), and each explicit non-receiver argument
  contributes a conservative whole-value read+modify. No blanket conflict.

<a id="P23.5.3.3"></a>

- Indirect call (closure): union effects of all closures that may be the
  target (conservative: all closures with a compatible signature). Until that
  union is implemented, a closure call remains the `Unknown` fallback.

<a id="P23.5.3.4"></a>

- Recursion: fixpoint terminates by monotonicity.

### 5.4 Refining Access Analysis

<a id="P23.5.4.1"></a>

Replace the Level-1 `place_overlap` with alias-set overlap:
```text
place_overlap(x, y) = alias(x) ∩ alias(y) != ∅
```
- Two disjoint fields of the same struct no longer conflict.

<a id="P23.5.4.2"></a>

- Dynamic indices still conservatively overlap.
- Read/read remains compatible regardless.

### 5.5 Refining Storage Analysis

<a id="P23.5.5.1"></a>

- A value whose aliases are all `NoEscape` and whose modifications are bounded can be classified `Heap + Owned` or region instead of traced.
- If a handle's points-to set is a singleton non-escaping location, precise lifetime reasoning applies.

<a id="P23.5.5.2"></a>

- Effect summaries replace the conservative "all captures escape" baseline where provable.

### 5.6 Soundness rules

<a id="P23.5.6.1"></a>

- Never remove a potential alias.
- Virtual/interface calls use the dispatch contract's declared receiver
  access as an upper bound (E2502-enforced) and treat the explicit
  non-receiver arguments as whole-value read+modify; a receiver whose contract
  is `read` therefore cannot be reported as modifying the receiver. This is a
  bound over **all** compatible targets, not a devirtualization to one.
- Closures and unresolved callees union **all** compatible targets when that
  union is available; until then they remain the `Unknown` fallback (no
  devirtualization assumption beyond monomorphized direct calls).
- Dynamic indexing always aliases all elements of the same base.

---

## 6. Invariants

1. Soundness: `alias(p)` is a superset of the true points-to set.
2. Effects reach a fixpoint.
3. Refined conflict detection never misses a Level-1 conflict.
4. Refined storage decisions remain safe under the Phase 15 invariants.

<a id="P23.6.5"></a>

5. Deterministic alias sets and effect summaries.

---

## 7. Diagnostics

<a id="P23.7.u1"></a>

No new user diagnostic codes; existing E1101/E1102 additionally cover
call-effect conflicts (a call whose resolved effects overlap a live access
region reports at the call site). The phase otherwise removes false
positives: calls provably disjoint from live accesses stay clean, and a
**read-only** virtual/interface dispatch no longer conflicts with the
iteration's collection region (Phase 13's element/collection separation).
A precision regression suite tracks cases that previously errored and now
pass, plus new call-effect rejections. Internal inconsistency is `E9xxx`.

---

## 8. Test plan

<a id="P23.8.u1"></a>
<a id="P23.8.u2"></a>

| Category | Cases |
|---|---|
| run-pass | two distinct fields of one struct accessed concurrently (was a false conflict) |
| run-pass | a local no longer promoted to traced (better storage) |
| unit | disjoint call effect accepted (no E1101/E1102; see `mir_access` tests) |
| unit | read-only virtual/interface dispatch accepted under a live collection region (rev 3) |
| compile-fail | mutating (`write self`) virtual/interface dispatch still conflicts (rev 3) |
| compile-fail | real conflicts still detected |
| compile-fail | call-effect conflicts: modifying call under live access (E1101/E1102) |
| unit | points-to fixpoint on a loop |
| unit | interprocedural effect fixpoint on recursion |
| unit | `ConflictResult` classification + place-path propagation |
| regression | snapshot of alias sets/effects for the corpus |

---

## 9. Acceptance (DoD)

1. Field-sensitive disambiguation removes the documented false positives.
2. Real conflicts are still detected (soundness).
3. Storage precision improves on targeted cases.
4. Deterministic and terminating on recursive call graphs.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Scalability on large programs | SCC ordering + worklist; acceptable for the MVP. |
| Unsound precision | Conservative union rules; soundness tests. |
| Interaction with closures | Indirect-call union of all compatible closures. |

---

## 11. Frozen decisions

1. `AbstractLoc = {base, path}` with field-sensitive canonicalization.
2. Effect summaries `{reads, modifies, escapes, fresh}` via SCC fixpoint.
3. Access/storage consume alias sets; Level-1 behavior is the lower bound.
4. Soundness over precision.
5. Dynamic indices conservatively alias all elements.

## 12. Open decisions

- Storage refinement (§5.5, rev 7): stack allocation of non-escaping `class` instances; deferred, trigger a measured allocation cost.
- Closure call targets: union the effects of all compatible closures (rev 3
  keeps the `Unknown` fallback until that union lands).
- Context sensitivity (future).
- Data-race analysis (concurrency; future).
- Points-to for future reference types / maps (post-MVP).


<a id="P23.5.2a"></a>
## I1/I2 borrowed-result contract (2026-11-25)

Return-alias summaries include operands embedded in constructed aggregates. Calls propagate those origins and indirect calls use the union of every possible target. A constructed independent owner does not become a loan merely because its elements were passed in; consumers distinguish owning results from borrowed components.

Identity of a returned class handle is distinct from loans carried in its fields: a class constructor remains a fresh identity, while borrowed components retain their sources. Both queries use the same conservative return dataflow.
