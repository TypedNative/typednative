# Phase 25 — Classes: Reference Semantics (reference semantics; runtime landed in Phases 26–27)

> **Revision:** 6 · **Spec:** frozen
> **Implementation status:** Partial — detalhes e histórico: [`docs/status/phase-25.md`](../status/phase-25.md)
> **Dependencies:** Phase 24
> **Inputs:** AST, resolution, type tables, interface/conformance machinery
> **Outputs:** `class` declarations with identity/reference semantics,
> reference-aware alias analysis, class upcasting rules.
> **Estimate:** 4–6 weeks

## Notas de revisão (normativas)

- **rev 6.** Rev 6 retires **E2607** (A26-02): the row had no emitter, and Phase 26 gave the same code a different meaning. The code is never reused.
- **rev 5.** Rev 5 resolves A25-04 (P25.12.u1): `==`/`!=`/ordering stay undefined on class operands (E0301); the identity of two handles is `address_of(a) == address_of(b)` (§5.5); value comparison is a library matter (Phase 50 §3.2). No new operator, function or diagnostic.
- **rev 4.** Rev 4 implements alias-aware handle analysis (G08): same-group locals linked by handle-copying assignments and `read`-binding borrows of statically overlapping class types; access, move, call-effect, and E1001 checks consult groups.

---

## 1. Objective

Introduce `class` as an **identity/reference-oriented type** whose semantics are
frozen now, with the complete object runtime (heap representation, inheritance
layout, vtables) delivered by Phases 26–27. This phase establishes the
front-end foundation: `class` parses, resolves, and type-checks with reference
semantics; class instantiation is GC/identity-backed once the runtime lands.

Governing rule (`docs/design/class-memory-model.md`):

```text
class = type semantics + identity
class != GC        (storage is a separate axis)
class != dynamic dispatch
class != heap policy
```

---

## 2. Scope

**In scope**

<a id="P25.2.u1"></a>

- `class` declaration (fields + methods), parsed and type-checked.

<a id="P25.2.u2"></a>

- Reference/identity assignment semantics: `let b = a` copies the handle, not
  the object; both bindings observe the same object.
- Nominal subtyping relation for `class` (upcast type rules only; no runtime
  layout yet).

<a id="P25.2.u3"></a>

- `class` may implement interfaces (Phase 24 machinery) and receive `extension`.
- Reference-aware alias analysis: overlapping class handles alias.
- `move` of a class transfers the handle/ownership responsibility; the object
  identity is unchanged.
- Codegen gate: using a class value in a program that reaches codegen emits an
  explicit "not yet implemented" diagnostic rather than miscompiling.

**Out of scope** (Phase 26/27)
- `extends` runtime layout, `virtual`/`override`, vtables (`VirtualCall`).
- Interface values / itables (`InterfaceCall`).
- Heap allocation strategy for class instances.

---

## 3. Data model

<a id="P25.3.u1"></a>

```text
TyKind::Class(DefId, Substs)
ClassInfo = { def: DefId, fields: List<Field>, base: Option<DefId>,  // type-only
              object_safe: bool }
Handle = the reference/identity value of a class type
```

---

## 4. Interfaces

<a id="P25.4.u1"></a>

```text
check_class(class_decl, tables) -> { ty, errors }
is_class_handle_subtype(a, b) -> bool          // nominal, identity-preserving
```

**Postconditions**
- `TyKind::Class` participates in assignment/call/return with handle semantics.
- Upcast `Dog → Animal` is accepted at the type level without slicing.
- No class instance reaches codegen in this phase; the gate fires first.

---

## 5. Algorithm

### 5.1 Reference semantics in the type checker
- A class-typed binding holds a handle; assignment/parameter passing copies the
  handle.

<a id="P25.5.1.1"></a>

- Alias analysis treats two handles of an overlapping static type as aliasing.
  (Rev 4: implemented as flow-linked handle groups — assignment/borrow links
  between same/related-class handles. Two independent constructions never
  merge; same-class-typed parameters are not blindly merged.)

### 5.2 Upcasting

<a id="P25.5.2.1"></a>

- `class Dog extends Animal` establishes `Dog <: Animal` (type relation is
  recorded in this phase; layout/initialization is Phase 26).

<a id="P25.5.2.2"></a>

- Passing a `Dog` handle where `Animal` is expected is accepted; the dynamic
  object remains a `Dog` (no slicing).

### 5.3 Move over handles

<a id="P25.5.3.1"></a>

- `let move b = a` invalidates `a` and transfers the handle responsibility to
  `b`; the underlying object identity is unchanged.

<a id="P25.5.4.1"></a>

### 5.4 Codegen gate (retired at rev 2)
- The class runtime landed in Phases 26–27, so class instances lower normally;
  no E2606 gate is emitted. (Pre-rev-2 text gated codegen here.)

<a id="P25.5.5.1"></a>
### 5.5 Comparing class handles (rev 5, A25-04)

- `==`, `!=`, `<`, `<=`, `>`, `>=` are **not defined** on class operands
  (E0301; Phase 50 §3.2 P50.3.2.4). A class has identity, not value.
- **Identity.** `address_of(a) == address_of(b)` is true iff `a` and `b` name the
  same object, whatever their static types (a `Dog` and the `Animal` view of the
  same object compare equal; two objects with equal fields do not).
  `address_of` of a class value is the address of the *object*, not of the
  binding that holds the handle.
- The address is stable for the object's lifetime because the collector is
  non-moving (Phase 18 invariant 3). A collector that moves objects must give
  identity a stable form before this rule can hold.
- The result is a plain `usize`: comparing it needs no `trusted`. Making a
  pointer from it (`Ptr<T>.from_address`) requires `trusted` (Phase 40) and
  carries no validity, alignment or type guarantee.
- **Value comparison** is whatever `Equatable`/`Comparable` the class
  implements (`.equals(...)`/`.compare(...)`, Phase 50 §3.2); the language
  provides none.
- `is` tests compatibility with a type, not equality of type; equality of the
  dynamic types of two values is not provided.

---

## 6. Invariants

1. `class` has stable identity/reference semantics; it never becomes a value
   type later.

<a id="P25.6.2"></a>

2. `struct` never silently becomes a reference type.
3. Assigning a class value does not clone the object.
4. Upcasting preserves dynamic object identity; no object slicing.

<a id="P25.6.5"></a>

5. `class` does not imply tracing GC; storage stays a separate axis.

<a id="P25.6.6"></a>

6. Access (`read`/`write`/`move`) remains valid and orthogonal for handles.

---

## 7. Diagnostics

<a id="P25.5.2.3"></a>
<a id="P25.5.2.4"></a>
<a id="P25.7.E2607"></a>

| Code | Meaning |
|---|---|
| E2601 | a class may have at most one base class |
| E2602 | unknown base class |
| E2603 | cyclic class inheritance |
| E2606 | retired at rev 2 (no longer emitted; class runtime landed in Phases 26–27) |
| E2607 | *(retired, rev 6)* no emitter, and Phase 26 gave the same code another meaning; the code is never reused (A26-02) |

---

## 8. Test plan

<a id="P25.8.u1"></a>

| Category | Cases |
|---|---|
| parse/pretty | class decl, fields, methods, `implements`, `extension` |
| typecheck | handle assignment aliasing; upcast accepted |
| compile-fail | multiple base → E2601; cyclic → E2603 |
| codegen | class values lower on both backends (E2606 gate retired at rev 2) |
| alias | two handles of overlapping type considered aliasing |

---

## 9. Acceptance (DoD)

1. `class` parses, resolves, and type-checks with reference semantics.
2. Upcast rules are enforced; no slicing.
3. Class instances lower through the Phases 26–27 runtime (E2606 gate retired at rev 2).
4. Reference-aware alias behavior is demonstrated by a test.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Temptation to implement a value-semantics shortcut | Explicitly forbidden by `docs/design/class-memory-model.md`. |
| Gate leaking into miscompile | Retired at rev 2 with the gate; class lowering is covered by both-backend tests. |
| Alias regression | Reference-aware alias tested against Phases 12/23 cases. |

---

## 11. Frozen decisions

1. `class` is an identity/reference type, frozen now.
2. Assignment copies the handle; identity is preserved.
3. Single base class; multiple interfaces.
4. Storage and Access are orthogonal to class identity.
5. (Retired at rev 2.) Class runtime/codegen shipped in Phases 26–27; no gate remains.

## 12. Open decisions

<a id="P25.12.u1"></a>

- Constructor / base-initialization syntax and order.
- Abstract classes and `final`/`sealed`.
- ~~`equals`/identity comparison operators~~ — resolved at rev 5 (§5.5).
- Physical handle representation (ABI).
