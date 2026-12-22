# Phase 35 — Type Packs + `TypeId` + Structural Properties

> **Revision:** 12 · **Spec:** frozen
> **Implementation status:** Done — detalhes e histórico: [`docs/status/phase-35.md`](../status/phase-35.md)

<!-- revision-notes -->
> **Revision:** 12 (2026-11-19, spec change; implemented, see phase 42 rev 27) - the variable of a `for type` loop has one member of its own, **`E.index`**: a `usize` constant, the position of the element in the domain's order, counted from 0 (the `for type` counterpart of the field handle's `f.index`, phase 55 §2.1 item 4). It is valid as an expression and as an operand of a const comparison in a type predicate (phase 42 rev 27); on a loop variable only, so `T.index` for a type `T` stays **E3513**. It exists to ask "a later position": with type identity (phase 42 rev 26) it is what lets a pair of loops over one pack reject a duplicate. No other rule of this phase changes.
> **Revision:** 11 (frozen, 2026-11-12; amendment A3 of phase 55 I1) - `for type` is no
> longer the only structural loop. `for field NAME of T.Fields` (phase 55 §2.1) is a
> structural loop of the same kind: it is unrolled once per element, it is resource-bounded
> by the same **per-loop** 256-element limit (**E3505**), and `break`/`continue` in its body
> are **E3504**, for the same reason `for type` already rejects them. A `for field` body is
> checked and lowered once per field. Nothing else in this phase changes: the domains, the
> properties, `TypeId`/`TypeMeta` and the type-as-receiver operations are as written.
> `for item` (phase 55 §2.3) joins as a third structural loop when I3 lands.
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 10 (frozen) — rev 10 corrects the §7 code table (A35-05): the `when`/predicate/`where` codes moved to Phase 42 (**E4202**, **E4204**, **E4201**), **E3503** has no emitter (an unresolved pack reaching codegen is an internal error), and **E3510**-**E3513** are the removed-form diagnostics (`::<…>`, `comptime for`, a type used as a value, an unknown type member). No behaviour change.
>
> **Revision:** 9 (frozen) — rev 9 settles explicit type arguments to a function with a
> pack (§5 step 2, CHANGELOG 2026-10-25): leading non-pack parameters take the leading
> explicit arguments and the rest form the trailing pack; E3506 only for too few. Normative.
>
> **Revision:** 8 (frozen) — rev 8 extends the zero-element pack rule to methods (a method's own type pack and a generic extension's block pack), with one instantiation-site rule and E4805 for overloads that an empty pack would make equally applicable (§5 step 2; CHANGELOG 2026-10-08); rev 7 settles the zero-element pack: an empty type pack is a valid pack, defaulted to the empty `Tuple` when no expected type or argument determines it (§5 step 2; CHANGELOG 2026-10-08); rev 6 restates the `T.Variants` blocker: Phase 46
> landed the enum layout, so the remaining blocker is surface adoption, not
> layout (owner Phase 46 follow-up with Phases 35/42; phase-42 §13.2). rev 5
> completes the `TypeMeta` layout/property
> fields: `T.Size`/`T.Align` are `MetaField::Size`/`Align` routed through the same
> structural-property path as the other facts (increment 12). rev 4 adds the
> `T.Elements` tuple-element list
> domain to `for type` (increment 11). rev 3 adds the `T.Interfaces` and
> `T.GenericArguments` list domains to `for type` (increment 10). rev 2 aligns the
> surface with the 2026-09-17 design
> layers: `for type T of Pack` replaces `comptime for`; structural facts use
> property syntax (`T.Movable`, `T.Size`, …) with `where`/`when`; type operations
> use type-as-receiver (`T.typeid()`, `T.typeinfo()`) and there is **no `::`**.
> Recorded in `docs/plans/CHANGELOG.md`.

</details>
> **Dependencies:** Phase 22 (generics), Phase 24 (interfaces/generic constraints),
> Phase 32 rev 2 (attributes + `layout_of`), Phase 6 (MIR)
> **Inputs:** generic type system, attributes, layout API, HIR/MIR
> **Outputs:** type packs, pack expansion, access-qualified pack elements,
> structural type iteration, structural properties, `TypeId`, `TypeMeta`.
> **Estimate:** 8–12 weeks

---

## 1. Objective

Add **variadic type abstraction** and **compile-time type introspection** so
libraries can express `Query<read Position, write Velocity, …>`, enumerate
component type sets, and read type metadata — without the compiler owning any
domain concept. Pack expansion keeps the existing monomorphized model: every
instance is concrete before codegen.

This phase also owns **Layer A** of the compile-time model
(`docs/design/structural-meta-build.md`): structural properties, `where`, `when`,
`for type`, and type predicates — all compiler-owned, with **no arbitrary
user-code execution** during type checking.

---

## 2. Scope

**In scope**
<a id="P35.2.1"></a>

- Type packs: `struct Query<...Components> { … }` and pack arguments
  (`Query<read Position, write Velocity, with Player>`).
<a id="P35.2.3"></a>

- `PackElement { ty: TyId, access: AccessQualifier }` with qualifiers
  `None | Read | Write | Move` (the language's existing access vocabulary).
<a id="P35.2.7"></a>

- Pack expansion at use sites (tuple/query item construction and type-argument
  lists).
<a id="P35.2.4"></a>

- Extend generics: `GenericParam: Type | Const | TypePack` and
  `Substitution: Type(TyId) | Const(ConstValue) | TypePack(List<PackElement>)`.
<a id="P35.2.11"></a>
<a id="P35.2.15"></a>
<a id="P35.2.16"></a>
<a id="P35.2.17"></a>

- **Structural iteration**: `for type T of Pack` (finite, heterogeneous,
  resource-bounded unrolling over `T.Fields`, `Tuple.Elements`,
  `Enum.Variants`, `TypePack`, `GenericArguments`) replacing `comptime for`; and
  (rev 11) `for field f of T.Fields` - the same model over the fields themselves,
  with the handle of phase 55 §2.1.
<a id="P35.2.18"></a>
<a id="P35.2.19"></a>

<a id="P35.2.u12"></a>
- **Element index (rev 12).** In `for type E of D { ... }` the variable `E` has the member `E.index`, a `usize`
  constant equal to the position of the element in `D`'s order (item 4 of Phase 55 §2.1 gives the order of
  `T.Fields`; for `Pack.Elements`, `GenericArguments`, `Interfaces` and a tuple's elements it is declaration order),
  counted from 0. It is a compile-time constant of each unrolled copy, so it may appear in a `when` predicate as
  a const operand (Phase 42 rev 27) and in an ordinary expression. It belongs to the loop variable: `T.index` on a
  type that is not a loop variable is E3513, as any unknown member of a type.


- **Structural properties** (property-like syntax): `T.Copyable`, `T.Movable`,
  `T.TriviallyRelocatable`, `T.FixedAddress`, `T.FixedAfterPin`, `T.NeedsDrop`,
  `T.Size`, `T.Align`, `T.Fields`, `T.Attributes`, `T.Interfaces`,
  `T.GenericArguments`.
<a id="P35.2.20"></a>

- **Type-as-receiver operations**: `T.typeid()`, `T.type_name()`, `T.typeinfo()`,
  `T.has_attr("component")`.
<a id="P35.2.23"></a>

- `where T.<Property>` generic constraints and exhaustive `when (T.<Property>) { … } else { … }`
  structural selection (`when` chains must end with `else`).
<a id="P35.2.24"></a>

- `type predicate Name<T> = …` with a restricted grammar and an acyclic
  dependency DAG (compiled with Phase 42).
<a id="P35.2.21"></a>

- `TypeId<T>`: compact, cheap-equality/hash, build-local identity.
<a id="P35.2.25"></a>
<a id="P35.2.26"></a>

- `TypeMeta<T>`: rich **compile-time** metadata.

**Out of scope**
- General-purpose (Zig-style) `comptime` — arbitrary execution, IO, heap
  allocation, or side effects during compilation. No such construct exists.
- Meta evaluation (`meta function`) and Build generation (`build generator`) —
  Phase 42.
- Runtime type erasure / descriptors (Phase 38).
- Physical relocation and generated type ops (Phase 37).
- Persistent identity (`TypeGuid`) — Phase 36.

---

## 3. Data model

```text
GenericParam   = sum { Type(DefId), Const(DefId), TypePack(DefId) }
Substitution   = sum { Type(TyId), Const(ConstValue), TypePack(List<PackElement>) }

PackElement    = { ty: TyId, access: AccessQualifier }
AccessQualifier = sum { None, Read, Write, Move }

StructuralProperty = sum {
    Copyable, Movable, TriviallyRelocatable, FixedAddress, FixedAfterPin, NeedsDrop,
    Size, Align, Fields, Attributes, Interfaces, GenericArguments,
}
TypePredicate  = boolean formula over StructuralProperty (no loops/calls/IO/recursion)

// Structured, compile-time-only metadata.
TypeId<T>      = opaque build-local identity (u64-equivalent)
TypeMeta<T>    = {
    id, name,
    size, alignment, layout,
    fields, generic_arguments, interfaces, attributes,
    copyable, movable, trivially_relocatable, fixed_address, fixed_after_pin, needs_drop,
}
```

Monomorphization collects concrete instances; **no unresolved pack reaches
codegen** (design §9, §66.4).

---

## 4. Interfaces

```text
resolve_pack(param, args) -> List<PackElement> | error
expand_pack(pack, site) -> List<TyId> | error
structural_branch(predicates, env) -> chosen branch | error   // when
expand_for_type(domain, env) -> List<TyId> | error            // for type
property_of(ty, property) -> Bool | enum | List<TyId>         // T.<Property>
T.typeid()   -> TypeId<T>
T.typeinfo() -> TypeInfo<T>                                   // Phase 38
```

**Postconditions**
<a id="P35.2.5"></a>

- Pack elements preserve their access qualifiers.
- Structural selection/iteration terminates and cannot perform IO/heap/side
  effects; it never invokes user code.
- `where`/`when`/type predicates are compiler-known structural facts, **not**
  user-implemented interfaces.
<a id="P35.2.22"></a>

- `TypeId<T>` is cheap to compare/hash and unique within the build domain, and is
  **not** guaranteed stable across builds.
- `TypeMeta<T>` never requires runtime retention by itself.

---

## 5. Algorithm

1. **Parsing**: accept `...Name` as a generic parameter and pack arguments; a
   pack argument may carry an access qualifier (`read T`, `write T`, `move T`);
   accept `for type T of <domain>`, `where T.<Property>`, `when (…) { … } else { … }`,
   and `type predicate`.
2. **Resolution/typing**: bind pack parameters to `Vec<PackElement>`; verify
   arity and qualifier validity; resolve type predicates and check the dependency
   DAG for cycles; record substitutions. **An empty pack is a valid pack** (rev
   7): a pack parameter may bind zero elements, and its substitution is the empty
   `Tuple`. A generic whose parameters are all type packs may omit its pack
   arguments (`Query()`, a generic call `count()`, a bare `Query`, and a method's
   own type pack `q.n()`, rev 8); the pack is the empty pack only when no expected
   type, receiver type, or argument determines it. An empty method pack never makes
   two overloads equally applicable: the call is reported as ambiguous (E4805). A minimum
   arity is a separate `where` constraint, never an exception to this rule.
   **Explicit type arguments (rev 9).** For a generic function with a type pack, the
   explicit arguments bind the leading non-pack type parameters in declaration order; the
   remaining explicit arguments form the trailing pack, which may be empty. Thus
   `names<i32, f64>(q)` for `names<...Ts>` binds `Ts = (i32, f64)`, and `f<i32>` for
   `f<T, ...Ts>` binds `Ts` to the empty pack. **E3506** fires when explicit arguments are
   given and there are fewer of them than leading non-pack parameters, or when the argument
   list cannot be mapped to the parameters (a non-expandable position). Explicit arguments
   are never counted as one pack element.
3. **Monomorphization**: substitute packs into concrete instances, expanding
   `...pack` at use sites; resolve `where`/`when`/`for type` structurally per
   instance; iterate to a fixpoint (as Phase 22).
4. **Structural expansion**: `for type` repeatedly expands the body once per
   element with heterogeneous typing; `for field` (rev 11) expands it once per
   field, with the field's type in place of the handle. Both enforce the same
   depth limit and the same **per-loop** budget (**E3505**, 256 elements); the
   budgets of nested loops are counted separately.
5. **`TypeMeta`**: assemble from the type tables + `layout_of(T)` (Phase 32);
   property fields are filled by Phases 36/37 (Phase 42 completes Layer A).
6. **Erase**: `TypeMeta` is compile-time only; nothing is emitted unless a
   runtime consumer asks (Phase 38).

---

## 6. Invariants

1. ECS is not a compiler-owned abstraction (design §66.1).
<a id="P35.2.31"></a>

2. Type packs are compile-time only; no unresolved pack reaches codegen.
3. Pack elements preserve access qualifiers.
4. `TypeId` is build/runtime-local identity, not persistent identity.
<a id="P35.2.30"></a>

5. `TypeMeta` is rich, compile-time, and erased unless retained.
6. Structural expansion is restricted (no IO/heap/side effects), resource-bounded,
   and always terminates; type checking never executes arbitrary user code.
7. `where`/`when`/type predicates are compiler-known and structurally decidable.
8. Every `when` chain ends with `else`.

---

## 7. Diagnostics

<a id="P35.2.6"></a>
<a id="P35.2.8"></a>
<a id="P35.2.9"></a>
<a id="P35.2.10"></a>
<a id="P35.2.14"></a>
<a id="P35.2.32"></a>

| Code | Meaning |
|---|---|
| E3501 | pack arity/qualifier mismatch |
| E3502 | `...pack` used in a non-expandable position |
| E3503 | reserved: unresolved pack reached codegen (internal error; no emitter, rev 10) |
| E3504 | structural expression outside the supported domain |
| E3505 | structural expansion bound exceeded (diagnostic, not a hang); per loop, for
`for type` and (rev 11) `for field` |
| E3506 | invalid explicit type argument / non-expandable type position |
| E3507 | retired (rev 10): `when` chain without a final `else` is **E4202** (Phase 42) |
| E3508 | retired (rev 10): type predicate dependency cycle is **E4204** (Phase 42) |
| E3509 | retired (rev 10): `where` constraint not satisfied is **E4201** (Phase 42) |
| E3510 | `name::<T>(…)` was removed; use type-as-receiver `Type.member(…)` (rev 10) |
| E3511 | `comptime for` was renamed `for type` (rev 10) |
| E3512 | a type used as a value (rev 10) |
| E3513 | not a structural member of a type (rev 10; rev 12: includes `T.index` on a type that is not a `for type` loop variable) |

---

## 8. Test plan

| Category | Cases |
|---|---|
| run-pass | `Query<read Position, write Velocity>` construction; pack expansion; `T.typeid()` equality; `where T.Movable` + `when (T.TriviallyRelocatable)` branch selection; `for type F of T.Fields` |
| compile-fail | E3501 arity/qualifier; E3502 bad expansion; E3504 bad structural expression; E4202 non-exhaustive `when`; E4204 predicate cycle (formerly E3507/E3508) |
| unit | pack substitution, expansion, structural branch selection, `TypeMeta` fields |
| mir-check | no `Param`/pack survives into MIR |

---

## 9. Acceptance (DoD)

1. Type packs parse, resolve, and monomorphize to concrete instances.
2. `for type` iterates types/packs structurally and reads `TypeMeta`/attributes.
3. `TypeId<T>`/`TypeMeta<T>` are usable from generic code via type-as-receiver
   and property syntax; `where`/`when` resolve structurally.
4. No unresolved pack/`Param` reaches codegen.
5. `fmt`/`clippy` clean; differential suite green.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Pack/const-generic interaction | Keep packs a distinct `GenericParam` kind; no const-generic packs initially. |
| Instance explosion | Warn (E2202 precedent); document; budget-limited structural expansion. |
| Structural-term termination | Restrict domain; depth/step budgets; no IO/heap/user code. |
| Erasure mistakes | `TypeMeta` is compile-time-only; runtime emission is Phase 38's job. |

---

## 11. Frozen decisions

1. Type packs are compile-time only; concretization is mandatory before codegen.
2. Pack elements carry access qualifiers using the existing `read/write/move`
   vocabulary (no `Read<T>` wrappers).
3. Structural compile-time facilities are `where`, `when`, `for type`, type
   predicates, and `TypeMeta`; there is **no** general `comptime`.
4. `TypeId` is build-local; persistent identity is a separate `TypeGuid` (Phase 36).
5. `TypeMeta` is rich compile-time metadata and is erased unless retained.
6. `layout_of(T)` (Phase 32) is the source of layout fields in `TypeMeta`.
<a id="P35.2.2"></a>

7. **Pack substitution encoding (rev 2):** a pack's arguments are represented as
   a single `Tuple` type in the pack parameter's slot, so `Substitution` stays
   `Vec<TyId>`; `for type T of Pack` destructures that tuple during
   monomorphization. A pack parameter must be last in its generic list.
8. Structural properties are **property-like** (`T.Movable`, `T.Size`) and are
   not user-implemented interfaces; `T.Copyable`/`T.FixedAddress`/`T.FixedAfterPin`
   are Phase 36/37 properties.
9. `.` is the only path/member separator; `T.typeid()`/`T.typeinfo()` replace any
   turbofish form.

---

## 12. Open decisions

- Final syntax for pack parameters and expansion (`...Name`, `Name...`, or both).
- Exact grammar for `where`/`when`/`for type` (shared with Phase 42).
- Whether `TypeMeta<T>` is a value or a set of property queries.
- Maximum structural-expansion counts and error vs. warning.
<a id="P35.2.33"></a>

- Whether packs may contain const values alongside types.
