# Phase 26 — Class Inheritance & Virtual Dispatch

> **Revision:** 5 · **Spec:** frozen
> **Implementation status:** Partial — detalhes e histórico: [`docs/status/phase-26.md`](../status/phase-26.md)
> **Dependencies:** Phase 25, Phase 16 (owned heap), Phase 18 (GC)
> **Inputs:** class types, generic monomorphization, MIR
> **Outputs:** `extends` object layout, `virtual`/`override`, vtables,
> `VirtualCall`, runtime class dynamic dispatch; class codegen un-gated.
> **Estimate:** 6–8 weeks

## Notas de revisão (normativas)

- **rev 4.** Rev 4 retires **E2607** (A26-02): the row had no emitter, and Phase 25 gave the same code a different meaning. The code is never reused.
- **rev 3.** rev 3: a derived method that redefines a base `virtual` **without
  `override`** is rejected with the new **E2609** — there is no hiding. The
  vtable slot is only written by an explicit `override`.
- **rev 2.** rev 2: devirtualization is implemented as class-hierarchy analysis — a `virtual` call is emitted as a direct call when no subclass in the program overrides the method (verified by a `--emit-llvm` regression test); flow-based devirtualization (a provably concrete receiver even when some subclass overrides) remains a Phase-29 optimization. Storage policy beyond the class-handle representation is Phase 27; GC stays conservative.

---

## 1. Objective

Turn the frozen class semantics into a running object model: single-inheritance
layout, initialization order, explicit virtual dispatch, and un-gating class
codegen. Static dispatch remains the default; only `virtual` methods participate
in runtime selection.

---

## 2. Scope

**In scope**
- `class B extends A` object layout (base fields prefix, derived fields after).
- Base-class initialization; construction order (base first).
- `virtual function` slot assignment; `override function` validation.
- Per-class vtables; object header carrying a vtable reference (representation
  chosen by ABI lowering).
- `VirtualCall` in MIR; indirect call in both backends.

<a id="P26.2.u4"></a>

- Un-gate class codegen from Phase 25.
- Devirtualization is allowed only when semantics are preserved (may be Phase 29).

**Out of scope**

<a id="P26.2.u2"></a>

- Multiple class inheritance (forbidden).
- Interface values / itables (Phase 27).

<a id="P26.2.u3"></a>

- Casts/RTTI/downcasting. (**Rev 5:** superseded for the predicate and the checked downcast: `x is T` and `try_cast<T>(x)` landed with Phase 52 (`tests/classes/is_check.tn`, `cast_downcast.tn`). There is still no general RTTI, no unchecked cast and no cast between unrelated classes.)
- Storage-policy integration beyond the class handle representation (Phase 27).

---

## 3. Data model

```text
VTable     = ordered list of virtual slot -> DefId
ClassLayout = { header: VTableRef, base_fields: List<Field>, fields: List<Field> }
VirtualSlot = { method_name: Symbol, index: u32 }
Callee::Virtual { slot: u32 }
Rvalue::VirtualCall { recv: Operand, slot: u32, args: List<Operand>, ty: TyId }
```

---

## 4. Interfaces

```text
assign_virtual_slots(class_hierarchy) -> Map<DefId, VTable>
validate_override(derived_method, base_method) -> error | ok
```

**Postconditions**
- Slot layout is deterministic: base slots first, overrides replace, new
  virtuals append.

<a id="P26.4.u1"></a>
<a id="P26.4.u2"></a>
<a id="P26.4.u3"></a>
<a id="P26.4.u5"></a>

- Every `override` matches a compatible inherited virtual (or default) method.
- `VirtualCall` selects by slot at runtime; no name lookup.

---

## 5. Algorithm

### 5.1 Layout & initialization

<a id="P26.2.u1"></a>

- Layout = base fields (recursively) then derived fields; total order fixed by
  declaration order.

<a id="P26.5.1.1"></a>

- Construct base first, then derived; base must be initialized exactly once.

### 5.2 Virtual slot assignment

<a id="P26.5.2.1"></a>

- Walk the base chain root-first. Each `virtual` method gets a slot; an
  `override` writes into the base's slot; a new `virtual` appends.

<a id="P26.5.2.3"></a>

- A derived method that redefines a base `virtual` method **without** `override`
  is **E2609**: there is no hiding. Every slot write goes through an explicit
  `override` (so the E2608 signature and E2502 receiver-access checks always
  apply). A method that shares a name with a base *non-virtual* method is
  ordinary static hiding and is not rejected.

<a id="P26.5.2.2"></a>

- vtable per concrete class is emitted as a global array of function pointers.

### 5.3 Dispatch
- Static: ordinary methods bound to a `DefId` (Phase 24).

<a id="P26.5.3.1"></a>

- Dynamic: calls whose receiver static type is a class with a virtual method and
  whose dynamic type is unknown lower to `VirtualCall{slot}`.

<a id="P26.5.3.2"></a>

- Calling a `virtual` method on a statically-known concrete class may lower to a
  direct call (devirtualization).

---

## 6. Invariants

1. Only one base class; `override` replaces a compatible virtual.

<a id="P26.6.2"></a>

2. Dynamic dispatch is opt-in; ordinary methods stay static.
3. Object layout preserves base-field prefix so upcasts need no slicing/copy.
4. Slot indices are stable and deterministic.

<a id="P26.6.5"></a>

5. `read`/`write`/`move` semantics are unchanged by dispatch form.

---

## 7. Diagnostics

<a id="P26.7.E2605"></a>

| Code | Meaning |
|---|---|
| E2601 | a class may have at most one base class |
| E2602 | unknown base class |
| E2603 | cyclic class inheritance |
| E2604 | `override` without a matching virtual/default method |
| E2605 | `virtual` used outside a class |
| E2607 | *(retired, rev 4)* no emitter, and Phase 25 gave the same code another meaning; the code is never reused (A26-02) |
| E2608 | virtual method signature incompatible with overridden method |
| E2609 | a derived method redefines a base `virtual` without `override` (rev 3) |

---

## 8. Test plan

| Category | Case |
|---|---|
| run-pass | `Animal`/`Dog`/`Cat` `speak()` resolves by runtime type |
| run-pass | base field layout correct after upcast |
| run-pass | static call on concrete class devirtualized (no vtable use) |
| compile-fail | `override speek` → E2604 |
| compile-fail | a derived method redefining a base `virtual` without `override` → E2609 (rev 3) |
| compile-fail | `virtual` outside class → E2605 |
| codegen | vtable emission on both backends; differential output |

---

## 9. Acceptance (DoD)

1. Single-inheritance layout and initialization are correct.

<a id="P26.9.2"></a>

2. Virtual dispatch works on both backends with identical output.
3. Static dispatch remains the default and is preserved in HIR/MIR.
4. Class codegen from Phase 25 is un-gated.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| ABI churn | Keep vtable/layout decisions in ABI lowering; semantics stay front-end. |
| Devirtualization soundness | Devirtualize only when the concrete type is provably known. |
| Initialization order bugs | Fixed base-first order, verified by tests. |

---

## 11. Frozen decisions

<a id="P26.4.u4"></a>

1. Single base class; explicit `virtual`/`override`.
2. Static dispatch by default; dynamic only for `virtual`.
3. vtable/layout representation is an ABI concern.
4. No object slicing under upcast.

## 12. Open decisions

<a id="P26.12.u1"></a>

- `final`/`sealed` methods and classes.
- Abstract methods/classes and their vtable entries.
- Multiple-interface vtable composition details.
- Downcasting/RTTI.
