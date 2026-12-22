# Phase 41 — Generic Storage Utilities

> **Revision:** 18 · **Spec:** frozen
> **Implementation status:** Done (with recorded deferrals) (rev 18, I1/I2 implemented: aggregate-return loans implemented (A41-14); move-only views and G12-G14 unchanged) - details: [`docs/status/phase-41.md`](../status/phase-41.md)

<!-- revision-notes -->
> **Revision:** 18 (frozen, 2026-11-25; I1/I2; implemented): A return aggregate containing a view carries the view source loan. Struct, tuple, enum, optional and Result wrappers do not sever it. Moving, replacing or dropping the source while that loan is live is rejected by the existing access/scope diagnostics. This closes A41-14 without enabling Copyable views or completing G12-G14.

> **Revision:** 17 (frozen) - rev 17 (2026-11-20, Phase 54 54-B1; **specified, not implemented**): P41.3.7 gains the `[T] -> Slice<T>` conversion's loan rule. A view of a **named** `[T]` owner carries a loan on the owner's root by the normal access rule (`read`/`write` view = read/write loan; E1101/E1102 check the conflicts), is not a temporary and is not E5410; a named owner at a `move Slice<T>` parameter is **E5410**. A view of a **literal** `[T]` temporary carries a loan that lasts to the end of the enclosing statement or compound construct (Phase 16 §5.1), and a result that can carry that loan and is bound, returned or stored is **E5410**. No new code. No Rust is part of this revision.
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 16 (frozen) - rev 16 (2026-11-20, spec change; **specified, not implemented**): P41.3.10 states what a **library** view needs. A function whose result is declared as a view of its receiver (`Array.slice`, `iter`, `get`) carries a loan on that receiver, as a `-> write T` place does, so moving, dropping or reallocating the owner while the view is live is E1101/E1102; and an owner that comes from a call (`Array.with_capacity`, a function result) is a view root like a locally built one. Closes the gap A41-09; it blocks any real free (Phase 20 §13 level 1). No other rule changes.
>
> **Revision:** 15 (frozen) — rev 15 (**BLK-3 slice 3**, 2026-11-19, spec only; `docs/design/blk-3-borrowing-returns.md` §11): the access of the **receiver** may name the field it covers, `function velocity(write self.velocity): write Velocity` (`read self.position`, `write self.velocity`; `move self.field` is accepted by the grammar and refused by the checker, E4110, until the partial move of a receiver is specified). The access of the call to its receiver, and so the loan a place-returning call registers, are confined to that **path**: two accessors of one item with disjoint paths can be bound together, two on the same path (or one on a prefix of the other) still conflict (E1102), and a `read` path is no longer a read of the whole receiver. The body is held to the declaration: the argument of `place(..)` must be rooted at the path (**E4110**), and any other use of `self` outside the path is **E1001**. A name that is not a field of the receiver is the ordinary unknown-field error. No path means the whole receiver, as before. An interface slot is declared with the whole receiver: it cannot name a path, because an interface does not know the fields of its implementers (a path on a slot is **E4110**); an implementation may declare a narrower path, which is sound because a call through the interface borrows the whole receiver. No new diagnostic code, and no new keyword. Implemented 2026-11-19 (BLK-3 slice 3): `Param.path`, `TypeTables::receiver_paths`, the loan path in the MIR place binding. Fixtures `tests/layers/place_two_fields_disjoint.tn`, `query_two_columns.tn` and `tests/typecheck/place_*_path*`, `place_move_path_e4110`, `place_slot_path_e4110`, `place_self_outside_path_e1001`.
>
> **Revision:** 14 (frozen) — rev 14 (A50-owning-storage-16, 2026-11-19): a function that returns a place (`-> write T`, plain `T`) must take **`write`** access to what it borrows from - its **first parameter** (the receiver of a method). The loan a caller registers for the place is a `Write` on that argument, so a `read` (or unmarked) first parameter would let a caller that only holds a read binding write through the result. A declaration whose first parameter is not `write` is **E4110** at the function name (the place-misuse code, no new code); a function with no parameter is unaffected, and `write T?` and `write Slice<T>` (not places) are unaffected. Measured: no declaration in the corpus or the library breaks the rule. Tests `tests/typecheck/place_read_receiver_e4110.tn` and `place_read_first_param_e4110.tn`; CHANGELOG 2026-11-19.
>
> **Revision:** 13 (frozen) — rev 13 (**BLK-3, slice 1**; spec change, `docs/design/blk-3-borrowing-returns.md`): a plain `-> write T` return is a **place**, not a copy. P41.3.8 states the rule: the ABI returns a `Ptr<T>`; the body ends in the **`place(p)`** builtin (typed `write T`, usable only inside a `trusted` declaration, otherwise E4001); `let write v = <call>` binds the pointee, so `v.f = 1` writes the storage and `v = value` destroys the old target once and writes the new. Any other use of such a result (a chained `call().f = v`, an argument, a `return`) is **E4110**, re-worded; the copy-reading bookkeeping is gone. The binding has the `write` access, so the borrowed-move rule refuses moving/returning/storing it (**E2510**), and the borrow lives as long as the place: a second `write` on the receiver or moving/dropping the owner while the place is live is **E1102** (a second `write`), **E1101** (a read or a move of the owner) and **E1103**. An **interface slot** declared `-> write T` is a place as well (the itable carries a `Ptr<T>`; an implementation that declares `: T` is **E2505**, the existing signature-mismatch code), so `UniquePtr::deref_write` - which *is* the `ops.DerefWrite` implementation - becomes a place too. The place ABI is by declaration: a **plain** `T` only. `write T?` (`Rc`/`Arc::get_mut`) keeps the value ABI and does not require `place`. Out of scope and refused with E4110: a function value of type `-> write T` and `write T?`; a zero-sized `T` is accepted. Forwarding a `-> write T` result (`return u.deref_write()`) is refused in this slice; measured: **0 occurrences** in the corpus, the library and the manual. The frozen C backend reports **E9003** for the call (never an ICE); `tn check` stays green. No other rule changes.
>
> **Revision:** 12 (frozen) — rev 12 (A41-08): P41.3.7 states the rule the view result needed. A call whose callee declares a `read`/`write` return access yields a **view**, which owns nothing (rev 8): it may be read, forwarded as a view and **composed** (a struct/variant constructor, a tuple, an array, a `Result`), and the composed value owns nothing for that part. Copying a view into a destination that owns storage — a place (`b.h = view(p)`), an owned `return`, or a `move` parameter — is **E2510** (Phase 28's borrowed-value diagnostic), because the destination and the view's owner would destroy the same content; a `Slice<T>` result is exempt (a view by type). No new diagnostic code.
>
> **Revision:** 11 (frozen) — rev 11 (A41-04, A41-05; text only, no behaviour change): §4 states the forms the compiler accepts: `T.allocate(count)` and the **trusted** range helpers `T.drop_range(addr, n)`, `T.move_range(dst, src, n)`, `T.relocate_range(dst, src, n)` over `usize` addresses (a safe utility over `RawColumn` is **not** provided; the helpers need a `trusted` boundary, E4001). Decision 10 no longer defers the per-element glue to Phase 28: `relocate_range` and `move_range` run the element's move glue for a movable type (Phase 37). Decision 12's S1/Phase 28 owners are updated (modules exist, Phase 43), and E4103 is recorded as what it is: `allocate` of a type with no representable layout.
>
> **Revision:** 10 (frozen) — rev 10 adds P41.3.9: a `RawColumn<T>` does not drop its
> elements automatically (the owner calls `T.drop_range`), and `set`/`push` consume
> their value (a non-`Copy` value is moved, E0801 on a later use; a `@fixed_address`
> value is E4010). No other rule changes.
> **Revision:** 9 (frozen) — rev 9 adds **E4110** (§7, provisional): a store through a
> `-> write T` return is refused, because the call yields a copy and real write-return
> aliasing is BLK-3 (self-hosting subplan). Until BLK-3 lands, E4110 replaces the silent
> loss; it is removed with that change. No other rule changes.
> **Revision:** 8 (frozen) — rev 8 records that the **return-access intent**
> (`: read T` / `: write T` on a function or method signature) landed, discharging the
> rev-5 deferral's dependency: a call whose callee declares a `read`/`write` return
> yields a **view**, so a caller's binding acquires no drop obligation (`RawColumn::get_mut`,
> the accessor that deferral blocked, remains a Phase 41 follow-up whose trigger is
> now met; a true reference return *type* is still not modelled). rev 7 records that the trusted range helper
> `T.drop_range(addr, n)` is implemented: it runs the drop glue of `T` for `n`
> elements at the address on both backends (the element-aware loop its Phase 37
> move counterpart uses). Its earlier no-op form was justified by the absence of
> any `NeedsDrop` user type; as of **Phase 50 rev 23 / P50-07-R4** a library
> type can declare a destructor (`core.ops.Drop`), so an owning type can destroy its
> pointee exactly once before releasing the storage. No other Phase 41 surface,
> deferral, or rule changes. rev 6 records an owner/dependency/trigger for each
> frozen deferral and the diagnostic for the missing members (G09 disposition;
> no implementation change). rev 5 realization note: the design's "library-first"
> intent (design §46–§48) assumes a module/standard-library mechanism and
> `read T`/`write T` *reference* return types. Neither exists yet (module system
> is self-hosting item S1, design §23; `TypeRef` has no access qualifier), so
> Phase 41 is realized as **compiler-provided generic builtins** until modules
> land. Deviations are recorded in §11.

</details>
> **Dependencies:** Phase 39 (tuple packs/distinct/ZST), Phase 40 (unsafe/pinning),
> Phase 37 (relocation), Phase 38 (TypeInfo)
> **Inputs:** `TypeInfo`, relocation properties, narrow unsafe primitives, packs
> **Outputs:** `TypeSet<T...>`, `RawColumn<T>`, typed allocators, typed storage,
> `move_range`/`drop_range`/`relocate_range`, stable storage.
> **Estimate:** 8–12 weeks

---

## 1. Objective

Build **reusable library abstractions** on top of the type metadata, relocation
properties, and narrow unsafe layer. These are library facilities, not compiler
primitives; they are promoted into the language only if the library
implementation proves inadequate.

---

## 2. Scope

**In scope**
<a id="P41.2.1"></a>
<a id="P41.2.2"></a>
- `TypeSet<T...>` (library): `contains<T>()`, union, intersection, difference,
  `is_subset_of`, `intersects` — implemented over type packs / `TypeId` /
  type-`comptime`.
- `RawColumn<T>` (library): `len`, `get`/`get_mut` with `read`/`write` receivers,
  over a small audited unsafe core.
<a id="P41.3.2"></a>
<a id="P41.4.3"></a>
<a id="P41.4.4"></a>
<a id="P41.4.5"></a>
- Typed allocators and typed storage helpers: `allocate<T>(count)`,
  `drop_range<T>`, `move_range<T>`, `relocate_range<T>`.
<a id="P41.5.1"></a>
- Stable storage for `@fixed_address`/`@fixed_after_pin` types.

**Out of scope**
- Compiler primitives for `TypeSet`/`RawColumn` (library-first).
- ECS-specific concepts (that is the validation project).

---

## 3. Data model

<a id="P41.3.1"></a>
```text
TypeSet<T...> = set over TypeIds
RawColumn<T>  = { data, len, cap } over T (audited unsafe internals)

relocate_range<T>(dst, src, count):
    if TriviallyRelocatable<T>: bulk memmove
    elif Movable<T>:            per-element move_fn
    else:                       require stable-address storage
```

---

## 4. Interfaces

<a id="P41.3.4"></a>
<a id="P41.3.5"></a>
```text
TypeSet<T...>::contains<U>() -> bool
TypeSet<T...>::union / intersection / difference / is_subset_of / intersects

RawColumn<T>::len(read self) -> usize
RawColumn<T>::get(read self, i) -> read T
RawColumn<T>::get_mut(write self, i) -> write T

T.allocate(count) -> RawColumn<T>
T.drop_range(addr, n)                  // trusted; addr: usize
T.move_range(dst, src, n)              // trusted; dst, src: usize
T.relocate_range(dst, src, n)          // trusted; dst, src: usize
```

**Postconditions**
<a id="P41.4.1"></a>
- `relocate_range` selects bulk/per-element/reject per Phase 37 properties.
- `RawColumn` access goes through the normal `read`/`write` Access rules.
<a id="P41.3.6"></a>
- No double-drop or use-after-move.
<a id="P41.3.7"></a>
- (rev 12, A41-08; qualified by rev 13) A call whose callee declares a **`read`** return
  access yields a **view**, which owns nothing (rev 8, P41.3.5); a `write` return access yields
  a **place** (P41.3.8). A view may be read, forwarded as a view and
  **composed** (a struct/variant constructor, a tuple, an array, a `Result`); the composed value
  owns nothing for that part. Copying a view into a destination that owns storage — a place
  (`b.h = view(p)`), an owned `return`, or an owning `move` parameter — is **E2510** (Phase 28's
  borrowed-value diagnostic), because the destination and the view's owner would each destroy the
  same content. A `Slice<T>` result is exempt: it is a view by type (Phase 54).
  - (rev 17, Phase 54 54-B1) **A view of an owned `[T]` carries a loan by source.** A **named** `[T]`
    owner converted to `read`/`write Slice<T>` at a Phase 03 §5.9a site is a loan on the owner's root:
    a read view registers a read loan and a write view a write loan, the owner is not moved, and the
    existing access analysis checks the conflicts (E1101/E1102) for the view's last use. It is not a
    temporary and not E5410; the owner is usable again after the view dies. A named owner at a `move
    Slice<T>` parameter is **E5410** (the owner is not moved, so E0801 does not apply). A **literal**
    `[T]` temporary's view lives to the end of the enclosing statement or compound construct (Phase 16
    §5.1: the loop for a `for` operand, the selected arm/branch for `match`/`if let`, per iteration for
    `while let`, the condition evaluation for a plain `while`); a result that can carry the loan and is
    bound, returned or stored is **E5410**. The conversion itself is Phase 03 §5.9a; this bullet is the
    loan half that belongs to this phase.
<a id="P41.3.8"></a>
- (rev 13, BLK-3 slice 1) **A `-> write T` return is a place.** The call yields access to the
  callee's storage, not a copy:
  - *ABI*: the function returns `Ptr<T>` (one word); the declared type stays `T`. The body must
    end in `place(p)`, a builtin typed `write T` that only a `trusted` declaration may call
    (outside it, **E4001**). There is no other way to produce the result: a `return` of any
    other operand is **E0301** ("a `-> write T` function must return `place(..)`"), so a copy
    cannot be returned silently - and a `-> write T` function can only be written in a `trusted`
    declaration.
  - *Binding*: `let write v = <call>` binds **the pointee**. `v.f = 1` writes the storage;
    `v[i] = x` writes an element; `v = value` destroys the old target **once** and writes the
    new value; reading `v`/`v.f` loads from the storage. The binding owns nothing and is never
    dropped.
  - *Refused*: any other use of a `-> write T` result is **E4110** - a chained `call().f = v`
    or `call() = v`, an argument, a `return`, or a `write self` receiver. The result must be
    bound by `let write` (or read in place, for a copy out).
  - *Receiver (rev 14)*: the function takes `write` access to what it borrows from, its first
    parameter; a `read` or unmarked one is **E4110** at the declaration.
  - *Receiver path (rev 15)*: the receiver's access may name the field it covers - `write self.velocity`,
    `read self.position`. The call's access to the receiver, and the loan the place it returns holds, are
    confined to that path, so two accessors of one owner with disjoint paths are usable together and the
    same path (or a prefix of it) is **E1102**. The argument of `place(..)` must be rooted at the path
    (**E4110** otherwise) and any other use of `self` in the body is **E1001**. `move self.field` is
    accepted by the grammar and refused here (**E4110**): the partial move of a receiver is not specified.
    No path: the whole receiver. An interface slot is declared with the whole receiver: it cannot name a path, because an interface does not know the fields of its implementers (a path on a slot is **E4110**); an implementation may declare a narrower path, which is sound because a call through the interface borrows the whole receiver.
  - *Escape*: the binding is a `write` access, so the borrowed-move rule refuses `let v2 = v`,
    `return v` and `b.h = v` for a value with drop glue (**E2510**); a `Copy` payload may be
    copied out.
  - *Lifetime*: the borrow lives as long as the place. A second `write` on the receiver (a
    `push` that may reallocate) is **E1102**, reading the owner is **E1101**, and moving the
    owner is **E1101** at the move (plus **E1103** at the binding) while the place is live (the
    access analysis; Phase 11/13). The loan is registered on the call's receiver and ends at the
    place's last use; a place bound from an inline `place(p)` has no tracked owner.
  - *Scope*: a plain `T` only, by declaration. An **interface slot** declared `-> write T` is a
    place too: the itable slot carries a `Ptr<T>`, and an implementation that declares `: T`
    is **E2505** (signature mismatch), so `UniquePtr::deref_write` - the `ops.DerefWrite`
    implementation - is a place. `write T?` (`Rc`/`Arc::get_mut`) keeps the **value** ABI: it
    is not a place, its `trusted` bodies keep returning the optional by value, and `place(..)`
    is not required there; `write Slice<T>` keeps the value ABI too (a slice is a view by type).
    A function value of type `-> write T` is refused (E4110). A **dynamic call** of a `-> write T`
    slot or virtual method (an interface value, an overridden class method, or a generic bound
    instantiated with an interface value) is a place too: the itable thunk and the vtable entry
    return the `Ptr<T>`, and the call result is that pointer. A call through a generic *bound*
    resolves to the concrete method and is a place. A zero-sized `T` is accepted (the pointer stays valid and no storage is
    touched).
  - *Backends*: the LLVM backend realizes the place as an **indirect local** (A45-10); the
    frozen C backend reports **E9003** for the call (never an ICE), so `tn check` is green and
    `--emit-c` is where the refusal appears.
<a id="P41.3.9"></a>
- (rev 10) A `RawColumn<T>` does not drop its elements when it goes out of scope: it
  records no initialized length, so the owner releases them with `T.drop_range(col, n)`.
  `set(i, v)` and `push(v)` consume `v` like a `move` parameter: a non-`Copy` `v` is
  moved (a later use of its source is E0801), a live `@fixed_address` `v` is E4010, and
  `Copy` elements are unchanged.

---

<a id="P41.3.10"></a>
**Library views (rev 16).** A function (or method) whose result is declared as a view of its receiver - a `read`/`write` result, a `Slice<T>`, or an iterator that borrows the receiver, such as `Array.slice`, `Array.iter` and `Array.get` - **carries a loan on that receiver** for as long as the result is live, exactly as a `-> write T` place does (P41.3.8): a later `write` of the owner, a move of the owner, its drop, or an operation that may reallocate it (`push`, `reserve`, `clear`) while the view is live is **E1101** or **E1102**. The loan is declared by the signature, so it applies to library bodies the checker does not read. An owner that is the **result of a call** is a view root like a locally constructed one (before this revision only a locally built owner was one, so `let v = mk().slice()` and `Array.with_capacity(..)` escaped the check). Probe `A41-09`; the defect that motivates it is that a real free would leave the view dangling.

## 5. Algorithm

1. `TypeSet` uses `comptime` over packs to compute membership/set operations at
   compile time; runtime representation is a compact bitset/`TypeId` set.
2. `RawColumn<T>` wraps a typed allocation (Phase 40) and exposes safe `get`/
   `get_mut`; internal unsafe is small and audited.
3. Typed allocators thread `layout_of(T)` (size, align) into the allocators.
4. `move_range`/`drop_range`/`relocate_range` dispatch on the Phase 37
   `RelocationInfo`/`NeedsDrop` of `T`.
5. Stable storage honors `@fixed_address`/`@fixed_after_pin` (never relocated).

---

## 6. Invariants

1. These are library facilities; no ECS-specific compiler support.
2. `relocate_range` never violates relocation properties.
<a id="P41.6.1"></a>
3. No double-drop or use-after-move.
4. `RawColumn` honors `read`/`write` access semantics.
5. Stable storage is never physically relocated.

---

## 7. Diagnostics

<a id="P41.2.3"></a>
<a id="P41.3.3"></a>
<a id="P41.4.2"></a>
| Code | Meaning |
|---|---|
| E4101 | `relocate_range` on a `NonMovable` element |
| E4102 | `RawColumn` bounds violation |
| E4103 | `allocate` of a type with no representable layout |
| E4104 | a `TypeSet` set operation requires a `TypeSet` operand |
| E4110 | a `-> write T` result used other than as the initializer of a `let write` binding (a chained store/argument/return/`write self` receiver); the result is a place (P41.3.8), not a value |

<a id="P41.7.1"></a>
Not-yet-provided members are **not** accepted: a call to a deferred member
(`col.get_mut(i)`, `col.set_unchecked(i, v)`) reports **E0302** (field access
on a non-struct) / **E0304** (value is not callable), never a silent fallback.
There is no accepted-but-unsupported
source form for in-place capacity growth or library-source realization — the
surface does not exist yet (see §11.12).

<a id="P41.7.2"></a>
**E4110 (rev 13, BLK-3 slice 1).** A call whose declared return access is `write`
(`-> write T`) yields a **place** (P41.3.8), which is not a value: it cannot be
stored, passed, returned or used as a receiver. The one accepted form is the
initializer of a `let write` binding (the place); a read of it is a copy from the
storage:

- `let write v = call();` - the place; `v`, `v.f`, `v[i]` read/write the storage;
- `let v = call();` - a copy of the pointee into an owned local (legal for a
  `Copy` payload; for a payload with drop glue the copy is refused by P41.3.7);
- anything else - a chained `call() = v`, `call().f = v`, `call().m()` for a
  `write self` method, an argument, or a `return` - is E4110 at that expression.

Refused in this slice with the same code: `write T?` (an optional place, the
`Rc`/`Arc::get_mut` shape) and a function value of type `-> write T`. An interface
slot declared `-> write T` is a place (through the itable too); an implementation
that declares `: T` for it is **E2505**. The frozen C backend reports E9003 for the
call.

---

## 8. Test plan

<a id="P41.8.1"></a>
| Category | Cases |
|---|---|
| run-pass | `TypeSet` membership/set ops; `RawColumn` push/get/get_mut; `relocate_range` on trivial vs movable vs non-movable |
| compile-fail | E4101 |
| unit | range helpers over `RelocationInfo`; stable storage |

---

## 9. Acceptance (DoD)

1. `TypeSet`/`RawColumn`/typed allocators/relocation helpers are usable from
   library code.
2. Relocation helpers respect type properties (bulk/per-element/reject).
3. No double-drop / use-after-move.
<a id="P41.9.4"></a>
4. No compiler changes are required to use them.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Premature promotion to compiler primitives | Library-first; promote only if proven inadequate. |
| Unsafe bugs in `RawColumn` | Keep the unsafe core tiny and covered by tests. |
| Performance regressions | Bulk relocation for trivially-relocatable elements. |

---

## 11. Frozen decisions

<a id="P41.2.4"></a>
1. `TypeSet`/`RawColumn`/typed storage are library facilities (design §46–§47).
2. Relocation helpers dispatch on Phase 37 properties.
3. Stable storage is required for address-sensitive/non-movable types.
4. No ECS-specific compiler hooks.
5. (rev 2) Until a module system exists (S1), the Phase 41 facilities are
   realized as **compiler-provided generic builtins** (`TyKind::TypeSet`, and
   `RawColumn`/allocators in later increments) rather than TypedNative library
   source; they are promoted back to library form when modules land.
6. (rev 2) Accessors return **values**, not `read T`/`write T` references, until
   reference return types exist: `RawColumn::get(i) -> T` (read-copy) and a
   `set(i, v)` writer; the spec's `get_mut(...) -> write T` is deferred.
7. (rev 2) `TypeSet<…>`'s value ABI is a heap slice of the element `TypeId`s;
   membership/set operations are compile-time (the pack is carried by the type),
   so the runtime slice is only needed for `contains(TypeId)`.
7a. (A41-03) In v1 a `TypeId` is a plain `i64` (the Phase 35 contract, `T.typeid(): i64`), so
   `contains(id)` takes any `i64`: an integer that is not a type identity is absent, not a
   type error. A strongly typed `TypeId` (a `distinct i64`, Phase 39) would change the
   Phase 35 and 41 contracts and is a future spec change, not a v1 rule. Pinned by
   `tests/storage/type_set_typeid_is_i64.tn`.
8. (rev 3) `RawColumn<T>` shares the slice ABI (`{ T* ptr, int64_t len }`) and
   its **capacity equals its length** in this increment: there is no growth
   (`push`) or reallocation, so `capacity()` reports `len()`.
<a id="P41.3.8"></a>
9. (rev 3) Checked `get`/`set` emit a runtime `tn_bounds_check` (abort on
   violation); a constant negative index is a compile-time **E4102**.
   `get_unchecked` is trusted-only. `set_unchecked` is not yet provided.
10. (rev 3) `relocate_range` uses bulk `memmove` for a trivially-relocatable element type; (rev 11) a
    movable element type runs its generated move glue per element (Phase 37, `tn_move_range_<T>`); a
    non-movable element is **E4101**.
    (rev 7) `drop_range` is implemented on both backends (it runs the
    drop glue of `T` for `n` elements at the address).
<a id="P41.3.7"></a>
11. (rev 4) `push` is **functional** (`col = col.push(v)`), not a `write self`
    mutation, and grows by allocating a fresh `len + 1` buffer each call
    (O(n) per push); in-place capacity doubling is deferred until the language
    can express a mutable receiver for builtin generic types.
12. (rev 5; owner/dependency/trigger recorded rev 6) Frozen deferrals:
    - `get_mut`/`write T` accessors — dependency: `read T`/`write T` *reference
      return types* (they do not exist); a call is **E0302**/**E0304** (§7).
    - in-place capacity growth/reallocation — dependency: a mutable
      (`write self`) receiver for builtin generic types; `push` stays functional
      (rev 4).
    - per-element `move_fn`/`drop_fn` glue — (rev 11) landed: the move half is Phase 37's
      per-element glue and the drop half is `drop_range` (a library destructor, Phase 50 rev 23).
    - realization as TypedNative library source — (rev 11) modules exist (Phase 43), so the
      remaining dependency is the Phase 50 library contract; the compiler-builtin realization
      (rev 2) is the interim form.
    Stable storage is provided by Phases 37/40 (`@fixed_address` never moved;
    `pin` heap storage).

---

## 12. Open decisions

<a id="P41.2.5"></a>
- Runtime representation of `TypeSet` (bitset vs. sorted `TypeId` list).
- Whether typed allocators expose allocator traits/policies.
- `RawColumn` growth strategy and capacity semantics.


<a id="P41.3.7a"></a>
## I1/I2 borrowed-result contract (2026-11-25)

A return aggregate containing a view carries the view source loan. Struct, tuple, enum, optional and Result wrappers do not sever it. Moving, replacing or dropping the source while that loan is live is rejected by the existing access/scope diagnostics. This closes A41-14 without enabling Copyable views or completing G12-G14.
