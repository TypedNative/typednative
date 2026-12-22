# Phase 16 — Owned Heap

> **Revision:** 15 · **Spec:** frozen
> **Implementation status:** Done (with recorded deferrals) (rev 15: the owned `[T]` drop and the compound-construct temporary scope are **implemented**, Phase 54 54-B1, 2026-11-20) — detalhes e histórico: [`docs/status/phase-16.md`](../status/phase-16.md)

<!-- revision-notes -->
> **Revision:** 15 (frozen) - rev 15 (2026-11-20, Phase 54 54-B1; **implemented**): §5.1 states the scope of a temporary that is consumed by a compound construct (a `for` operand, a `match`/`if (let …)` scrutinee, a `while let`, a `while` condition) - the loop, the selected arm/branch, per iteration for `while let`, the condition evaluation for a plain `while`. §5.4 splits the slice drop glue: an owned `[T]` drops its initialized elements in reverse index order and then releases the block, an empty `[T]` has no block and no drops, a zero-sized element with `len > 0` has no block/deallocation but runs its element drops `len` times, and a `Slice<T>` view has **no** drop glue; `string` stays drop-free (rev 14). §11 item 6 and §12 scope the real `tn_dealloc` to the collector-free `TN_NO_GC` runtime (Phase 18 §13): in the collecting runtime the owned block stays collector-owned and `tn_dealloc` stays a no-op. The 54-B1 split this phase waited for is now specified. No Rust is part of this revision.
>
> **Revision:** 14 (frozen) - rev 14 (S17, 2026-11-12) adds invariant 7: `string` is not
> an owned type, so it creates no drop obligation (its buffer is allocator-owned and
> `tn_dealloc` is a nop). No other rule changed.
> **Revision:** 13 (frozen) — rev 13 (A16-14, 2026-11-11) adds the temporary rule to
> §5.1: a compiler temporary that owns a droppable value is a scope-local of the
> innermost scope it is created in and drops there, in reverse declaration order,
> under its flag; a value consumed into another owner, and the replaced-value snapshot
> of a store, transfer the obligation instead. No other rule changed.
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 12 (frozen) — rev 12 (A16-05, A16-06): §5.4 drop glue runs fields in reverse declaration order (rev 8; `body.rs`), and enum drop glue is implemented in both backends (`enum_drop_glue_emit`, `enum_nested_drop_glue`); the banner and §12 statement that enum glue is blocked is stale. Deterministic reclamation, the debug-allocator leak registry and the CFG fuzz row of §8 are deferred together with the real `tn_dealloc` (§11.6): while `tn_dealloc` is a no-op nothing can be measured as a leak, and the drop verifier (A16-04) is the executable guard. No behaviour change.
>
> **Revision:** 11 (frozen) — rev 11 makes assignment consume its source and
> makes an overwrite of any place drop the replaced value (§5.2, P16.5.2a/P16.5.2b).
> Rule 1 (an assignment consumes a non-`Copy` source, so a later use is E0801) is
> implemented; rule 2 (a field, tuple element, element or global overwrite drops the
> replaced value) is normative but not yet implemented — see `docs/audit/phase-16.md`
> §6 (BUG 2).
>
> **Revision:** 10 (frozen) — rev 10 adds a sequencing constraint (normative
> §11.6): the **real deterministic free** — `tn_dealloc` doing anything other
> than returning — must not land before Phase 54 **54-B1**. Until 54-B1 splits
> the unified `Slice` / owned `[T]` representation, it is unspecified what an
> owned `Slice` is, and therefore what may be freed, and when; a free before
> that split could reclaim storage still reachable through a copied owner.
> While `tn_dealloc` is a no-op nothing is reclaimed, so the current behaviour
> is sound. The phase's status class is unchanged.
>
> **Revision:** 9 (frozen) — rev 9 places each obligation's drop at its binding's
> `Stmt::ScopeEnd` (Phase 16 §5.1: the end of the innermost scope, reverse
> declaration order), with a guarded drop kept before every `return` for an
> obligation that has no `ScopeEnd` (a by-value parameter) and a guarded drop
> before an assignment that can replace a live value (the replaced value's
> lifetime ends there); every drop clears its flag, so a value is dropped at
> most once on a path. A by-value parameter's flag starts set: it owns its
> argument from entry.
>
> **Revision:** 8 (frozen) — rev 8 settled the aggregate-member drop order (a struct's fields, a tuple's elements, and an active enum variant's payload fields destroy in reverse declaration order, after any whole-object destructor); rev 5 added drop flags; rev 6 added `Optional`/
> `Result` tag-aware glue; rev 7 adds slice glue and makes the drop placement
> sound. Every obligation now gets a `bool` flag (false at entry, set on each
> assignment, cleared on each move) and is dropped via `Stmt::DropIfFlag`
> guarded **before every `return`** — sound for conditional initialization/moves
> and for values derived from the local (dropping after the last direct use
> could free a buffer still referenced by a field/slice view). Slice glue drops
> each element in a runtime-length loop and frees the buffer (both backends).

</details>
> **Dependencies:** Phase 15 (classification), Phase 8 (codegen)
> **Inputs:** MIR with `Heap + Owned` decisions
> **Outputs:** allocator runtime, drop elaboration, drop glue, drop flags, verifier checks
> **Estimate:** 3–4 weeks

---

## 1. Objective

Implement deterministic heap lifetime: allocate owned values, drop them exactly once at the correct scope end, and handle conditional initialization via drop flags. `panic = abort` removes unwind complexity: drops run only on normal paths.

---

## 2. Scope

**In scope**

<a id="P16.2.u1"></a>

- Runtime allocator (`alloc`/`dealloc`).
- Drop elaboration from scopes.
- Drop glue generation per concrete type.
- Drop flags for conditional init/move.
- Verifier checks for drop correctness.

**Out of scope**
- GC (Phase 18).
- Regions (Phase 21).
- Partial-field drops (Phase 28) — whole-local only.

---

## 3. Data model

```text
DropFlag = { local: LocalId, flag_local: LocalId, ty: TyId }   // flag is a bool local
DropGlue = DefId -> function(ptr) -> void

Runtime API =
  tn_alloc(size, align) -> ptr
  tn_dealloc(ptr, size, align) -> void
  memcpy(dst, src, size) -> void
```

<a id="P16.3.u1"></a>

MIR additions:
```text
Drop(place)
InitFlag(local)         // set flag = true
ClearFlag(local)        // set flag = false; emitted on move out
DropIfFlag(local)       // guard a drop by the flag
StorageDead(local)
```

---

## 4. Interfaces

<a id="P16.4.u1"></a>
<a id="P16.4.u2"></a>
<a id="P16.4.u3"></a>

```text
elaborate_drops(body, obligations) -> body'
generate_drop_glue(ty, layout) -> function
verify_drops(body) -> List<Diagnostic>
```

**Postconditions**

<a id="P16.4.p1"></a>

- Every path drops each owned local at most once.

<a id="P16.4.p2"></a>

- Every owned local initialized on a path is dropped on that path.

<a id="P16.4.p3"></a>

- Drop order is reverse declaration order.

<a id="P16.4.p4"></a>

- Move clears the drop obligation (and the flag).

---

## 5. Algorithm

<a id="P16.5.1"></a>

### 5.1 Scopes
From HIR, each binding has a declaration scope. A drop is inserted at the end of the innermost scope containing the binding, in reverse declaration order relative to other drops in the same scope.

<a id="P16.5.1t"></a>

**Temporaries (rev 13).** A compiler temporary that owns a droppable value - a
discarded expression (`H(1);`), a value only borrowed by a call (`take(H(2))`), the
value a pattern reads - is a scope-local of the innermost scope it is created in. It is
dropped at that scope's end, in reverse declaration order, under its drop flag. Its
definition may be path-dependent (a short-circuit operand, a `match` arm), so a loop can
reach the scope end without redefining it; the guarded drop is a no-op on that path.

**Compound constructs (rev 15).** A temporary consumed by a compound construct is a scope-local of the
construct, not of the expression that creates it:

- a `for x of e { ... }` operand: the temporary lives through the **whole loop**, including the body, and
  drops after it;
- a `match (e)` / `if (let v = e)` scrutinee: through the **selected arm or branch** (per iteration for
  `while (let v = e)`), and drops after the construct;
- a plain `while (e)` condition: the temporary is **per condition evaluation** and drops after the
  condition, before the body; a `while let` keeps it through that iteration's body.

A `return` / `try ... else return` path leaves the construct early and drops the temporary exactly once
(the drop flag makes the later scope end a no-op). This rule is general; the Phase 54 54-B1 view of a
literal `[T]` temporary is its first consumer.

A temporary whose **whole value** is consumed into another owner transfers its
obligation and is not dropped by its own scope: a `Use`/`Relocate`, a constructor
component, a `move` call argument or a store. The replaced-value snapshot of a store
(`temp = <place>; DropOld(temp)`) is dropped by that `DropOld`, not by a scope end.

<a id="P16.5.2"></a>

### 5.2 Drop elaboration
```text
for each scope s (innermost -> outermost):
    for local l declared in s (reverse order):
        if l is owned and not moved on all paths:
            insert Drop(l)
        if l may be moved on some paths only:
            insert DropIfFlag(l)
```

A drop is also inserted before an assignment that can replace a live value of
`l` (a local with more than one assignment site): the replaced value's lifetime
ends there. Every inserted drop clears `l`'s flag.

<a id="P16.5.2a"></a>

**Assignment consumes its source (rev 11, rule 1).** An assignment `place = expr`
consumes `expr` exactly as a `let` initializer does: a non-`Copy` local or place
moves into the target, its drop obligation transfers, and its drop flag is cleared;
a later use of the source is E0801. This holds for every assignment target: a local,
a struct field, a tuple element, a slice or fixed-array element, a closure-environment
slot and a global. A `Copy` value is unchanged.

<a id="P16.5.2b"></a>

**Overwrite drops the replaced value (rev 11, rule 2).** An assignment to any place
that can hold a live value of a type that needs drop first evaluates the right-hand
side, then drops the replaced value exactly once, then stores the new value. The first
assignment to an uninitialized or moved-from place drops nothing; a field or tuple
element of a possibly moved-from aggregate is guarded by its per-field drop flag
(§5.6); a slice element is always initialized. A `Copy` or no-drop type is unchanged.

### 5.3 Drop flags

<a id="P16.5.3b"></a>

When a local's initialization or move is path-dependent:
```text
on Assign(l, _):      InitFlag(l)          // initialized on this path
on Move out of l:     ClearFlag(l)         // no longer owned
on Drop(l):           DropIfFlag(l)        // only if still owned; clears the flag
```

A drop clears `l`'s flag, so a value already dropped at its scope end is not
dropped again by the guarded drop kept before a `return`.

<a id="P16.5.3a"></a>

- A flag is a fresh `bool` local initialized to `false` in the entry block —
  except a by-value parameter's, which starts `true`: it owns its argument from
  entry.

<a id="P16.5.3c"></a>

- If a local is definitely initialized on all paths and never moved, no flag is needed (optimization; optional).

### 5.4 Drop glue

<a id="P16.5.4b"></a>
<a id="P16.5.4c"></a>

Generate a drop function per concrete type:
```text
drop_glue_T(ptr):
    for each field f of T (reverse declaration order, rev 12):
        if f is owned: drop_glue_fieldtype(ptr + offset(f))
    if T is Heap+Owned: tn_dealloc(ptr, sizeof(T), align(T))
```
- Primitives: no-op.

<a id="P16.5.4a"></a>

- Structs: drop owned fields, recursively; then dealloc if heap-owned.

<a id="P16.5.4d"></a>

- Enums: switch on tag; drop the active variant's owned payload.

<a id="P16.5.4e"></a>

- Optional: if present, drop the value.
- Result: switch on tag; drop the active payload.

<a id="P16.5.4f"></a>

- Owned dynamic `[T]` (rev 15): `drop_glue_[T]` runs the element glue for the initialized elements in **reverse index order**, then releases the block through `tn_dealloc(ptr, len * size_of(T), align_of(T))`. The block is exact-size (`cap = len`). Empty `[T]` (`len == 0`, `ptr == null`): no element drops and no `tn_dealloc(null)`. A zero-sized `T` with `len > 0`: no block and no deallocation, but the element glue still runs `len` times (a ZST with `ops.Drop` runs its destructor per element). A `Slice<T>` view has **no** drop glue: it is a loan, and its owner drops the storage. `string` stays drop-free (invariant 7), so no glue. The `[T]` block is allocated by the compiler (`tn_alloc`/`tn_alloc_desc`, exact size); `alloc.array.Array<T>` keeps its stored allocator capability and its own drop, unchanged.

<a id="P16.5.5"></a>

### 5.5 Enums and tags
The tag determines which payload is live; the drop glue reads the tag and drops only that payload. `SetDiscriminant` must therefore be ordered correctly so the tag reflects the live payload before any drop.

<a id="P16.5.6"></a>

### 5.6 Allocation
`Alloc{place, Heap+Owned}` becomes:
```text
ptr = tn_alloc(sizeof(T), align(T))
%place = ptr
InitFlag(place)     // if conditional
```
`Drop` calls `drop_glue_T(ptr)`.

<a id="P16.5.7"></a>

### 5.7 `panic = abort`
No landing pads, no cleanup blocks, no unwind edges. A panic aborts the process; drops are not run. This is documented and frozen.

<a id="P16.5.8a"></a>
<a id="P16.5.8b"></a>
<a id="P16.5.8c"></a>
<a id="P16.5.8d"></a>
<a id="P16.5.8e"></a>

### 5.8 Verifier checks
```text
- double drop: a local dropped more than once on a path without re-init
- missing drop: an owned local initialized on a path but not dropped
- drop of moved value: Drop with flag false on a path where it was moved
- drop of uninit: Drop without a dominating init
- drop order: reverse declaration within a scope
```

---

## 6. Invariants

1. Exactly-once drop per owned initialization.
2. No double-free / double-drop.
3. Move transfers the obligation (clears the flag).
4. Drop order is reverse declaration.

<a id="P16.6.5"></a>

5. No unwind cleanup (abort semantics).

<a id="P16.6.6"></a>

6. Every concrete owned type has a drop glue.
<a id="P16.6.7"></a>
7. **`string` is not an owned type (rev 14, S17).** Its buffer is allocator-owned and
   `tn_dealloc` is a nop, so a `string` value has no drop obligation and is `Copyable`
   (Phase 03 §5.10, Phase 50 P50-07-R4): no drop flag, no `ScopeEnd` drop and no exit
   obligation (Phase 45 E4508) is created for it. An aggregate owns through its other
   fields.

---

## 7. Diagnostics

Drop correctness is enforced by the verifier; violations are internal (`E9xxx`) because Phase 9 already checks user-level use-after-move. A defensive `E0903` exists for "drop obligation verification failed".

---

## 8. Test plan

<a id="P16.8.u1"></a>
<a id="P16.8.u2"></a>

| Category | Cases |
|---|---|
| run-pass | allocate, use, drop; nested structs; enum with owned payload |
| run-pass | conditional init then drop (flag true only on one path) |
| run-pass | move then drop (no double drop) |
| runtime-fail / leak | debug allocator registry shows zero leaks |
| unit | drop order reverse declaration |
| mir-check | exactly-once obligations; flag correctness |
| fuzz | random CFG with conditional moves → verifier finds no double/missing drop |

---

## 9. Acceptance (DoD)

1. Owned heap allocation + deterministic free work end-to-end.
2. No leaks (debug allocator) and no double frees on the corpus.
3. Drop flags correct on conditional paths.

<a id="P16.9.4"></a>

4. Verifier rejects hand-crafted invalid drop MIR.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Drop flags across many paths | Verifier + fuzzed CFGs. |
| Recursive drop glue | Layout/indirection handled in Phase 22; recursion tested. |
| Enum tag ordering | Explicit `SetDiscriminant` ordering tests. |

---

## 11. Frozen decisions

1. No per-object header; typed drop glue passes concrete layout to `tn_dealloc`.
2. Drop order = reverse declaration.
3. Drop flags guard path-dependent drops; clear on move.
4. `panic = abort`; no unwind cleanup.
5. Whole-local drop obligations only.
6. The real deterministic free (`tn_dealloc` other than a no-op) lands only in the
   **collector-free `TN_NO_GC` runtime** (Phase 18 §13, Phase 20 §13); in the
   collecting runtime an owned block stays collector-owned and `tn_dealloc` stays a
   no-op. The Phase 54 **54-B1** split - the prerequisite this item named - is
   specified in Phase 54 rev 17: `[T]` owns and drops its block, `Slice<T>` is a
   drop-free view, so it is specified what may be freed and when. The
   implementation is pending.

## 12. Open decisions

- Custom destructors (future).
- Partial-field drops (Phase 28).
- Drop-flag elision optimization (Phase 29).
- Enum drop glue: blocked on a concrete enum layout (recorded gap P0-2); enums
  currently lower as an unsupported `i32`.
- Deterministic reclamation: in the collecting runtime owned allocations still use the GC heap, so `tn_dealloc` is a nop; routing owned values to a non-GC `malloc`/`free` path is deferred (it also underpins Phase 18's precise descriptors) and is **scoped to the `TN_NO_GC` variant** (§11.6, Phase 18 §13): the split that defines what an owned `Slice` is is specified by Phase 54 rev 17 (an owned `[T]` drops its elements and block; a `Slice<T>` view drops nothing), so the soundness blocker is gone, and the collector-free runtime frees the block it allocated. The implementation is pending.
