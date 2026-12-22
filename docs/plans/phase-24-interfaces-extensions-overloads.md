# Phase 24 — Interfaces / Extensions / Method Calls / Overloads

> **Revision:** 28 · **Spec:** frozen
> **Implementation status:** Partial — detalhes e histórico: [`docs/status/phase-24.md`](../status/phase-24.md)
> **Dependencies:** Phase 22 (generics), Phase 23 (alias)
> **Inputs:** AST, resolution, type tables, generic monomorphization
> **Outputs:** `interface` declarations, nominal `implements`, `extension` blocks,
> UFCS/method-call resolution, explicit `overload` groups, built-in iteration
> protocol, `<T: I>` generic constraints — all with **static dispatch**.
> **Estimate:** 6–8 weeks

<!-- revision-notes -->
> **Revision:** 28 (frozen) - rev 28 (BLK-3 slice 3, 2026-11-19, Phase 41 rev 15): a receiver path, `read self.path` or `write self.path`, is not part of the conformance signature: an interface slot is declared with the whole receiver and a path on a slot is **E4110** (the interface does not know the fields of its implementers); an implementation or an override may declare a narrower path, which is sound because a call through the interface borrows the whole receiver. No new E2505 case. Implemented 2026-11-19 (BLK-3 slice 3): `Param.path`, `TypeTables::receiver_paths`, the loan path in the MIR place binding.
>
> **Revision:** 27 (frozen) - rev 27 (BLK-3 slice 2, 2026-11-19): `for write x of operand` has a **mutable iteration protocol**, so the E2402 of rev 16 is now the error for an operand that does not provide it. The protocol is a structural pair on the iterator type: `has_next(read self): bool` and `next(write self): write E` (a place, Phase 41 P41.3.8; `E` is plain, never `E?`). A type's `next` is the mutable one when it is `write self`, returns a place and the type has `has_next`; the by-value `next(): E?` is a different declaration and one type has one `next`. Resolution of a `for write` operand: the pair, else `iter_mut(write self)` whose result has the pair (the collection form, the S19 shape for `write`), else **E2402**. The loop is lowered with no store-back (`it.has_next()`, then `let write x = it.next()`), so `break`, `continue`, `return` and `try ... else` need no special path; the place's loan on the iterator ends at its last use, and the collection form holds a write loan on the collection for the whole loop. Only a simple binding is accepted; a destructuring pattern over a place is refused (E2402) until the query item is designed. `for x of` over a mutable-protocol iterator is **E2401** (with a note naming `for write`). Builtin `Slice`/fixed-array `for write` keeps the store-back of Phase 13 and `Range` stays E1301. No new diagnostic code. Design record `docs/design/blk-3-borrowing-returns.md` §10; CHANGELOG 2026-11-19.
>
> **Revision:** 26 (frozen) - rev 26 (S21, 2026-11-15): a `function` member declared in a **`struct` body** is an **inherent method** of the type, exactly as a member of an anonymous `extension StructName { ... }` is: tier 1 of §5.3, `Self` is the type at its own declaration parameters, monomorphized per receiver instantiation. A member without the `self` shorthand is an **associated function** (`Name.make(args)`); one with a receiver is an instance method. The `class` body follows the same rule, so the two type declarations read the same (a class body's receiver-less member used to be unreachable, **E3506**). A `virtual`/`override` member of a struct body is **E2605** (only class methods dispatch) and a body method obeys the attribute rules of an extension method. Tests `tests/layers/struct_methods.tn`, `tests/classes/associated_function_in_body.tn` and the compile-fail `tests/layers/struct_method_virtual_e2605.tn`; CHANGELOG 2026-11-15.
>
> **Revision:** 25 (frozen) - rev 25 (S19, 2026-11-15): the `for...of` protocol resolves in **two steps**. The operand is first tried as an iterator (a struct/class with `next(): E?`), which is what v1 implemented; when it has no `next`, the operand is a **collection** and its `iter()` is called, the loop advancing the iterator that call returns. The `iter` receiver must be a `read` (or unmarked) borrow - a `write self` adapter would mutate a collection the caller reads - and the call's result must itself carry the `next` protocol, otherwise the loop keeps **E2401**. The collection is **borrowed, not consumed**: `for x of coll` leaves `coll` usable (the consuming form is Phase 28's). `for write` over either shape stays **E2402** (§5.6.3) and a `for...in` protocol is unchanged. Tests `tests/layers/for_collection_iter.tn` (the library `Set`, a user collection with only `iter()`, and the explicit `coll.iter()` form) and `for_collection_iter_not_iterator_e2401.tn` (an `iter()` that does not yield an iterator); CHANGELOG 2026-11-15.
>
> **Revision:** 24 (frozen) - rev 24 (S18, 2026-11-12) lifts the comparison operators out of
> the "operator overloading" exclusion: `==`/`!=` on a type that conforms to
> `core.cmp.Equatable` dispatch to its `equals` method at the ordinary method tier (Phase 50
> rev 100). Every other operator stays out of scope, and the ordering half is a separate
> increment.
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 23 (frozen) — rev 23 (A24-04, owner decision 2026-11-07): the third tier of §5.3 is implemented. When no inherent, `extension` or `implements` method applies to `x.f(args)` and a free function `f` (a plain `function`, not an `overload` group) is visible at the call site, the call is `f(x, args)`: the function's first parameter takes the receiver with its declared access (`read`/`write`/`move`) and the usual argument checks, and a generic `f` is inferred as in a plain call. It applies only if that call type-checks; otherwise the ordinary no-method error stays (**E2801**, or **E0302** on a primitive receiver). A method of tiers 1-2 always wins over the free function. The rewrite is made by the resolver (`Resolution::ufcs_rewrites`), chosen by the checker (`CheckResult::ufcs_calls`) and lowered by HIR; analyses that walk the AST before HIR (the closure-escape scan) still see the method-call form. Fixtures `tests/interfaces/ufcs_*.tn`.
>
> **Revision:** 22 (frozen) — rev 22 (A24-08, owner decision 2026-11-07): conformance is recorded per type definition, not per instantiation, so an `implements` block for a generic type must use the type's own parameters (`Box2<T> implements I`). A block with concrete arguments (`Box2<i32> implements I`) is **E2407** at the declaration, and its methods are not checked; before, `self` kept the free parameter `T` inside the methods and they failed with E0301 (E2505 for a `Self` result). Per-instantiation conformance (specialization) is not specified.
>
> **Revision:** 21 (frozen) — rev 21 (Phase 52 rev 2, A52-08): an interface may declare a method **without a receiver**. It is an associated function of the implementers, called as `Type.name(args)` and, through a `T: I` bound, as `T.name(args)`; it has no itable slot, so an interface that declares one is not object-safe (**E2506** as a value type). Implementers' itables skip the slot in both backends. The first consumer is `core.default.Default`. Fixtures `tests/interfaces/associated_function_*.tn`. No other interface rule changes.
>
> **Revision:** 20 (frozen) — rev 20 (A24-03, 2026-11-05): retires four rows of the §7 table that no check emits and whose conditions another code already covers (A24-03): **E2404** (a protocol method signature mismatch is **E2505**; a wrong `next` shape for `for...of` is **E2401**), **E2503** (duplicate/conflicting `implements` is **E2403**), **E2504** (an unknown interface is the resolver's **E0202**, `cannot find type`) and **E2802** (two applicable extension candidates are **E4805**, Phase 48 §5.6; two overloads are **E2702**). The retired codes are never reused by this phase; Phase 28 keeps its own open E2503/E2504. No behaviour changed. rev 18 (S02, 2026-10-24): the extension block keyword is `extension` (was `extend`): `extension T { … }`, `extension<T> Name<T> { … }`, `export extension Name for T { … }`. The inheritance clause `extends` is unchanged. The old `extension` spelling is **E3514** with a migration hint; no coexistence (CHANGELOG 2026-10-24).

- **rev 19.** Rev 19 retires the **E2506** row "invalid default-method override" (A24-05): the code is Phase 27's "interface is not object-safe", which is what the checker emits, and no default-method override check has ever emitted it. The code is not reused for the old meaning.
- **rev 17.** Rev 17 resolves the **E2201** collision with **Phase 22**: a
  not-satisfied generic bound is **E2406**, not E2201. Phase 22 §7 owns **E2201**
  ("infinite-size (recursive) type without indirection"), so §5.5/P24.5.5.2's
  parenthetical that spelled the bound rule **E2201** and the §7 table row now
  read **E2406** — Phase 24's own `E24xx` range (E2401–E2405 were already taken).
  No rule moves; only the code name (CR-ty-05; the E2201 half of A22-05/A24-05).

- **rev 16.** Rev 16 declares §5.6.3's mutable element protocol **absent from
  v1**. The data model has only `IterProtocol = { next }`, whose `next` returns
  `Optional<E>` **by value** — no reference-returning protocol exists — so the
  yielded element cannot be written back into the iterator. A `for write` whose
  iterable resolves through the custom `next` protocol is therefore **E2402**
  (through rev 15 it was accepted with the mutation silently discarded). The
  protocol itself was **not** defined by rev 16 (it waited for the reference-return
  type; rev 27 defines it, see §5.6.3). The collection-side **E1301** (Phase 13
  §5.2/§7) is unchanged and the two codes stay separate (owner A24-02).

<a id="P24.11.rev11"></a>
- **rev 11.** rev 11 records the aggregate-equality gap found while landing the Phase 50 default-capability provider (phase-50 rev 25): bare `==`/`!=` on an aggregate value (a user enum or struct) is accepted by the equality rule but has no codegen lowering (`icmp` on an aggregate), so enum equality must be spelled with `match` or the `Equatable` protocol. Nothing else changes. Remaining (recorded): the aggregate-equality gap (bare `==`/`!=` on an enum/struct is accepted by the equality rule but has no codegen lowering; owner: the `Equatable` integration, Phase 46/50 §3.2).
- **rev 4.** Rev 4 implements the frozen §5.4 "check receiver/access" step in both overload resolvers: candidates whose demanded access exceeds call-site availability are excluded (`access_rank` compare); access-only elimination reports frozen **E2803** for methods (**E2701** for free groups); remaining ties still report **E2702**.
- **rev 3.** Rev 3 implements `function name = overload { … };` method-overload groups inside `extension` (members selected by receiver + argument types; **E2701** no match, **E2702** ambiguous, **E2703** non-member).

</details>

---

## 1. Objective

Give user types behavior and contracts **without changing usage syntax**, and
introduce the first polymorphism in the language. This phase is deliberately
**compile-time only**: interfaces are nominal, extensions associate behavior,
method calls and overloads are resolved by the compiler, and every call is
monomorphized to a concrete target. No vtables, no runtime lookup.

---

## 2. Scope

**In scope**
- `interface` declaration with required methods (no body) and default methods
  (with body).
- `interface A extends B, C` composition.
- Nominal `Type implements I { ... }` (type-attached block).
- `extension Type { ... }` behavior association (no subtyping/conformance).
- UFCS method-call syntax `x.m(args)` resolved to an associated/free function.
- Receiver form `read self` / `write self` / `move self`; receiver access is part
  of the contract.
- Explicit overload groups `function name = overload { f1, f2 };`.
- Generic constraints `<T: I>` with monomorphized static dispatch.
- Iterator protocol: `for...of` / `for...in` over custom types via a built-in
  interface; builtins stay special-cased.

**Out of scope** (later phases)
- `class`, reference/identity semantics, `extends` class inheritance, upcasts
  (Phase 25).
- `virtual` / `override` / vtables / class dynamic dispatch (Phase 26).
- Interface values / itables / heterogeneous dispatch (Phase 27).
- Operator overloading — **except** the comparison operators of Phase 50 rev 100 (`==`/`!=` on `Equatable`, `<`/`<=`/`>`/`>=` on `Comparable` when that increment lands) —, associated types, supertrait generics beyond bounds.

---

## 3. Data model

<a id="P24.3.u1"></a>

```text
Interface   = { def: DefId, name: Symbol, generics: List<DefId>,
                supers: List<DefId>, methods: List<InterfaceMethod> }
InterfaceMethod = { name: Symbol, sig: FnSig, access: Access, default: Option<Body> }

Impl        = { interface: DefId, for_type: TyId,
                methods: Map<Symbol, DefId>, span: Span }
Extension   = { id: ExtensionDefId, name: Option<Symbol>, module: ModuleId
              , exported: bool, generics: GenericParams
              , receiver_pattern: TypeRef, predicates: [Predicate]
              , methods: Map<Symbol, DefId> }        // Phase 48 §3
MethodTable = Map<(TyId, Symbol), DefId>      // inherent (a struct/class body method,
                                              // rev 26) + ACTIVE extension methods
ActiveExtensions(ModuleId) = locally declared ∪ explicitly imported (Phase 48 §5.6)
OverloadGroup = { name: Symbol, members: List<DefId> }

IterProtocol  = { next: DefId }               // next(read|write self) -> Optional<E>
IndexProtocol = { length: DefId }             // keys/indices
```

---

## 4. Interfaces

<a id="P24.4.u1"></a>

```text
resolve_interfaces(crate) -> { interfaces, impls, extensions, errors }
resolve_method_call(receiver_ty, name, arg_tys, access) -> target: DefId | error
resolve_overload(group, arg_tys, access, generics) -> target: DefId | error
resolve_for_lower(body) -> builtin lowering | protocol calls | error
```

**Postconditions**

<a id="P24.4.post1"></a>

- Every `x.m(args)` is bound to exactly one concrete `DefId`, or a diagnostic.
- Every overload group resolves to exactly one member, or a diagnostic.
- A `for...of` over a type resolves to a builtin lowering or a protocol impl.
- Only monomorphized, statically-known targets reach HIR/MIR.

---

## 5. Algorithm

### 5.1 Interfaces and nominal conformance

<a id="P24.5.1.1"></a>

- Interfaces declare methods; body absent = required, body present = default.

<a id="P24.5.1.2"></a>

- `interface Y extends X1, X2` flattens the contract (methods inherited).

<a id="P24.5.1.3"></a>

- `Type implements I, J { ... }` (type-attached block) declares conformance.
  Conformance is **explicit**: an `extension`d method never implies it.

<a id="P24.5.1.4"></a>
<a id="P24.5.1.5"></a>

- For each declared interface, every required method must be present with a
  compatible signature. Receiver access may not be **strengthened**
  (`write`→`move` is an error; `move` impl for a `write` contract is an error).

<a id="P24.5.1.6"></a>

- Default methods are monomorphized per implementing type (Self = concrete).

### 5.2 `extension`

<a id="P24.5.2.1"></a>

- `extension T { function m(...) { ... } }` declares behavior associated with the
  receiver pattern; the declaration participates in method lookup only where it
  is **active** (declared locally or explicitly imported — Phase 48 §5.6).
- Generic `extension<...>`, generic methods, named/exported extensions, and
  extension/method predicates are specified by **Phase 48**; this phase keeps
  the lookup tiers, receiver access, and explicit overloads.

<a id="P24.5.2.2"></a>

- `extension` does **not** create subtyping or conformance; it disappears in HIR
  (methods lower to associated free functions with a receiver parameter).
- The required standard-library `Result.map_error` is an ordinary **generic
  extension** over `Result<T,E>`, specified by **Phase 48** (rev 4, §5.12). It
  introduces no new lookup rule: it is resolved by the same active-extension
  candidate selection and receiver-access checks as any other extension method.

<a id="P24.5.2.3"></a>

- **A method in a type's own body (rev 26, S21).** `struct Name { field: T, function m(read self)
  -> R { ... } }` is the same declaration as `extension Name { function m(read self) -> R {
  ... } }`: the method is **inherent** to the type (tier 1 above), `Self` is the type at its own
  declaration parameters, and it is monomorphized per receiver instantiation. A member without
  the `self` shorthand is an **associated function** (`Name.make(args)`), as in an `extension`
  or an `implements` block; one with a receiver is an instance method. A `class` body follows the
  same rule, so `struct` and `class` read the same. Because an inherent method does not dispatch,
  a `virtual`/`override` member of a struct body is **E2605** (Phase 25 §7) - never a silently
  inert modifier - and a body method obeys an extension method's attribute rules.

### 5.3 Method calls (UFCS)

<a id="P24.5.3.1"></a>

- `x.m(args)` resolves against, in order:
  1. inherent/extension methods on the receiver type,
  2. methods contributed by `implements` blocks,
  3. free functions whose first parameter type is the receiver type (UFCS; since rev 23 only when tiers 1-2 find no method and the call `f(x, args)` type-checks).

<a id="P24.5.3.2"></a>
<a id="P24.5.3.3"></a>

- Access on the receiver must be satisfied (`read`/`write`/`move`). A single
  (non-overload) call whose call-site receiver access is weaker than the target
  method's declared `self` access is an error — frozen **E2803** — whether the
  receiver is a concrete type, an `implements` method, a default interface
  method, or an interface value (dynamic dispatch). A default `for x of coll` /
  `for x in coll` element binding carries the loop's declared access, which
  defaults to `read` (Phase 13 §5.2/§11.2); a `write self`/`move self` method
  call through it is therefore **E2803**, and a `for write` element carries
  `write`. **E2502** is the
  declaration-side conformance rule
  (§5.1): it reports an `implements`/`override` method that *strengthens* the
  interface contract, and is never a call-site diagnostic.

<a id="P24.5.3.4"></a>

- A **`write` parameter of a call through an interface value is passed by reference**: the
  argument's *address* reaches the callee, exactly as a static call passes a by-reference
  parameter, because the concrete method reached through the itable declares that parameter as a
  pointer. The contract's declared accesses (its `FnSig` parameter accesses, recorded per call)
  decide this for every argument after the receiver, and the itable trampoline spells the
  parameter as that pointer (rev 14).

<a id="P24.5.3.5"></a>

- Ties across distinct candidates are an **ambiguity error**; no silent pick.

### 5.4 Explicit overload groups

<a id="P24.5.4.1"></a>

```text
function name = overload { f1, f2, ... };
```
- Same-named functions do **not** form a group implicitly.

<a id="P24.5.4.2"></a>

- Resolution: locate group; filter by arity; check parameter types; check
  receiver/access; resolve generics; validate bounds; evaluate conversions;
  order by specificity; require exactly one best candidate.

<a id="P24.5.4.3"></a>

- Specificity order: exact concrete > constrained generic > allowed
  widening/conversion > unconstrained generic.

<a id="P24.5.4.4"></a>

- None valid → `E2701`; two or more equally specific → `E2702`.

<a id="P24.5.4.5"></a>

- Access permissiveness is **not** a specificity dimension: candidates that
  differ only in receiver/parameter access and both survive the access filter
  tie and report `E2702` (§10 risk mitigation).

<a id="P24.5.4.6"></a>

- An array literal whose elements are all implementers of `I` counts as an
  allowed conversion against a `[I]` / `[I; N]` parameter (per-element
  coercion, Phase 27 §5.5), so it can be ranked; it never outranks an exact
  element-type match.
- Ranking covers members expressible in the grammar. Under the frozen **Phase 48**
  generic members now exist: a method-overload group may list generic methods
  (`function m<T: I>(…)`) and generic `extension<...>` blocks, ranked by the §5.4
  specificity order with extension/method predicates applied as applicability
  filters (Phase 48 §5.3–§5.5). Before Phase 48 (rev 8) such members were not
  expressible (`function m<T>(…)` was **E0002**; `extension Box<T>` was **E0202**).

### 5.5 Generic constraints

<a id="P24.5.5.1"></a>

- `function f<T: Drawable>(read value: T)` — at monomorphization the concrete
  `T` must implement `Drawable`; method calls on `T` resolve via the bound's
  contract. Result is static dispatch after instantiation. Method and extension
  generics are specified by the frozen **Phase 48** (`function m<T: I>(…)`,
  `extension<T: I> Receiver`); a header bound `<T: I>` and `where T.Implements(I)`
  are the same predicate.

<a id="P24.5.5.2"></a>

- An **interface value type satisfies its own bound**: a value whose type is `I<A>` (the
  existential implementer, Phase 50 I4-R2 rev 57) is accepted where `T: I<A>` is required, and a
  method call on such a parameter resolves to the contract's itable slot rather than a static
  method, so one instantiation of a bounded function serves every implementer. A *different*
  interface is not satisfied statically (`I` where `J` is required is **E2406**), which is the
  Phase 27 rev 7 rule that a sub-interface value is not upcast; that question belongs to the
  runtime identity of Phase 52 52C.

<a id="P24.5.5.3"></a>

- Rev 15 closes the gap below: a bound receiver's call-site access is checked
  against the contract method's `self` access (E2803 on weakness), exactly as
  the concrete and interface-value paths do. Revisions through rev 14 did **not**
  yet check this (a `read` bound could call a `move self` contract method after
  monomorphization); it was tracked as a spec gap rather than a silent
  exemption (owner G08).

### 5.6 Iteration protocol (retained from the original Phase 24)

<a id="P24.5.6.1"></a>

```text
for value of collection:
    if Array | Slice | Range: builtin lowering
    elif collection has next(): the operand is the iterator, it = collection
        loop { opt = it.next(); if opt is None: break; value = payload(opt); <body> }
    elif collection has iter(): it = collection.iter()      // rev 25 (S19)
        require it has the next protocol, else E2401
        loop { opt = it.next(); if opt is None: break; value = payload(opt); <body> }
    else: error E2401

for write value of operand:                                  // rev 27 (BLK-3 slice 2)
    if Slice | fixed array: builtin lowering (Phase 13 store-back); Range: E1301
    elif operand has the mutable pair (has_next, next -> write E): it = operand
    elif operand has iter_mut(write self) whose result has the pair: it = operand.iter_mut()
    else: error E2402
    loop { if !it.has_next(): break; let write value = it.next(); <body> }   // no store-back
```

The first step keeps the v1 reading of `IterProtocol = { next }` (the iterable is the
iterator); the second is the collection form: `iter()` must take a `read`/unmarked
receiver and return a value that has `next(): E?`. The collection is borrowed by the
call, so the loop does not consume it.

<a id="P24.5.6.3"></a>

- `for write` requires the **mutable iteration protocol** (rev 27, BLK-3 slice 2): a
  structural pair on the iterator type,

  ```text
  has_next(read self): bool       // pure; true when next may be called
  next(write self): write E       // a place (Phase 41 P41.3.8); E is plain, never E?
  ```

  `next` is the mutable one when it is `write self`, returns a place and the type has
  `has_next`; the by-value `next(): E?` of §5.6.1 is a different declaration and one type has
  one `next`. A `for write` resolves its operand in three steps: the operand has the pair (it is
  the iterator); else it has `iter_mut(write self)` whose result has the pair (it is a
  collection, the S19 shape for `write`); else **E2402**, with a note naming the pair. A pair
  whose `has_next` is not `bool`, or whose `next` is not a `write self` place, is **E2402** too.
  The loop is lowered with no store-back (`let write it = ...; while (true) { if (!it.has_next())
  { break; } let write x = it.next(); <body> }`): the element is a place, so `break`,
  `continue`, `return` and `try ... else` need no special path. The loan of `x` on `it` ends at
  `x`'s last use (a user advance in the body is E1102), the collection form holds a write loan
  of `it` on the collection for the whole loop (a `push` in the body is E1102), and `x` cannot
  be returned or stored in an owner (E2510). The contract is the library's and is not checked:
  `has_next` has no effect, `next` is called once per iteration and only after `has_next` answered
  `true`, and `next` past the end is the library's abort.
  Only a simple binding is accepted: a destructuring pattern over a place is **E2402** until the
  query item is designed. `for x of` over a mutable-protocol iterator (no by-value `next`) is
  **E2401**, with a note naming `for write`. Through rev 26 every `for write` over a custom
  iterable was E2402 (rev 16). The iterator-side **E2402** and the collection-side **E1301**
  (Phase 13 §5.2/§7) stay separate codes.

<a id="P24.5.6.2"></a>

- `for...in` uses `IndexProtocol`; structs remain non-iterable (`E2401`).

<a id="P24.5.6.4"></a>

- Coherence: at most one impl per (interface, type) → `E2403`.

---

## 6. Invariants

<a id="P24.6.1"></a>

1. Usage syntax is unchanged by custom protocols.
2. `implements` is explicit; structural shape alone never creates conformance.
3. `extension` creates neither subtyping nor conformance.
4. Receiver access is part of the contract and cannot be strengthened.

<a id="P24.6.5"></a>

5. All method/overload/protocol calls are statically dispatched.
6. Overload ties are errors, never arbitrary choices.
7. `for...in` never enumerates struct fields implicitly.
8. Coherence: one impl per (interface, type).
9. Only active extensions (locally declared or explicitly imported) participate
   in method lookup (Phase 48 §5.6).

---

## 7. Diagnostics

| Code | Meaning |
|---|---|
| E2401 | type is not iterable (missing/builtin protocol) |
| E2402 | `for write` over an operand that does not provide the mutable iteration protocol (`has_next` + a place-returning `next`, or `iter_mut`), a malformed pair, or a destructuring pattern (rev 27) |
| E2403 | duplicate/conflicting impl |
| E2404 | *(retired, rev 20)* a protocol/interface method signature mismatch is **E2505**; a wrong `next` shape for `for...of` is **E2401** |
| E2405 | interface has no behavioral requirements (Phase 52 §44–§45) |
| E2501 | required interface method not implemented |
| E2502 | receiver access incompatible with the interface contract (declaration-side conformance only) |
| E2503 | *(retired, rev 20)* a duplicate or conflicting `implements` is **E2403**; **E2503** is Phase 28's (open) code |
| E2504 | *(retired, rev 20)* an unknown interface is the resolver's **E0202** (`cannot find type`); **E2504** is Phase 28's (open) code |
| E2505 | interface method signature mismatch |
| E2506 | *(retired, rev 19)* the "invalid default-method override" check has no emitter; **E2506** is Phase 27's "interface is not object-safe" |
| E2701 | no matching overload |
| E2702 | ambiguous overload |
| E2703 | `overload` member is not a function |
| E2801 | no method for this receiver type |
| E2802 | *(retired, rev 20)* two applicable same-tier extension candidates are **E4805** (Phase 48 §5.6); two overloads are **E2702** |
| E2803 | receiver access not satisfied (method call, single or overload) |
| E2406 | generic bound not satisfied |
| E2407 | an `implements` block for a generic type names concrete arguments instead of the type's own parameters (rev 22) |
| E3514 | the old block keyword `extend` (renamed `extension`, S02); parsed as an extension block, one error, with a migration note |
| E2605 | `virtual`/`override` on a method that is not a class method (a `struct` body or an `extension`; Phase 25 §7, rev 26) |

Extension-generic declaration and activation conditions are Phase 48 §7
(E4801–E4807): unconstrained block generic, method-generic shadowing, failed
extension/method predicates, same-tier extension ambiguity, inactive or
unimported extension, and exported anonymous extension.

---

## 8. Test plan

| Category | Cases |
|---|---|
| run-pass | `extension` + `x.m()` static dispatch on a struct |
| run-pass | `T implements I` conformance + UFCS call |
| run-pass | default interface method used by an implementer |
| run-pass | `interface A extends B, C` contract composition |
| run-pass | `<T: I>` generic with monomorphized static dispatch |
| run-pass | overload group resolving by arity/types/access |
| run-pass | custom iterable via `IterProtocol` |
| run-pass | `for write x of it` over a mutable-protocol iterator: in-place writes, `break`/`continue`, one drop per element (rev 27) |
| run-pass | `for write v of a` over the library `Array` through `iter_mut` (rev 27) |
| run-pass | builtin `Array`/`Slice`/`Range` unchanged |
| compile-fail | missing required method → E2501 |
| compile-fail | `for write` over a `next`-only iterator, a malformed pair, a destructuring pattern → E2402; `for x of` over a mutable-protocol iterator → E2401; an advance or a collection `push` in the body → E1102; returning the element → E2510 (rev 27) |
| compile-fail | strengthened receiver access → E2502 |
| compile-fail | call lacking required receiver access (concrete or interface value) → E2803 |
| compile-fail | conflicting impls → E2403 |
| compile-fail | no matching / ambiguous overload → E2701/E2702 |
| run-pass / compile-fail | generic `extension<...>` and generic methods are Phase 48 (`function m<T>(…)` and `extension Box<T>` now parse; pre-Phase-48 they were E0002/E0202) |
| compile-fail | non-iterable type → E2401 |
| run-pass | methods declared in a `struct` body: instance method, `write self`, a sibling call, a generic receiver, an associated function (`tests/layers/struct_methods.tn`); the same associated-function spelling on a `class` (`tests/classes/associated_function_in_body.tn`) |
| compile-fail | `virtual` member of a `struct` body -> E2605 (`tests/layers/struct_method_virtual_e2605.tn`) |
| codegen | every call is a direct call; no vtable emitted |

---

## 9. Acceptance (DoD)

1. Custom behavior works without syntax changes.
2. `implements`/`extension`/overloads all statically dispatched.
3. Builtin iteration remains correct; struct reflection remains an error.
4. Coherence and receiver-access rules enforced.
5. No vtable or runtime lookup introduced.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Method/UFCS ambiguity | Fixed resolution order; ties are errors. |
| Overload spec fuzzy on access ties | Prefer explicit ambiguity over hidden tie-break. |
| Scope creep toward classes/dispatch | Class/reference and vtable work is deferred to Phases 25–27. |
| Coherence/orphan complexity | Single-crate MVP; document future module rules. |

---

## 11. Frozen decisions

1. Nominal, explicit `implements`; `extension` adds behavior only.
2. Compile-time (static) dispatch only in this phase.
3. Type-attached `Type implements I { ... }` block syntax.
4. Explicit `overload` groups; same name ≠ overload automatically.
5. Receiver access is contract-significant and cannot be strengthened.
6. Builtins stay special-cased for iteration; no implicit struct reflection.
7. One impl per (interface, type).
8. Extension lookup is restricted to the module's active extension set (locally
   declared or explicitly imported), per Phase 48 §5.6.

## 12. Open decisions

- Operator overloading — **partially decided** (Phase 50 rev 100 adopts `==`/`!=` on `Equatable`; the remaining operators and the ordering half stay open).
- Associated types/const generics in contracts.
- Interface method properties/getters, static interface methods.
- Orphan rules across future modules.

<a id="P24.12.u1"></a>

- Object safety (needed only once interface values exist, Phase 27).
