# Phase 21 — Regions / Arenas

> **Revision:** 3 · **Spec:** frozen
> **Implementation status:** Partial — detalhes e histórico: [`docs/status/phase-21.md`](../status/phase-21.md)
> **Dependencies:** Phase 16
> **Inputs:** MIR + escape classifications
> **Outputs:** `RegionId`s, `Heap + Region` storage, bulk free, region escape validation
> **Estimate:** 4 weeks

---

## 1. Objective

Implement regions (arenas): a set of objects sharing a common lifetime, allocated together and freed together. Regions reduce per-object overhead and give bulk deterministic lifetime without GC. They sit between `Heap + Owned` and `Heap + Traced` in the strategy hierarchy.

---

## 2. Scope

**In scope**
- Region representation and runtime arena allocator.
- `Heap + Region(RegionId)` storage.
- Region inference (annotation-first) and bulk free.
- Region escape validation.

**Out of scope**
- Full region polymorphism/inference (post-MVP).
- Moving GC interaction.
- Precise stack maps.

---

## 3. Data model

<a id="P21.3.u1"></a>
<a id="P21.3.u2"></a>

```text
RegionId = opaque integer

Region = {
  id: RegionId,
  arena: bump allocator state,
  alive: bool,
  owner_scope: ScopeId
}

StorageKind = ... | HeapRegion(RegionId)

RegionEscapeRule = {
  // objects allocated in region r may not outlive r
}
```

---

## 4. Interfaces

<a id="P21.4.u1"></a>
<a id="P21.4.u2"></a>

```text
tn_region_new() -> RegionId
tn_region_alloc(region, size, align) -> ptr
tn_region_drop(region) -> void            // frees all objects at once
infer_regions(body) -> Map<LocalId, RegionId>
verify_region_escapes(body) -> List<Diagnostic>
```

**Postconditions**

<a id="P21.4.p1"></a>

- Every `HeapRegion(RegionId)` allocation targets a live region.

<a id="P21.4.p2"></a>

- No allocation escapes its region.
- On region drop, all its objects are freed; no individual drops remain.

---

## 5. Algorithm

<a id="P21.5.1"></a>

### 5.1 Runtime arena
```text
tn_region_new(): allocate a Region record with an empty bump chunk
tn_region_alloc(r, size, align):
    if current chunk lacks space: allocate a new chunk from the system allocator
    ptr = bump pointer; bump += align_to(size, align)
    return ptr
tn_region_drop(r):
    free all chunks
    r.alive = false
```
No per-object headers and no per-object free; drop is O(chunks).

<a id="P21.5.2"></a>

### 5.2 Region inference (annotation-first)
```text
for each allocation site:
    if explicitly annotated with a region: region = that region
    else if escape analysis shows the object is bounded by a common scope and does not escape it:
        region = new region owned by that scope       // inference
    else:
        no region (owned or traced)
```
A region is created at the scope that dominates all its allocations and whose exit frees them.

<a id="P21.5.3"></a>

### 5.3 Allocation rewriting
```text
Alloc{place, HeapRegion(r)} -> ptr = tn_region_alloc(r, size, align)
ResolveStorage(place, HeapRegion(r))
// No per-object Drop is emitted; the region drop frees everything.
```

<a id="P21.5.4"></a>

### 5.4 Region drop
At the owning scope exit:
```text
tn_region_drop(r)
```
- No `Drop` for individual raw region objects; an owned value keeps its own
  drop (P21.5.6b, rev 2).
- Objects in the region must not be referenced after their region is dropped.

<a id="P21.5.5a"></a>
<a id="P21.5.5b"></a>

### 5.5 Region escape validation
```text
for each pointer into region r stored into an object with lifetime > r:
    if the destination outlives r:
        error E2101
for each use of an object in region r after tn_region_drop(r):
    error E2102
```
Because the MVP lacks a full borrow checker, the rule is enforced by escape analysis + explicit scope comparison; unprovable cases are **rejected conservatively**.

### 5.6 Interaction with GC and owned

<a id="P21.5.6a"></a>

- A `Heap + Region` object cannot hold a managed pointer that outlives the region (and vice versa: a managed object may not point into a dead region).

<a id="P21.5.6b"></a>

- Owned objects (a droppable local, or an allocator-backed owner whose storage comes from the region's arena) keep their own drops: each runs at the end of its scope, in reverse declaration order, **before** the region drops its arena. A region may therefore contain owned objects (rev 2). What stays rejected is an owner, or a pointer into the region, stored where it outlives the region (E2101, §5.5).

---

## 6. Invariants

<a id="P21.6.1"></a>

1. Every region object is freed exactly once, by its region.

<a id="P21.6.2"></a>

2. No region object is used after its region drop.
3. No pointer to a region object escapes the region.

<a id="P21.6.4"></a>

4. Raw region objects have no individual drops; an owned value (including an
   allocator-backed owner whose storage comes from the arena) keeps its own
   drop, which runs before the region drops the arena (P21.5.6b, rev 2).

<a id="P21.6.5"></a>

5. Regions are acyclic; a region may contain nested regions only if the inner dies first (frozen: nested regions allowed, drop inner-to-outer).

---

## 7. Diagnostics

<a id="P21.7.E2101"></a>
<a id="P21.7.E2102"></a>
<a id="P21.7.E2103"></a>

| Code | Meaning |
|---|---|
| E2101 | object outlives its region |
| E2102 | region object used after region drop |
| E2103 | reserved (rev 2): mixed region/owned placement is permitted (P21.5.6b); the unsafe shapes are E2101 |

---

## 8. Test plan

<a id="P21.8.1"></a>
<a id="P21.8.2"></a>
<a id="P21.8.3"></a>
<a id="P21.8.4"></a>
<a id="P21.8.5"></a>
<a id="P21.8.6"></a>

| Category | Cases |
|---|---|
| run-pass | allocate many objects in a region, drop the region, no leaks |
| run-pass | nested regions dropped inner-to-outer |
| compile-fail | store a region pointer into a longer-lived object → E2101 |
| compile-fail | use after region drop → E2102 |
| unit | bump allocation alignment; chunk growth |
| performance | region allocation is faster than per-object owned alloc/free |

---

## 9. Acceptance (DoD)

1. Region allocation and bulk free work without leaks.
2. Escape validation rejects the specified invalid programs.
3. No individual drops are emitted for region objects.
4. Deterministic region assignment for the test corpus.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Lifetime correctness without borrow checker | Conservative rejection + explicit scope comparison. |
| Region/GC boundary leaks | Invariant checks + boundary tests. |
| Inference complexity | Annotation-first; inference only for provable cases. |

---

## 11. Frozen decisions

1. Regions are bump-allocated arenas freed as a unit.
2. Raw region objects have no individual drops; owned values keep theirs
   (P21.5.6b, rev 2).
3. No region pointer escapes its region.
4. Nested regions drop inner-to-outer.
5. Mixed region/owned placement is allowed for owned values (P21.5.6b, rev 2);
   an owner or a pointer into the region stored where it outlives the region is
   rejected (E2101, §5.5).

## 12. Open decisions

- Region polymorphism/variance (post-MVP).
- Region inference completeness.
- Integration with precise stack maps.
