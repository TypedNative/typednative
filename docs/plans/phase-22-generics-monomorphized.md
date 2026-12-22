# Phase 22 — Generics Monomorphized

> **Revision:** 17 · **Spec:** frozen
> **Implementation status:** Partial — detalhes e histórico: [`docs/status/phase-22.md`](../status/phase-22.md)

> **Revision:** 15 (frozen) — rev 15 (A22-04, A22-06): the instance symbol is `tn_f<defid>_<index>` (the index is the position in the sorted pending-instance list, rebuilt per round and deterministic), not the type-spelled `name_T1_T2` of §5.4; type identity is the key of the instance table, not of the symbol. §3, §4, §2 and §11.6/§12 that exclude interface bounds are obsolete: bounds exist since Phase 24 (E2406) and class monomorphisation landed (§12 increments). No behaviour change.
> **Dependencies:** Phase 4, Phase 16, Phase 18
> **Inputs:** HIR/MIR with generic definitions; use sites with concrete substitutions
> **Outputs:** generic HIR, substitutions, specialization cache, concrete layouts, per-instance codegen/metadata
> **Estimate:** 4 weeks

## Notas de revisão (normativas)

<a id="P22.rev17.1"></a>
- **rev 17 (A22-10, 2026-11-07).** A generic type application whose argument at a *type* parameter's position is a numeric literal (`W<i32, 3>` for `struct W<T, N>`) is **E0301** ("expected a type argument, but this is a constant value") at the argument, and the argument lowers to the error type, so one mismatch is one diagnostic per use. Before, the literal passed the checker and the LLVM backend emitted IR that clang rejected (E0803). A position declared `const` is unchanged, and so are the built-in names with fixed lowering and the `Array<T, N>` alias (Phase 54 rev 14), whose second argument is a value by construction. Fixtures `tests/generics/type_arg_literal_for_type_param_e0301.tn` and `type_arg_unused_type_param_runs.tn`.
<a id="P22.rev16.1"></a>
- **rev 16 (A54-02, 2026-11-07).** The E3506 arity rule of rev 13 has one deliberate exception: when `Array` resolves to the library `alloc.array.Array`, the two-argument spelling `Array<T, N>` is the alias of the fixed array `[T; N]` (Phase 54 rev 14) and is not an arity error. The one-argument `Array<T>` is unchanged and any other count (`Array<T, N, M>`) is still E3506. The fixture `tests/generics/type_arity_library_array.tn` pins the three-argument form.
<a id="P22.rev14.1"></a>
- **rev 14 (A22-07, 2026-11-02).** §5.6 states that entry points are concrete but had no diagnostic: `function main<T>()` was accepted and `tn run` exited 0 without output. A `main` that declares a generic parameter (a type parameter, a pack, or a const parameter) is **E2206**, reported at the declaration and naming the first generic parameter. The check runs in `tn check` and in build alike; it is not the build-only entry signature rule of Phase 51 (E5101). Only the entry `main` is checked (the first `main` of the root module, which codegen selects). E2205 stays retired and its code is not reused. CHANGELOG 2026-11-02.
<a id="P22.rev13.1"></a>
- **rev 13 (S08 increment 2, 2026-10-24).** A generic type application `N<A1, ..., An>` (struct, enum, class or interface value type) supplies exactly one argument per declared generic parameter, a const parameter included. A parameter pack absorbs the arguments from its position on, so the count is then at least the number of fixed parameters before the pack; a pack-only generic keeps the empty spelling (Phase 35). A count that does not match is **E3506** at the type reference: `type `N` takes M type argument(s), K supplied` (or `takes at least M` with a pack). The type becomes the error type, so one mismatch is one diagnostic. The built-in names with fixed lowering (`Result`, `Slice`, `AlignedPtr`, `Range*`, `RawColumn`, `Ptr`, `NonNull`) are not affected. Function calls keep their E3506 wording. CHANGELOG 2026-10-24.
<a id="P22.rev12.1"></a>
- **rev 12.** rev 12 states the target rules of class monomorphization (§2 `P22.2.c2`) and the increments C1-C5 (§12 `P22.12.c`). The rev-11 rejection (E2205) stayed in force until C5d retired it (CHANGELOG addendum; no bump).
<a id="P22.rev11.1"></a>
- **rev 11.** rev 11 states the class scope and rejects generic class declarations
  early. Structs, enums and functions are monomorphized; classes are not yet (§2,
  `P22.2.c1`). A generic class declaration (`class Name<T>`, or a const parameter
  `class Name<const N: usize>`) is **E2205**, reported at the declaration, until
  class monomorphization lands; the build no longer fails late with E0701/E0801.
  The instantiation increment is gap A08-07 and stays open.
<a id="P22.rev10.1"></a>
- **rev 10.** rev 10 adds a **hard instantiation-depth ceiling**: a generic
  instantiation nested deeper than the limit (**64**) is **E2204**
  ("instantiation depth exceeds the limit"), reported **at the instantiation
  point**. E2202 stays what §7 says — an instance-explosion **threshold
  warning** — and is **not** promoted to an error: the ceiling is a different
  concept. The three backstops that used to cut the depth silently (the MIR
  fixpoint's concreteness test, `size_align`'s depth cap and the enum-layout
  depth cap) are unified to the one ceiling and **no longer back off silently**:
  a too-deep type is reported as **E2204** at its instantiation point (the
  checker's `lower_type` and the monomorphizer's `instance_name`) before any
  layout is requested. The **formatting** depth limit of 32 (Phase 07 §4.8)
  stays **E0313** and is a different thing, owned by Phase 07.
- **rev 9.** rev 9 admits **const substitutions** into generic identity (`GenericDefId + TypeSubsts + CanonicalConstSubsts`, Phase 54 §2.3 item 5): a generic application carries `ty::kind::GenericArgs { types, consts }` instead of a bare `Vec<TyId>`, so `Fixed<i32, 3>` and `Fixed<i32, 4>` are different types and instances. The bare type list becomes `GenericArgs { types, consts }`, and the instance registry and function-call tables key on both.
- **rev 6.** rev 6 extends the explicit-type-argument call surface to the *member* form `Type.member<T,…>(args)`: the prefix resolves as a type and the final segment as an associated function (`Layout.of<i32>()`).
- **Deferral.** Still deferred: the extended nested-generic surface (turbofish was retired by E3510).

---

## 1. Objective

Realize generics by **monomorphization**: every generic function/type used with concrete arguments generates a concrete instance with a known layout. This yields concrete `sizeof`/alignment for stack allocation, heap allocation, GC metadata, LLVM lowering, optimization, and FFI — no runtime generics machinery.

---

## 2. Scope

**In scope**
- Generic HIR representation.
- Use-site instance collection (fixpoint).
- Type substitution into HIR/MIR.
- Layout engine (`size`, `align`) for concrete types.
- Specialization cache and mangled symbols.
- Per-instance GC metadata.

<a id="P22.2.c1"></a>
**Classes (rev 11; E2205 retired by C5d).** Structs, enums and functions are
monomorphized, and so are classes: a generic class declaration (`class Name<T>`, or a
const parameter) is accepted with no attribute, and a class that extends a generic
class is accepted through its base instance (§2 `P22.2.c2`). The rev-11 rejection
(E2205) no longer applies. Generic methods on non-generic classes and `extension<T>`
blocks over structs are not affected.

<a id="P22.2.c2"></a>
**Class monomorphization (rev 12; landed through increment C5d, §12 `P22.12.c`).**

1. A class instance is identified, like a struct instance (§3), by (class definition, type arguments, const arguments). The handle type `Name<A>` is a managed pointer to that instance.
2. The object layout of an instance is: the vtable pointer, then the fields of its base class (the base *instance*, with its arguments substituted), then its own fields with the arguments substituted. Size and alignment come from that layout (Phase 34 `class_object_size_align`, evaluated per instance).
3. Each instance has its own vtable, trace descriptor, drop glue and symbol; the collector sees only concrete layouts (§5.5).
4. Methods declared on the class, and methods of `extension<T> Name<T>` blocks, are monomorphized per instance exactly as struct methods are; `virtual`/`override` dispatch is per instance.
5. A base class may itself be a generic instance: `class D extends B<i32>`, `class D<T> extends B<T>`. A cycle by value through instances is E2201; the instantiation ceiling E2204 applies unchanged.
6. A method that declares its own generics is not `virtual`/`override` (E4809, Phase 48); this phase does not change it.

**Out of scope**
- Interface bounds (Phase 24).
- Dynamic dispatch.
- Shared-monomorphization/deduplication optimizations (Phase 29).

---

## 3. Data model

<a id="P22.3.u1"></a>

```text
Substs = List<TyId>                       // one per generic parameter

Instance = { def: DefId, substs: Substs }
InstanceKey = hash(def, substs)
InstanceCache = Map<InstanceKey, InstanceId>

Layout = { size: usize, align: usize, fields: List<FieldLayout> }
FieldLayout = { def: DefId | index, offset: usize, ty: TyId }
```

---

## 4. Interfaces

<a id="P22.4.u1"></a>

```text
collect_instances(crate) -> Map<InstanceId, Instance>
substitute(def, substs) -> concrete HIR/MIR
layout_of(ty) -> Layout
mangle(def, substs) -> Symbol
```

**Postconditions**

<a id="P22.4.post1"></a>

- Every reachable generic use has a concrete instance.

<a id="P22.4.post2"></a>

- Every instance’s layout is known and finite.

<a id="P22.4.post3"></a>

- No `Param` type remains in codegen.

<a id="P22.4.post4"></a>

- GC metadata exists per instance.

---

## 5. Algorithm

### 5.1 Instance collection (fixpoint)

<a id="P22.5.1.5"></a>

An instantiation's substitution is **concrete** when every argument is a concrete, layout-able
type. An interface *value* type (Phase 50 I4-R2 rev 57) is one of them - its value is the
`{ data, itable }` pair - so an aggregate parameterized by a contract registers a real instance
and both backends lay the field out as that pair (rev 8).

<a id="P22.5.1.1"></a>

```text
worklist = all non-generic entry points (e.g., main) and all generic uses discovered so far
for each function body:
    scan for generic calls/types with substitutions
    for each use: key = (def, substs)
        if key not in cache:
            cache[key] = fresh InstanceId
            worklist.push(instance)
repeat until worklist empty
```
Instances can instantiate further instances, so iteration is required.

<a id="P22.5.1.2"></a>
<a id="P22.5.1.3"></a>

**Concreteness (rev 3, G20).** A use is keyed only when its substitution
vector is *fully substituted*: no `Param`, `Infer`, `Unknown`, `Error`, or
`Never` may remain anywhere reachable inside an argument, including inside a
nested composite argument. A shallow test on top-level kinds is insufficient:
lowering a generic declaration's field type `Pair<Box<T>, i32>` must not
register it while `T` is a parameter, because the nested `Box<T>` has no
instantiation. Registering such a partial instance leaks an un-substituted
type into codegen (one backend reports E0701; the other may silently emit a
mis-laid-out aggregate). Inference variables are resolved by the finish-time
canonicalization sweep, after which instances are collected to fixpoint.
Registration is **closed under field/payload substitution** (rev 3): recording
an instance records the generic instances of its concrete fields and payloads,
so a nested instantiation that is never spelled still exists for layout and
codegen.

<a id="P22.5.1.4"></a>

**Function-instance iteration (rev 7).** The same rule holds for *calls*. A
generic body call whose type argument is one of its own parameters is not an
instantiation; the instantiation it implies is discovered while the body is
lowered — each concrete instance substitutes its own parameters into the
calls it contains, and every resulting fully-substituted key gets a body in
the next round, until the set is stable. A body that is still parametric is
never emitted.

<a id="P22.5.1.6"></a>
<a id="P22.5.1.7"></a>

**Explicit type arguments on a call (rev 5).** In expression position a callee whose final path segment carries type arguments — `f<T>(args)`,
`mod.f<T>(args)` — is an **explicit-type-argument call** when that name resolves to a *value* (a function, or a builtin op such as
`size_of<T>()`); the supplied arguments replace inference for that function's generics and the instance is keyed by those substitutions. When the name also names a type, the type interpretation wins, so the explicit-constructor forms (`Pair<i32, i32>(…)`, `simd<i32, 4>(…)`, `TypeSet<A, B>()`) are unchanged. A wrong number of type arguments is **E3506** (no new code). 

### 5.2 Layout engine

<a id="P22.5.2.1"></a>
<a id="P22.5.2.2"></a>
<a id="P22.5.2.3"></a>

```text
layout_of(Ty):
    Bool -> {1,1}
    Int/Uint -> {N/8, N/8}
    Float -> {4 or 8, same}
    Char -> {4,4}
    Str -> {16, 8}            // {ptr, len}
    Slice(E) -> {16, 8}
    Array(E, N) -> {N * layout(E).size, layout(E).align}
    Tuple(Es) -> sequential layout with alignment padding
    Struct(D, S) -> fields in declaration order with padding
    Enum(D, S) -> {tag + max variant payload} with alignment
    Optional(T) -> {1 + layout(T).size, layout(T).align}
    Result(T,E) -> {tag + max(payload)} 
    Range(T) -> {2*size(T) + 1, align(T)}
    Param(_) -> error E2201 (unresolved)
```

<a id="P22.5.2.4"></a>

Cycle detection: a type that contains itself without indirection has infinite size → E2201.

<a id="P22.5.2.5"></a>

**Concrete fields (rev 3, G19).** `Struct(D, S)` and `Enum(D, S)` lay out the
instance's *substituted* fields/payloads, never the declared parametric ones.
The declared `T`-typed fields are only a fallback for the uninstantiated
generic body; a concrete `Struct(D, S)` with `S` non-empty uses the field types
recorded for `(D, S)`. A heap slice/column element stride (`size_align`) is
therefore the same on both backends as the emitted element type, including when
the element is a generic struct whose field is itself a generic enum. This is
the Phase 22 layout engine requirement, not enum drop glue or precise GC
tracing (Phase 46).

### 5.3 Substitution
```text
substitute(instance):
    clone the generic body
    replace Param(p) with substs[index(p)] everywhere (types, layout, metadata)
```
- Bodies are re-checked/re-analyzed per instance as needed (ownership/storage), since layouts differ.

<a id="P22.5.3.1"></a>

- MIR is regenerated per instance from the substituted HIR (or cloned and substituted; frozen: substitute at HIR and rebuild MIR for correctness).

<a id="P22.5.3.2"></a>

- **Canonical substitutions (rev 2).** Before an instance is keyed, every
  generic argument is canonicalized: all reachable inference variables are
  replaced by their bindings and the result is re-interned. One concrete
  substitution therefore yields exactly one type identity, instance, layout,
  mangled name, and trace/drop glue across the whole compilation, including when
  the same instantiation is reached once through an explicit type and once
  through inference. This is the §6.1 identity requirement, not the Phase 29
  shared-monomorphization optimization (which merges *code* for distinct
  identities).

### 5.4 Mangled symbols

<a id="P22.5.4.1"></a>

```text
mangle(def, substs) = name(def) + "_" + join(short_name(t) for t in substs)
// e.g. identity_i32, Box_User, Result_i32_IOError
```
Mangling must be deterministic and injective enough to avoid collisions (include type def ids where needed). In code (rev 15) the symbol is `tn_f<defid>_<index>`.

### 5.5 GC metadata
For each concrete instance, generate a `TypeDesc` and trace function from its concrete layout (Phase 18). Generic fields that resolve to managed types become traced; scalar substitutions do not.

<a id="P22.5.5.1"></a>

**Concreteness of metadata seeds (rev 4).** Per-instance metadata (element-buffer descriptors, aggregate typedefs, trace bodies) is generated by seeding the backends' collectors from **concrete** types only: monomorphized MIR (returns, locals, storage) plus the concrete tables (`struct_instances`, `struct_instance_fields`, `enum_payloads`, globals). Every seed is filtered through the canonical predicate `ty::layout::is_concrete` (no reachable `Param`, `Infer`, `Unknown`, `Error`, or `Never`), so a generic declaration's parametric type — for example `Slice(Param)` from `function f<T>(): [T]` or a `struct Bag<T> { items: [T] }` field — is never mistaken for a concrete one. Scanning AST node types alone is insufficient: it both leaks parametric types from generic bodies and misses concrete slice element types that exist only after monomorphization (e.g. the `[T]` field of `Bag<string>`).

### 5.6 Codegen

<a id="P22.5.6.1"></a>

- Emit one LLVM function per instance (and one struct per generic type instance).
- Deduplicate identical instances via the cache.
- Generic `main` is not allowed; entry points are concrete. A `main` that declares a generic parameter is **E2206** at the declaration (`P22.rev14.1`).

---

## 6. Invariants

<a id="P22.6.1"></a>

1. Every reachable generic use has exactly one instance per distinct substitution; the registry contains no partially-substituted instance (rev 3, G20).
2. No `Param` reaches codegen, layout, or metadata.
3. Layouts are finite and correctly aligned, and a concrete instance's layout uses its substituted fields (rev 3, G19).

<a id="P22.6.4"></a>

4. Symbol mangling is deterministic and collision-free for the corpus.
5. Metadata matches the concrete layout.

---

## 7. Diagnostics

| Code | Meaning |
|---|---|
| E2201 | infinite-size (recursive) type without indirection |
| E2202 | instance-explosion warning (threshold) |
| E2203 | unresolved generic parameter in codegen (internal) |
| E2204 | instantiation depth exceeds the limit (a generic instantiation nested deeper than 64), reported at the instantiation point |
| E3506 | (rev 13) a generic type application whose argument count does not match its declared generic list (the total-arity code, shared with the generic function rule) |
| E2206 | (rev 14) the entry point `main` declares a generic parameter (a type, pack or const parameter), reported at the declaration (§5.6); check and build alike |

E2205 (generic class declaration) is **retired** by C5d (§12 `P22.12.c`): it is no longer emitted and is not in this table; generic classes are accepted (§2 `P22.2.c2`).

---

## 8. Test plan

| Category | Cases |
|---|---|
| run-pass | `identity<T>` with `i32`, `string`, a struct |
| run-pass | generic struct `Box<T>` used with several types |
| run-pass | nested generic (`Box<Box<i32>>`) |
| run-pass | nested generic instantiation used only as a field type (`Outer<T> { inner: Pair<Box<T>, i32> }`) on both backends (rev 3, G20) |
| run-pass | heap slice of a generic struct containing a generic enum with managed payloads, incl. GC churn (rev 3, G19) |
| run-pass | generic slice element `[T]` in a generic function body and a generic struct field, both backends (rev 4) |
| run-pass | a generic function/struct/enum instantiated from another module, incl. a nested instantiation reached only across the boundary, and per-instance GC metadata under `TN_GC_THRESHOLD=1` (rev 4) |
| run-pass | recursive generic type with indirection (e.g., linked list node) |
| compile-fail | recursive type without indirection → E2201 |
| codegen-check | mangled symbols unique; metadata per instance |
| unit | layout padding/alignment for structs/enums/tuples |

---

## 9. Acceptance (DoD)

1. Generic functions and types specialize correctly.
2. Layouts are correct for all concrete test types.
3. No `Param` remains at codegen.
4. GC metadata generated per instance.

<a id="P22.9.5"></a>

5. Instance cache deduplicates and terminates.

---

## 10. Risks & mitigations

<a id="P22.5.4.2"></a>

| Risk | Mitigation |
|---|---|
| Instance explosion | Warning threshold (**E2202**); a hard instantiation-depth ceiling of 64 (**E2204**) stops an unbounded chain; dedup; defer aggressive optimization. |
| Unbounded polymorphic recursion (`f<T> → f<Box<T>>`) | The depth ceiling is a **diagnosed** stop (**E2204** at the instantiation point), not a silent drop. |
| Substitution drift between HIR and MIR | Frozen: substitute at HIR and rebuild MIR. |
| Layout bugs (enums/padding) | Dedicated layout tests against the C reference. |
| Mangling collisions | Include numeric ids; collision test over the corpus. |

---

## 11. Frozen decisions

1. Monomorphization with a specialization cache.
2. Substitution occurs at HIR; MIR is rebuilt per instance.
3. Layout engine rules as specified.
4. Mangled symbol format determined by name + type short names.
5. Per-instance GC metadata.
6. No interface bounds at this phase.

## 12. Open decisions

<a id="P22.12.c"></a>
**Class monomorphization increments (rev 12; gap A08-07).** Each increment is merged only when the suite is green on both backends; E2205 is removed by C5d.

| Inc. | Content | Crates | Acceptance |
|---|---|---|---|
| C1 (landed) | `ClassInstance` registry (the `push_struct_instance` / `record_instance` pattern) and per-instance layout in the type tables, keyed by (definition, arguments, consts); fields substituted, base instance included | `ty` | unit tests on the registry and the layout; `class_object_size_align` per instance |
| C2 (landed) | Constructor, field access and method calls carry the substitution through HIR and MIR; the MIR rebuild instantiates class methods and `extension<T>` methods per instance | `hir`, `mir` | MIR of `Box<i32>(7).get()` has no `Param`; `--emit-mir` fixture |
| C3 (landed) | C backend: per-instance struct, descriptor, constructor, symbol | `codegen-c` | run-pass: generic class, field read/write, method via `extension`, `TN_GC_THRESHOLD=1` |
| C4 (landed) | LLVM backend: the same | `codegen-llvm` | same fixtures, byte-identical output |
| C5a (landed) | Fields of generic bases: the instance layout flattens the base instance's fields with the base arguments substituted through the derived instance's arguments (`extends B<i32>`, `extends B<U>`, chains); non-virtual base methods resolve to the base instance; upcast requires agreeing base arguments | `ty`, `check`, `mir`, `codegen-c`, `codegen-llvm` | run-pass `generic_base_*.tn` on both backends with `TN_GC_THRESHOLD=1`; compile-fail on mismatched base arguments (E0301); layout unit tests |
| C5b (landed) | Virtual dispatch over instances: `virtual`/`override` on a generic base or derived instance, per-instance vtables | all | run-pass: generic base with `virtual`/`override` on both backends |
| C5c (landed) | Interface implementations on generic classes | all | run-pass: interface on a generic class on both backends |
| C5d (landed) | Retire E2205 and the `@preview_generic` attribute (C1 development gate) | `check`, `ty` | the E2205 fixtures become run-pass; `@preview_generic` is no longer recognized |


- Shared generics / code deduplication (optimization; Phase 29).
- Interface bounds and where-clauses (Phase 24).
- Compile-time specialization strategies (Phase 29).

<a id="P22.5.1.8"></a>

- Explicit type arguments on a receiver/member call (`Type.member<T>(…)`, e.g. the library's `Layout.of<T>()`/`Layout.array<T>()`); the member form landed (rev 6) alongside the free-function and module-qualified forms (rev 5).
