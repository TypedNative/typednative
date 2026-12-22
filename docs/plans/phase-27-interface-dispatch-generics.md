# Phase 27 — Interface Dynamic Dispatch & Generic Constraints

> **Revision:** 11 · **Spec:** frozen
> **Implementation status:** Partial — detalhes e histórico: [`docs/status/phase-27.md`](../status/phase-27.md)
> **Dependencies:** Phase 26, Phase 24, Phase 18 (GC)
> **Inputs:** interfaces, class/struct types, vtables, MIR, storage/GC
> **Outputs:** interface values (fat pointers / itables), `InterfaceCall`,
> heterogeneous collections, storage integration for class handles, and the
> monomorphized-static path for `<T: I>`.
> **Estimate:** 4–6 weeks

## Notas de revisão (normativas)

- **rev 11.** Rev 11 (Phase 53 I3, 2026-11-08) records what the spec left implicit and changes no behaviour: a value of interface type whose implementer is a `class` is a collector-managed, heap-stable handle (its `data` is a GC object) and may be returned and stored; a struct-backed value stays E2511 on return. The interface value therefore needs no ownership feature of its own. A *foreign* holder of such a value (a Public ABI host, Phase 53 §2.18) keeps it alive by pinning `data` in the runtime pin table; that is a Phase 53 / Phase 18 runtime concern and adds nothing to this phase's rules.
- **rev 9.** Rev 9 retires **E2508** here (A27-02/A28-02): **E2508** is Phase 28's "use of a partially moved aggregate", the code the analyses emit. A missing interface method is **E2501** (Phase 24) before any itable is built; the codegen's own check for a missing default-method instance is a backend invariant, reported as **E9003**.
<a id="P27.5.6.5"></a>
- **rev 8.** rev 8: the struct-`data` frame-escape rule of §5.6 (P27.5.6.4) is
  extended from simple values to the four remaining routes — **aggregate**
  (struct/class constructor field), **parameter** (interface-typed parameter),
  **closure** (capture) and **call** (an interface-typed result) — with the new
  diagnostic **E2511**; the rev 3/rev 4 forms now report E2511 instead of the
  overloaded E0301. No heap promotion.
- **rev 6.** rev 6: **dynamic dispatch inside a `for` body no longer reports E1101** — Phase 23 rev 3 gives a virtual/interface call a sound receiver effect bounded by the dispatch contract's declared receiver access (a `read self` method is read-only) instead of the blanket unknown-effect conflict; per-element interface-slice literal ranking is resolved in Phase 24 rev 6.

---

## 1. Objective

Complete runtime polymorphism: an interface used as a **value** dispatches
through an implementation table, while an interface used as a **generic
constraint** stays statically dispatched after monomorphization. Also integrate
class/interface handles with the storage strategies (`Owned`, `Region`,
`Traced`).

---

## 2. Scope

**In scope**
- Interface-as-value type and object-safety checks.
- Fat-pointer representation `{ data, itable }` (ABI-chosen).
- `InterfaceCall{slot}` in MIR; indirect call in both backends.
- per-(type, interface) itables.
- Heterogeneous collections (`Drawable[]` containing `Circle`, `Button`, …).
- `<T: I>` remains monomorphized static dispatch (contrast with interface value).

<a id="P27.5.4.4"></a>

- Storage integration: class/interface handles under `Heap + Traced`, with GC
  tracing of `data`/`itable`. (**Rev 10:** `Heap + Owned` and `Heap + Region` for
  handles were listed here but are not selected today; they are deferred, see §5.4 and §12.)

**Out of scope**

<a id="P27.2.u1"></a>

- Downcasting/RTTI, casts between unrelated interfaces.
- Variance/associated types.
- Reflection.

---

## 3. Data model

<a id="P27.3.u1"></a>

```text
TyKind::Interface(DefId, Substs)         // used as a value type
InterfaceValue = { data: Handle, itable: ItableRef }
Itable = ordered slot -> DefId  for a (concrete type, interface) pair
Callee::Interface { slot: u32 }
Rvalue::InterfaceCall { recv: Operand, slot: u32, args: List<Operand>, ty: TyId }
```

---

## 4. Interfaces

<a id="P27.4.u1"></a>

```text
object_safe(interface) -> bool
build_itable(interface, concrete_type) -> Itable | error
coerce_to_interface(value, interface) -> InterfaceValue | error
```

**Postconditions**
- Every interface value dispatches through its `itable`; no name lookup.
- Static `<T: I>` calls remain direct after monomorphization.
- Managed interface values are traced (data + itable reachable).

---

## 5. Algorithm

### 5.1 Interface values

<a id="P27.5.1.1"></a>

- A value of interface type is a fat pointer `{data, itable}`.

<a id="P27.5.1.2"></a>

- `coerce_to_interface(v, I)` builds the itable for `(typeof v, I)`; requires the
  concrete type to `implements I`.

<a id="P27.5.1.3"></a>

- `value.m(args)` where `value: I` lowers to `InterfaceCall{slot of m in I}`.

### 5.2 Object safety

<a id="P27.5.2.1"></a>

- Reject interfaces that cannot be used as values (e.g., methods with `move
  self`, generic methods, `Self`-typed parameters) with `E2506`. **Rev 10 (the implemented rule set, stricter than the examples):** an interface is also not object-safe when a method has a receiver without an explicit `read`/`write` access, or when a parameter (beyond the receiver) or the return type is itself an interface type; the check follows `extends` transitively.

<a id="P27.5.2.2"></a>

- Such interfaces remain usable only as generic constraints.

### 5.3 Generic constraints vs interface values

<a id="P27.5.3.1"></a>

```text
function render(read value: Drawable)        -> InterfaceValue + InterfaceCall
function render<T: Drawable>(read value: T)  -> monomorphized, direct call
```

### 5.4 Storage integration
- Class/interface handles participate in Storage Analysis like other values:
  `Owned` (deterministic drop), `Region` (arena), `Traced` (GC).
- `Traced` handles are traced through `data` and its reachable object graph.

<a id="P27.5.4.1"></a>
<a id="P27.5.4.2"></a>
<a id="P27.5.4.3"></a>

- **rev 5 (implemented).** The initial class/interface runtime allocates class
  instances with tracing GC (`tn_gc_alloc_desc`; Phase 18 precise class
  descriptors) and emits no deterministic drop for a handle (`needs_drop` is
  false for `class`/`interface`). Storage Analysis therefore classifies a
  handle that **carries a storage obligation** — an `owner` or `move` binding,
  including an aggregate that transitively contains a handle or a slice whose
  element does — as `Heap + Traced` with the implicit-fallback flag. Default
  mode emits the Phase 19 **P1900** perf note and `--strict-memory` emits the
  §7 **E2001**; an explicit `managed` binding remains `Heap + Traced` without
  the fallback flag. Borrowed `read`/`write` handles do not own the object and
  keep their frame-bounded `Stack + Local` decision (no strict-memory error);
  the allocation site carries the managed-storage obligation. `Heap + Owned`
  and `Heap + Region` for handles stay available to a future deterministic
  class allocator / region wiring but are not selected today.

### 5.5 Heterogeneous collections (rev 3)

<a id="P27.5.5.1"></a>

- An array literal coerces **per element** to an interface-element slice
  target: `let xs: [I] = [v0, v1, …]` checks each `vi` against `I` with the
  existing coercion rule (`implements` required; E0301 mismatch otherwise)
  and retargets the literal to `[I]`. The same per-element rule applies
  wherever the coercion path flows with a value expression at hand
  (assignment, `return`, call arguments, struct/class constructor fields).
- Each element lowers through the existing single-value fat-pointer
  construction (`coerce_to_interface(vi, I)`); no new MIR rvalue is
  introduced. A heterogeneous literal with no interface-element target is
  rejected (E0301) rather than silently taking the first element's type.

<a id="P27.5.5.2"></a>

- A slice of interface values is stored inline as `{data, itable}` pairs;
  `Len`/indexing/`for...of`/`for...in` lowering is element-type-generic.

<a id="P27.5.5.3"></a>

- Struct element `data` is the address of a frame temporary, so a slice
  holding struct values must not escape the frame through a return: a
  returned array literal with struct elements, or a returned local holding
  one, is E2511 (fix round 1; extended in fix round 2 to unannotated
  transfer chains, tuple destructuring, and `for` element bindings drawn
  from a tracked collection). Returned slices must use class implementers
  (heap-stable `data`). Deeper escapes (escaping aggregates, struct-pattern
  destructuring, returned closures, call chains, parameter provenance) are
  closed for single values by §5.6 (rev 8); struct-pattern destructuring of
  a slice remains open escape-analysis work.

### 5.6 Single-value coercion (rev 4)

<a id="P27.5.6.1"></a>
<a id="P27.5.6.2"></a>

- A concrete struct/class value coerced to an interface value type lowers to
  the single-value fat-pointer construction `coerce_to_interface(v, I)`
  (`Rvalue::InterfaceCtor { value, iface, ty }`). The single MIR coercion
  point (`FnBuilder::coerce`, which already widens `T` to `T?`) performs this
  whenever the target resolves to `TyKind::Interface(iface)` and the operand
  resolves to a struct or class; an already-interface operand is left
  untouched. Because `let`/assignment (`Local`, global, local `static`),
  `return`, struct/class constructor fields, and interface-typed struct field
  stores all flow through that point, they share one implementation. Call
  arguments (HIR) and per-element array-literal coercion (rev 3) are
  unchanged. Assigning a different implementer to an interface-typed field
  rebuilds the whole pair, so the `itable` never goes stale.
- `implements` is required (E0301 mismatch otherwise); the requirement is
  the existing `coerce_to_interface` precondition, not a new rule.

<a id="P27.5.6.3"></a>
<a id="P27.5.6.4"></a>

- **Contract refinement (rev 7).** `implements` is transitive over interface
  `extends`: a type implementing a sub-interface satisfies the whole contract,
  so it coerces to any super-interface and both backends emit an itable for
  each interface in that closure. A sub-interface *value* is not upcast (an
  interface operand is left untouched by the coercion point).
- **Contract refinement (rev 4, extended in rev 8).** The frame-escape rule of
  §5.5 extends to single values: a struct implementer's `data` is the address of a
  frame temporary, so a struct-backed interface value must not escape the frame
  through a `return`. It is **E2511**. The rule covers every route by which the
  value can reach the `return`:
  - a direct `return Rect(…)`, a tracked local (`let s: I = …; return s`), or an
    assignment/transfer chain (rev 4);
  - a tracked literal/tuple, an unannotated transfer chain, tuple destructuring,
    or a `for`-element binding drawn from a tracked collection (rev 3);
  - an **aggregate**: a struct/class constructor field (or named struct literal)
    holding a struct-backed interface value, returned as that aggregate;
  - an **interface-typed parameter**: a value whose provenance is a parameter is
    not tracked further, so returning it is rejected (the G03
    parameter-provenance residual, closed conservatively);
  - a **closure** that captures a frame-backed struct-backed interface value
    and is returned;
  - a **call** whose result type is an interface value **and** across which a
    frame-backed value passed (a struct value coerced into an interface
    parameter, or a tracked carrier): the callee can hand that frame `data`
    straight back, so the result is rejected. A call that only receives
    heap-stable arguments is not flagged.

  Class implementers are accepted (heap-stable `data`); there is **no** promotion
  to the heap. Struct-pattern destructuring remains the recorded residual.

---

## 6. Invariants

1. Interface values dispatch only through itables; generic constraints
   dispatch statically.
2. `implements` is required before a value can coerce to an interface.
3. Object-unsafe interfaces cannot be used as values.

<a id="P27.6.4"></a>

4. Managed interface values keep `data` reachable (GC correctness).
5. Storage strategy is independent of class identity and dispatch form.

---

## 7. Diagnostics

| Code | Meaning |
|---|---|
| E2506 | interface is not object-safe (cannot be used as a value) |
| E0301 | concrete type does not implement the interface (coercion; §5.5/§5.6 — the E2507 code is owned by Phase 28 moved-field use and is not emitted here) |
| E2508 | *(retired, rev 9)* **E2508** is Phase 28's partially-moved-aggregate code; a missing interface method is **E2501** (Phase 24), and a missing default-method instance in codegen is **E9003** |
| E2511 | a struct-backed interface value escapes the frame (§5.5/§5.6 rev 8; rev 3/rev 4 forms report this instead of E0301) |
| E2001 | strict-memory: a handle requires managed storage |

---

## 8. Test plan

| Category | Case |
|---|---|
| run-pass | `Drawable[]` of `Circle`/`Button`/`Image`, `for object of objects` (rev 3: `tests/interfaces/heterogeneous_collection.tn` + C/LLVM differential, incl. a `TN_GC_THRESHOLD=1` survival run) |
| run-pass | single-value `let`/assignment/`return` coercion from class and frame-confined struct implementers (rev 4: `tests/interfaces/interface_value_single.tn` + C/LLVM differential) |
| run-pass | `<T: Drawable>` generic stays static (check HIR is a direct call) |
| run-pass | interface value under `traced` storage keeps data alive |
| run-pass | handle storage report: `owner`/`move` class/interface handle → `Heap + Traced` (`lifetime: traced`) (rev 5: `tests/classes/handle_storage_traced.tn`) |
| compile-fail | object-unsafe interface used as a value → E2506 |
| compile-fail | `--strict-memory` class/interface handle requires managed storage → E2001 (rev 5: `tests/storage/strict_class_handle.tn`, `tests/storage/strict_interface_value.tn`) |
| compile-fail | coerce non-implementer → E0301 |
| compile-fail | struct implementer interface value escaping the frame through a `return` → E2511 (rev 4; rev 8 adds the aggregate/parameter/closure/call routes: `tests/interfaces/interface_value_struct_escape.tn`) |
| codegen | itable emission + indirect call on both backends |

---

## 9. Acceptance (DoD)

1. Interface values dispatch correctly on both backends.
2. Generic constraints remain statically dispatched after monomorphization.
3. Heterogeneous collections work.
4. Managed interface values are traced safely.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Object-safety edge cases | Start with a conservative rule set; document it. |
| GC tracing of fat pointers | Trace `data` using existing conservative/TypeDesc machinery. |
| ABI churn | Keep fat-pointer representation in ABI lowering only. |

---

## 11. Frozen decisions

1. Interface value = fat pointer `{data, itable}` (ABI-chosen).
2. Generic constraints stay statically dispatched.
3. `implements` required before coercion.
4. Storage independent from dispatch.

## 12. Open decisions

- Exact object-safety rule set.
- Downcasting and cross-interface casts.
- Itable sharing/deduplication strategy.
- Public ABI for interface values.
- Class/interface handle storage selection beyond `Traced`: `Heap + Owned`
  (deterministic class allocator) and `Heap + Region` (region wiring for class
  objects) are available to a future deterministic runtime but are not selected
  today (rev 5 implements the `Traced` integration that matches the landed
  runtime; §5.4).
- Deeper struct-`data` escapes (interface values or slices stored into
  escaping aggregates, captured by returned closures, or laundered through call
  chains and parameter provenance) need escape analysis (G03 follow-up); for
  single values these are closed by §5.6 rev 8 (E2511). Struct-pattern
  destructuring of a struct-element slice, and aggregate-typed parameters whose
  contents may carry struct data, remain open; direct literal, local-chain,
  tuple-destructure, and `for`-element returns — and, since rev 4,
  single-value `return`/`let`/assignment chains — are rejected.
