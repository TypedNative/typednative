# TypedNative Design — Fixed Arrays + Const Generics (adopted identifier: Phase 54)

> **Superseded spelling (S08, 2026-10-24, owner option (a)).** Rules 4 and 2 of the summary below (`Array<T, N>` as the canonical fixed array) are superseded: `[T; N]` is the canonical fixed-size owning array, `[T]` the owned dynamic array and `Slice<T>` the view. `Array<T, N>` is a planned alias accepted only with Phase 54 54-B2. The authority is `docs/plans/phase-54-fixed-arrays-const-generics.md` rev 11 and `docs/design/SURFACE_DECISIONS.md` S08. The examples in this historical draft keep the older spelling and are not rewritten.

## Fixed Arrays + Const Generics

**Status:** Adopted Specification draft — Revision 3  
**Phase:** **54** — adopted specification identifier. The historical draft
identifier *47* is retained only in this file's name; it is not the frozen async
phase.  
**Scope:** fixed-size arrays, dynamic arrays, slices, const generic parameters, type identity, ownership, indexing, construction, reflection, and compiler lowering.

**Authority and numbering.** The frozen [Phase 47](../plans/phase-47-async-parallel.md)
is Async, Concurrency & CPU Parallelism. This document's filename preserves the
imported proposal identifier (`typednative_phase_47_fixed_arrays_const_generics.md`);
**any occurrence of “Phase 47” in the body below denotes this feature, never the
frozen async phase.** The adopted identifier is **Phase 54**. Revision 3 adopts
this Design as a numbered specification draft and resolves or explicitly carries
its open decisions in the ledger at the end of the document; it changes no
frozen phase, whose own revision/DoD still governs. The generic-methods (Phase
48) and FFI (Phase 49) drafts depend on this feature; numeric order is an
identity key, not a dependency rank.

**Dependencies:** Phases 3/22 (existing fixed arrays/generics), 28 (partial
moves), 30 (native math), 35/42 (properties/meta), 43/44 (identity), 45 (constants).
Fixed arrays already exist: reuse their identity/layout, generalizing the
length parameter rather than introducing another fixed aggregate kind.
Array/Slice spellings and dynamic owning Array require an explicit migration
and library/runtime plan before freezing; generic arity alone supplies neither.

**Revision 3 (adoption, G14):** number and authority resolved; §61 open questions
and §62 freeze candidates dispositioned in the Revision 3 ledger; the conflict
register records the `[T; N]`/`Array<T, N>` identity question, dynamic
`Array<T>`/`Slice<T>` library ownership, and the Phase 30 const special case
rather than inventing a rule across them.

**Revision 2:** consistency review of numbering, source syntax, predicates,
initialization, bounds, destruction and native math integration. Ellipsis and
shape-only examples are schematic, not executable acceptance tests.

---

# 1. Purpose

Phase 54 introduces two related capabilities:

1. a unified `Array` family for dynamic and fixed-size owning collections;
2. compile-time value parameters in generic types and functions.

The central source-level model is:

```tn
Array<T>          // dynamic owning collection
Array<T, N>       // fixed owning collection

Slice<T>          // dynamic non-owning view

vec<T, N>         // mathematical vector
mat<T, R, C>   // mathematical matrix
```

The fixed-size form:

```tn
Array<T, N>
```

is the first major consumer of const generics, but const generics are not an array-specific feature.

The same mechanism must support future types such as:

```tn
Buffer<T, N>
Packet<N>
vec<T, N>
mat<T, R, C>
```

Phase 54 therefore treats fixed arrays as one application of a more general concept:

> compile-time values may participate in generic type identity.

---

# 2. Design principles

Phase 54 follows these principles:

1. dynamic length and ownership are separate concepts;
2. `Array<T>` and `Slice<T>` are not the same type;
3. fixed-size arrays are not modeled as a special syntax-only construct;
4. `Array<T, N>` is the canonical fixed-array type;
5. `[T; N]` is not required as primary syntax;
6. const generics reuse the language's existing compile-time value model;
7. generic const evaluation must remain deterministic and bounded;
8. type equality must not require unrestricted symbolic theorem proving;
9. fixed arrays participate fully in `read`, `write`, and `move`;
10. arrays with different fixed lengths are distinct types;
11. zero-length fixed arrays are valid;
12. `vec` and `mat` are mathematical types, not aliases for arrays;
13. layout compatibility does not imply type identity;
14. no source-level rule guarantees stack allocation for fixed arrays;
15. runtime bounds checks remain the default for runtime indices.

---

# 3. Collection taxonomy

TypedNative distinguishes ownership from size knowledge.

| Type | Length | Ownership | Storage semantics |
|---|---:|---|---|
| `Array<T>` | runtime | owning | dynamic backing storage |
| `Array<T, N>` | compile time | owning | inline fixed-size aggregate |
| `Slice<T>` | runtime | non-owning | view over contiguous elements |
| `vec<T, N>` | compile time | value/owning | mathematical vector |
| `mat<T, R, C>` | compile time | value/owning | mathematical matrix |

These are distinct semantic categories.

---

# 4. Dynamic arrays

A dynamic owning array is written:

```tn
Array<T>
```

Example:

```tn
let values: Array<i32>
let vertices: Array<vec<f32, 3>>
```

Conceptually, a dynamic array contains metadata equivalent to:

```text
pointer
length
capacity
```

but the exact physical representation is implementation-defined unless an ABI contract explicitly says otherwise.

A dynamic array owns its elements and their backing storage.

Its length is a runtime value.

Operations may include:

```tn
values.len()
values.capacity()
values.push(value)
values.pop()
values.reserve(count)
```

The exact library API is outside the normative core of Phase 54.

---

# 5. Fixed arrays

A fixed-size owning array is written:

```tn
Array<T, N>
```

Examples:

```tn
let color: Array<u8, 4>
let samples: Array<f32, 1024>
let matrix_data: Array<f32, 16>
```

`N` is a compile-time value.

Conceptually:

```text
Array<T, N>
=
N inline elements of T
```

A fixed array:

- owns its elements;
- has no runtime capacity field;
- has a compile-time-known length;
- participates in type identity through `N`.

Therefore:

```text
Array<T, 3> != Array<T, 4>
```

even when `T` is identical.

---

# 6. No mandatory `[T; N]` syntax

Phase 54 does not require Rust-style:

```text
[T; N]
```

as primary syntax.

The canonical fixed-array syntax is:

```tn
Array<T, N>
```

This keeps TypedNative consistent with its generic type syntax:

```tn
Array<f32, 3>
vec<f32, 3>
mat<f32, 3, 3>
Buffer<u8, 4096>
```

A future phase may optionally introduce:

```text
[T; N]
```

as pure syntax sugar for:

```tn
Array<T, N>
```

but the semantic type identity must remain:

```text
FixedArray(T, N)
```

rather than creating two competing array types.

---

# 7. Internal type distinction

The compiler should not model:

```tn
Array<T>
```

as:

```tn
Array<T, Dynamic>
```

with a magic sentinel.

Instead, the semantic type model should distinguish them directly.

Conceptually:

```text
Type :=
    DynamicArray(ElementType)
    FixedArray(ElementType, ConstValue)
    Slice(ElementType, AccessMode?)
    ...
```

This avoids introducing artificial values such as:

```text
Dynamic
none
?
```

into the const-generic domain merely to encode missing arity.

---

# 8. Slices

A slice is a non-owning contiguous view:

```tn
Slice<T>
```

Example:

```tn
let buffer: Array<u8, 1024>
let part: Slice<u8> = buffer[100..200]
```

A slice does not own the storage it references.

Conceptually it contains:

```text
pointer/reference
length
```

and borrows from another storage owner.

Therefore:

```text
Array<T>
```

and:

```text
Slice<T>
```

must remain different types.

Dynamic length does not imply non-owning semantics.

---

# 9. Fixed arrays and slices

A fixed array may be viewed as a slice without transferring ownership.

Conceptually:

```tn
let values: Array<f32, 32>

let view: Slice<f32> = values.slice()
```

The exact coercion syntax remains open.

Possible future ergonomic forms include contextual borrow coercion:

```tn
function process(values: read Slice<f32>) {
    ...
}

process(read values)
```

where:

```text
read Array<T, N>
→ read Slice<T>
```

may be permitted as a context-driven non-owning view conversion.

Phase 54 does not require implicit coercion in every context.

Any such coercion must preserve:

- ownership;
- lifetime;
- access mode;
- overload resolution determinism.

---

# 10. Mathematical vectors

A mathematical vector is written:

```tn
vec<T, N>
```

Examples:

```tn
let position: vec<f32, 3>
let normal: vec<f32, 3>
let color: vec<f32, 4>
```

`vec<T, N>` is not an alias for:

```tn
Array<T, N>
```

even when their physical layouts are compatible.

The semantic purpose differs:

```text
Array<T, N>
    fixed-size collection

vec<T, N>
    mathematical vector
```

A mathematical vector may support operators and operations such as:

```tn
a + b
a - b
a * scalar

dot(a, b)
normalize(a)
length(a)
```

and may be lowered to native SIMD forms where valid.

For example:

```text
vec<f32, 4>
```

may lower to a target SIMD register representation.

That optimization does not change its nominal type identity.

---

# 11. Matrices

A mathematical matrix is written:

```tn
mat<T, R, C>
```

Examples:

```tn
let rotation: mat<f32, 3, 3>
let transform: mat<f32, 4, 4>
```

A matrix is not semantically equivalent to:

```tn
Array<Array<T, C>, R>
```

even if a backend uses compatible storage.

Its semantics may include:

```tn
let transformed = matrix * vector
let combined = a * b
let transposed = matrix.transpose()
```

Const generics express the dimensions in the type system:

```tn
mat<T, R, C>
```

with:

```text
R = row count
C = column count
```

---

# 12. Const generic parameters

TypedNative supports compile-time value parameters in generic declarations.

Canonical syntax:

```tn
function sum<T, const N: usize>(
    values: read Array<T, N>
): T {
    ...
}
```

Types may also declare const parameters:

```tn
struct Buffer<T, const N: usize> {
    data: Array<T, N>
}
```

Conceptually, a generic parameter may be either:

```text
TypeParameter
ConstParameter
```

For example:

```text
T
N
```

have different namespaces/semantic roles even if source name resolution permits uniform generic syntax.

---

# 13. Const generic values

The initial required domain is `usize` only. Signed integers, bool, char and
fieldless enums are deferred extensions. Being accepted by the general const
evaluator does not automatically make a value legal as a const parameter.
Floating point, pointers, references, objects, strings, closures and handles
are excluded. Constants retain their declared scalar type; equality, hashing,
mangling and monomorphization use canonical typed values.

`usize` range and layout checks use the active compilation target, never the
host evaluator's pointer width. HOST/TARGET instantiations remain separated
by Phase 44 identity; target-dependent results cannot share an incompatible
cache entry or be silently truncated.

---

# 14. Array length type

The fixed array length parameter must be a non-negative compile-time integer representable by the implementation's canonical size domain.

Conceptually:

```tn
Array<T, N>
```

requires:

```text
N: usize
```

or an equivalent TypedNative compile-time size type.

Negative lengths are invalid.

Overflow while computing the length is a compile-time error.

Examples:

```tn
Array<u8, 0>
Array<u8, 1>
Array<u8, 4096>
```

are valid.

This is invalid:

```tn
Array<u8, -1>
```

---

# 15. Zero-length arrays

Zero-length fixed arrays are valid:

```tn
Array<T, 0>
```

They contain zero elements.

Their existence is important for generic programming because it avoids forcing special cases such as:

```text
N > 0
```

onto every array algorithm.

A zero-length array:

- performs no element initialization;
- performs no element destruction;
- has no valid element index;
- still has an alignment determined by its type/layout rules;
- may have zero logical data size.

The exact ABI size of zero-sized aggregates is target/ABI-sensitive and should not be inferred solely from the logical length.

---

# 16. Type identity

Fixed array length participates in type identity.

Therefore:

```text
Array<f32, 3>
Array<f32, 4>
```

are distinct types.

Generic const substitutions also participate in identity.

Conceptually:

```text
TypeInstanceId =
    GenericDefId
    + TypeSubsts
    + ConstSubsts
```

For:

```tn
Buffer<u8, 64>
```

the const substitution:

```text
N = 64
```

is part of the instantiated type identity.

---

# 17. Monomorphization

TypedNative uses monomorphization for generic instantiations.

Const substitutions therefore participate in monomorphization.

Example:

```tn
function sum<T, const N: usize>(
    values: read Array<T, N>
): T {
    ...
}
```

may instantiate separately for:

```text
sum<f32, 3>
sum<f32, 4>
sum<i32, 3>
```

Conceptually:

```text
MonoInstanceId =
    GenericDefId
    + TypeSubsts
    + CanonicalConstSubsts
```

Physical code generation may still merge equivalent machine code when permitted by the backend.

Such merging does not change semantic identity.

---

# 18. Compilation-instance identity

Const substitutions belong to declaration/type identity before physical compilation identity is added.

Conceptually:

```text
GenericInstanceId =
    PackageInstanceId
    + GenericDefId
    + TypeSubsts
    + ConstSubsts

PhysicalGenericInstanceId =
    CompilationInstanceId
    + GenericInstanceId
```

This preserves the distinction established by earlier phases between:

```text
semantic/declaration identity
```

and:

```text
physical HOST/TARGET/codegen instance
```

---

# 19. Const generic arguments and compile-time evaluation

A const generic argument must be evaluable at compile time.

Examples:

```tn
Array<u8, 4>
Array<u8, N>
Array<u8, N + 1>
```

may be valid depending on context.

The compile-time evaluator must reuse TypedNative's existing deterministic compile-time model rather than creating a separate template-expression language.

This means const generic evaluation should reuse:

- compile-time constants;
- bounded meta evaluation where allowed;
- deterministic arithmetic;
- no ambient runtime authority.

---

# 20. Compile-time expressions in types

TypedNative should permit simple compile-time expressions in const positions.

Example:

```tn
function append_zero<const N: usize>(
    input: Array<u8, N>
): Array<u8, N + 1> {
    ...
}
```

Potential examples:

```tn
Array<T, R * C>
Array<T, N + 1>
Array<T, N * 2>
```

However, type equality must not depend on unrestricted symbolic algebra.

The compiler must distinguish:

```text
evaluation
```

from:

```text
symbolic theorem proving
```

---

# 21. Const expression equality

When all const arguments are fully concrete, equality is value equality.

Example:

```text
2 + 2
4
```

both normalize to:

```text
4
```

and therefore identify the same instantiated type.

Generic expressions are more difficult.

For example:

```text
N + 1
1 + N
```

are mathematically equivalent, but requiring the compiler to prove arbitrary algebraic equivalence would turn type equality into a theorem-proving problem.

Phase 54 should therefore adopt conservative normalization.

Conceptually:

```text
ConstTerm :=
    ConstValue
    ConstParameter
    CanonicalConstExpression
```

Equality is determined by:

1. fully evaluated values when possible;
2. otherwise canonical structural equality after a limited normalization pass.

The compiler is not required to prove arbitrary mathematical equivalence.

---

# 22. Canonical const normalization

A small normalization set may include:

```text
constant folding
overflow-checked arithmetic
elimination of identity operations
canonical literal representation
normalization of fully-known subexpressions
```

Potentially:

```text
N + 0 → N
N * 1 → N
0 + N → N
```

but the language should avoid promising aggressive symbolic normalization unless formally specified.

Therefore:

```text
Array<T, N + 1>
```

and:

```text
Array<T, 1 + N>
```

need not automatically be considered identical in Phase 54 unless the canonicalizer explicitly normalizes both to the same representation.

This is preferable to introducing undecidable type equality.

---

# 23. Const generic constraints

Const parameters may need semantic constraints:

```text
N > 0
N <= 64
R == C
```

These should not be encoded through ad hoc rules in const generics themselves.

They belong in TypedNative's general constraint/predicate system.

Conceptually:

```tn
function normalize<T, const N: usize>(
    value: vec<T, N>
)
where N > 0
{
    ...
}
```

using the existing `where` clause with the const operands specified here.

The shared initial grammar supports typed const comparisons `== != < <= > >=`,
boolean composition `! && ||`, parentheses and existing structural predicates.
Unknown symbolic constraints remain deferred as in Phase 42; they are never
assumed true and must be checked after substitution before emitting an instance.
Invalid concrete arithmetic is a diagnostic, not wrapping or a tie-break rule.
Method lookup cannot execute arbitrary user functions. Layer B computations
must produce a legal constant through its existing bounded evaluation stage.

The required normalization folds concrete terms and eliminates `N + 0`,
`0 + N`, and `N * 1`. It does not promise commutative reordering or arithmetic
inference such as solving `N + 1 = 5`. The extension draft consumes this same
predicate/normalization contract rather than defining another solver.

It does not require a general-purpose SMT solver.

Constraints must be decidable under the language's selected predicate model.

---

# 24. Const inference

Const generic arguments may be inferred from type structure.

Example:

```tn
function length<T, const N: usize>(
    values: read Array<T, N>
): usize {
    return N
}
```

For:

```tn
let values: Array<i32, 4>
length(values)
```

the compiler may infer:

```text
T = i32
N = 4
```

Inference should use structural equations generated by type matching.

It must not invoke arbitrary algebraic solving.

Easy inference:

```text
Array<T, N>
matches
Array<i32, 4>

→ T = i32
→ N = 4
```

Potentially unsupported or restricted inference:

```text
Array<T, N + 1>
matches
Array<i32, 5>
```

because solving:

```text
N + 1 = 5
```

introduces arithmetic constraint solving.

Phase 54 should prefer explicit const arguments rather than silently growing a symbolic solver.

---

# 25. Fixed array construction

A fixed array may be constructed from an element list.

Example:

```tn
let rgb: Array<u8, 3> = [255, 128, 64]
```

The literal syntax:

```tn
[expr1, expr2, expr3]
```

is contextually typed.

When the target type is:

```tn
Array<T, 3>
```

the literal must contain exactly three elements.

All elements must be compatible with `T`.

---

# 26. Array literal inference

Where sufficient information exists, an array literal may infer its fixed length.

Example:

```tn
let values = [1, 2, 3]
```

may infer:

```text
Array<integer-inferred-type, 3>
```

provided TypedNative's ordinary numeric inference can determine the element type.

A heterogeneous literal is not automatically a tuple.

For example:

```tn
[1, "hello", true]
```

is invalid as an `Array<T, N>` unless a common element type exists.

Heterogeneous fixed products belong to tuples/structs, not arrays.

---

# 27. Repetition construction

A repetition form may be supported:

```tn
[value; N]
```

or an equivalent TypedNative-native constructor API.

However, its semantics must not imply repeated side-effect evaluation.

The preferred rule is:

```text
evaluate value exactly once
then initialize N elements from that value
```

This requires the element to support duplication under TypedNative's value properties.

Conceptually:

```text
RepeatArray(value, N)
requires Copyable<T>
```

for a simple v1 design.

This avoids:

```tn
[operation(); 4]
```

calling `operation()` four times unexpectedly.

If TypedNative later introduces explicit clone semantics, non-`Copyable` repetition may be supported through an explicit cloning constructor instead.

---

# 28. No hidden cloning

Phase 54 should not make:

```tn
[value; N]
```

silently invoke user-defined cloning.

If `T` is not `Copyable`, the repetition form should be rejected unless an explicit construction mechanism is used.

For example:

```tn
Array.generate((index) => make_value(index))
```

or an equivalent library/meta API may construct non-copy values independently.

The exact library spelling is not frozen here.

The semantic rule is:

> fixed-array repetition does not hide arbitrary user code.

---

# 29. Runtime-generated fixed arrays

A fixed array's length is compile-time known, but its elements may be runtime values.

Example:

```tn
function make(input: i32): Array<i32, 3> {
    return [input, input + 1, input + 2]
}
```

Nothing about:

```tn
Array<T, N>
```

requires element values themselves to be compile-time constants.

Only `N` is a compile-time value.

---

# 30. Ownership of fixed arrays

A fixed array is an owning aggregate.

Therefore:

```tn
let values: Array<T, N>
```

owns exactly `N` values of `T` once fully initialized. A declaration without an initializer remains Uninitialized and must not be read; shape-only examples do not imply default construction.

Whole-array access follows ordinary TypedNative semantics:

```tn
read values
write values
move values
```

Conceptually:

```text
read Array<T, N>
    → read access to aggregate

write Array<T, N>
    → writable access to aggregate

move Array<T, N>
    → ownership transfer of aggregate
```

---

# 31. Moving whole arrays

If:

```tn
move values
```

is performed, ownership of the complete array is transferred.

The original binding transitions:

```text
Live → Moved
```

subject to the ordinary TypedNative lifecycle.

All contained elements move as part of the aggregate.

A whole-array move does not perform `N` semantically independent source-level moves.

It is one aggregate ownership operation.

---

# 32. Element projection

Indexing a fixed array produces a projection into the aggregate.

Example:

```tn
values[index]
```

The access mode derives from the surrounding operation.

Conceptually:

```text
read values[i]
write values[i]
move values[i]
```

have different ownership/access effects.

Read and write projections do not consume the array.

Moving an element may create partial-move state when the element is not `Copyable`.

Such behavior must reuse TypedNative's general partial-move model rather than introducing an array-specific ownership system.

---

# 33. Partial moves

Example:

```tn
let items: Array<Resource, 4>

let first = move items[0]
```

may partially move the aggregate if TypedNative permits indexed partial moves.

The compiler must then know which elements remain live.

For compile-time-known indices, element-sensitive move state is tractable.

For runtime indices:

```tn
let item = move items[i]
```

precise partial ownership becomes significantly more complex.

Phase 54 should therefore distinguish:

```text
compile-time-known element move
runtime-indexed element move
```

A conservative first implementation may permit element moves only when:

- the element is `Copyable`; or
- the index is compile-time known; or
- a dedicated consuming container operation provides suitable runtime bookkeeping.

This point should not be solved by silently disabling drop correctness.

---

# 34. NeedsDrop

For fixed arrays, `Array<T, N>.NeedsDrop = (N > 0 && T.NeedsDrop)`.
This is a compiler-derived property, not nominal interface conformance.

Construct literal elements in increasing index order. Destroy live elements
in reverse index order, skipping moved/uninitialized elements. Partial
construction cleanup follows reverse initialization order, consistent with
the lifecycle model. An aborting panic does not promise unwinding/destructors;
cleanup applies to control paths that actually perform cleanup.

For N == 0, no element is constructed or destroyed. If repetition syntax is
adopted, its operand is still evaluated once at N == 0 and the unused temporary
follows normal lifetime rules. Non-Copyable repetition remains rejected by the
simple v1 rule; there is no hidden cloning.

---

# 35. Partial initialization

Fixed arrays may be created through processes where not all elements become initialized simultaneously.

The compiler must support internal partial-initialization state.

Conceptually:

```text
ArrayInitializationState<N>
```

may track which elements are initialized.

This is especially important for:

```text
NeedsDrop<T>
```

because failure during construction must destroy exactly the elements already initialized.

The source language need not expose the compiler's representation.

---

# 36. FixedAddress interaction

If:

```text
T.FixedAddress
```

then an owning:

```tn
Array<T, N>
```

contains `N` values with the same address-sensitivity constraints.

Moving the enclosing array after such values become live may be restricted by TypedNative's existing `FixedAddress` rules.

The array abstraction does not weaken those rules.

Conceptually, array properties derive structurally from their element type.

---

# 37. Copyability and movability

A strong initial property model is:

```text
Copyable<Array<T, N>>
    = Copyable<T>

Movable<Array<T, N>>
    = Movable<T> under aggregate movement rules

ThreadTransferable<Array<T, N>>
    = ThreadTransferable<T>

ThreadShareable<Array<T, N>>
    = ThreadShareable<T>
```

The exact formulas may need to account for zero-length arrays.

For example, whether:

```tn
Array<NonTransferable, 0>
```

inherits `ThreadTransferable` from vacuous element absence is a general structural-property question and must follow the language's existing rules consistently rather than being decided ad hoc for arrays.

---

# 38. Indexing

Fixed and dynamic arrays support indexing:

```tn
values[index]
```

Runtime indexing performs a bounds check by default.

For a fixed array:

```text
0 <= index < N
```

For a dynamic array:

```text
0 <= index < values.len()
```

An out-of-bounds runtime access must not produce undefined behavior through ordinary indexing.

The exact failure mechanism is a broader language-level bounds-failure decision.

---

# 39. Compile-time bounds checking

When both length and index are compile-time known, the compiler must diagnose out-of-bounds access.

Example:

```tn
let values: Array<i32, 3> = [1, 2, 3]
let x = values[5]
```

must fail at compile time.

The diagnostic should report:

```text
index 5 is outside Array<i32, 3>
valid indices are 0..2
```

This is a semantic error, not merely an optimization.

---

# 40. Runtime bounds checks

When the index is runtime-known:

```tn
let x = values[i]
```

the compiler inserts a bounds check unless it can prove the access safe.

Optimizers may eliminate redundant checks.

The language semantics are:

```text
checked by default
```

not:

```text
undefined behavior by default
```

Unchecked indexing, if provided, belongs behind an explicitly trusted/low-level API consistent with TypedNative's existing safety model.

---

# 41. Slicing

Range indexing may create a slice:

```tn
let part = values[start..end]
```

Conceptually:

```text
Array<T, N> range projection
→ Slice<T>
```

and:

```text
Array<T> range projection
→ Slice<T>
```

subject to the access/lifetime model.

A range operation must validate:

```text
0 <= start <= end
end <= len
```

unless the compiler proves these statically.

---

# 42. Length

For a fixed array:

```tn
values.len()
```

may compile to the constant `N`.

Reflection/meta should also be able to inspect the type-level length.

Potential API:

```tn
meta.array_length<Array<T, N>>()
```

or a more general type reflection mechanism.

The exact reflection spelling is not frozen here.

The semantic information must nevertheless exist in the compiler.

---

# 43. Fixed arrays as arguments

Fixed arrays are normal values.

They may be passed:

```tn
function process(values: read Array<f32, 16>) {
    ...
}
```

or moved:

```tn
function consume(values: move Array<Resource, 4>) {
    ...
}
```

They may also be returned:

```tn
function identity(): mat<f32, 4, 4> {
    ...
}
```

No language rule says that large fixed arrays must live on the stack.

Storage placement is a compiler/backend decision unless address semantics force otherwise.

---

# 44. ABI

The semantic layout of:

```tn
Array<T, N>
```

is contiguous `N`-element storage.

The concrete ABI depends on:

- `T` layout;
- alignment;
- target ABI;
- representation annotations;
- FFI mode.

For a normal fixed array:

```text
alignment(Array<T, N>)
≈ alignment(T)
```

subject to target rules.

Logical data size is conceptually:

```text
N * stride(T)
```

with overflow rejected during layout computation.

---

# 45. FFI

Fixed arrays are natural candidates for C-compatible fields when their element type and representation are FFI-compatible.

Example:

```tn
@repr(C)
struct Packet {
    bytes: Array<u8, 32>
}
```

may map naturally to:

```c
struct Packet {
    uint8_t bytes[32];
};
```

provided TypedNative's `@repr(C)` rules confirm compatibility.

Dynamic:

```tn
Array<T>
```

must not be assumed C-compatible because its ownership/capacity representation is language-specific.

Likewise:

```tn
Slice<T>
```

is not automatically equivalent to any standard C type unless an explicit ABI representation is specified.

---

# 46. Const generics and control flow

Const parameters are compile-time known within a monomorphized instance.

Therefore code may specialize on them through the existing compile-time system.

Example:

```tn
function process<const N: usize>(
    values: Array<f32, N>
) {
    when (N == 4) {
        ...
    } else {
        ...
    }
}
```

This extends Phase 42 `when` operands to const parameters, preserving staged selection and a final `else`; it does not introduce another compile-time control construct.

Const generics do not introduce a second compile-time control-flow mechanism.

---

# 47. Const generics and meta functions

Where Layer B permits deterministic compile-time meta computation, a meta result may potentially participate in const generic arguments.

Example conceptually:

```tn
Array<u8, meta.packet_size<Header>()>
```

only if the meta expression produces a legal const-generic value and completes within the language's compile-time bounds.

The key rule is:

> const generic arguments consume compile-time values; they do not define an independent evaluator.

This keeps TypedNative's compile-time model unified.

---

# 48. Code-size considerations

Monomorphization over const values can generate many physical instances.

For example:

```text
Buffer<T, 1>
Buffer<T, 2>
Buffer<T, 3>
...
```

may create substantial code duplication.

This is an implementation and ecosystem concern, but the language should not hide it.

Backends may deduplicate equivalent code where ABI and semantics allow.

Libraries should avoid using const parameters where runtime values are sufficient.

Phase 54 does not require automatic polymorphic sharing across different const values.

---

# 49. Generic API guidance

Use const generics when a value affects:

- type layout;
- compile-time shape;
- static safety;
- mathematical dimensions;
- ABI;
- specialization.

Prefer runtime parameters when a value does not need to participate in type identity.

Good:

```tn
Array<T, N>
vec<T, N>
mat<T, R, C>
```

Potentially unnecessary:

```tn
Logger<const Verbosity: usize>
```

unless verbosity genuinely affects compile-time behavior or representation.

---

# 50. Dynamic versus fixed APIs

A function that requires an exact fixed shape should use:

```tn
Array<T, N>
```

or a more semantic mathematical type.

Example:

```tn
function rgb_to_linear(
    color: vec<f32, 3>
): vec<f32, 3>
```

A function that owns a variable-length collection should use:

```tn
Array<T>
```

A function that only borrows contiguous elements should prefer:

```tn
Slice<T>
```

This distinction keeps APIs explicit about ownership.

---

# 51. Example: dynamic and fixed arrays

```tn
let dynamic: Array<f32> = [1.0, 2.0, 3.0]

let fixed: Array<f32, 3> = [
    1.0,
    2.0,
    3.0,
]
```

The two values may contain the same element sequence but have distinct types and storage semantics.

---

# 52. Example: arrays of vectors

```tn
let vertices: Array<vec<f32, 3>>
```

means:

```text
dynamic owning collection
of 3D mathematical vectors
```

while:

```tn
let triangle: Array<vec<f32, 3>, 3>
```

means:

```text
exactly three 3D mathematical vectors
```

This illustrates why `Array` and `vec` must remain distinct concepts.

---

# 53. Example: matrix multiplication

```tn
function multiply<
    T,
    const R: usize,
    const K: usize,
    const C: usize,
>(
    a: read mat<T, R, K>,
    b: read mat<T, K, C>,
): mat<T, R, C> {
    ...
}
```

The dimensions are encoded directly in the type system.

An invalid multiplication such as:

```text
mat<T, 3, 4>
*
mat<T, 5, 2>
```

fails at type checking rather than becoming a runtime shape error.

---

# 54. Example: fixed buffer

```tn
struct Buffer<T, const N: usize> {
    data: Array<T, N>
}
```

Instantiations:

```tn
Buffer<u8, 64>
Buffer<u8, 128>
```

are distinct types.

---

# 55. Example: inference

```tn
function first<T, const N: usize>(read values: Array<T, N>): read T
where N > 0
{
    return values[0];
}

let values: Array<i32, 3> = [1, 2, 3];
let value = first(values);
```

The receiver argument determines T = i32 and N = 3. The constraint makes this
a nonempty-array API. The returned read view borrows input storage and cannot
outlive it; return-access validation remains governed by existing lifetime rules.

---

# 56. Generic safety and zero length

A symbolic length does not prove an index valid. Ordinary indexing remains
checked as specified in §§38–40; unknown N alone is not an unconditional
error on the generic declaration. After substitution, a constant index outside
a concrete fixed length is a compile-time error, including index zero at N = 0.

A nonempty `first` API declares `where N > 0`; a zero-length call fails that
constraint. An API supporting empty arrays should use checked extraction and
return an optional. Runtime indices retain bounds checks unless proven safe.

---

# 57. Diagnostics

Const-generic diagnostics should expose evaluated values wherever possible.

### Invalid negative length

```text
error: fixed array length must be non-negative
```

### Overflow

```text
error: const expression `R * C` overflows `usize`
```

### Division by zero

```text
error: const expression cannot be evaluated
note: division by zero while evaluating `N / M`
```

### Non-const argument

```text
error: array length must be known at compile time
```

### Inference failure

```text
error: cannot infer const parameter `N`
note: specify it explicitly or provide an argument whose type contains `N`
```

### Symbolic equality failure

If two terms are not known to be equal:

```text
error: expected `Array<T, N + 1>`
       found `Array<T, 1 + N>`

note: these const expressions are not proven equivalent by the current
      const-normalization rules
```

This is preferable to pretending the compiler implements general algebraic reasoning.

---

# 58. Reflection

The type system must expose enough metadata internally to answer:

```text
element type
fixed/dynamic classification
fixed length
const substitutions
```

Potential compile-time reflection may include:

```tn
meta.array_element_type<T>()
meta.array_length<T>()
meta.const_arguments<T>()
```

The exact API belongs to the general reflection design.

Phase 54 only requires that the compiler model preserve this information canonically.

---

# 59. Future SIMD compatibility

`vec<T, N>` should remain nominally distinct from:

```tn
Array<T, N>
```

so that TypedNative may give mathematical vectors specialized semantics.

Possible backend representations include:

```text
vec<f32, 4>
→ native SIMD vector

Array<f32, 4>
→ ordinary fixed aggregate
```

Even when:

```text
size
alignment
element sequence
```

happen to match.

No implicit type identity follows from layout compatibility.

Explicit conversions may be zero-cost where valid.

---

# 60. Existing mathematical type contracts

Native `vec<T, N>` and `mat<T, R, C>` already exist in Phase 30. This draft
generalizes dimension substitution, not their spelling, constructors, indexing,
operators, layout or ABI. Existing aliases retain the same type identity.
Dimensions remain positive and must fit the existing dimension domain:
zero-length arrays do not imply zero-dimensional vectors or matrices.

Supported element types and multiplication follow Phase 30. Generic examples
using T must satisfy those existing restrictions; arbitrary resource types do
not become valid vector elements. The `matN` column-vector constructor
convention remains unchanged. This draft introduces no new Vec/Matrix nominal
types and no second matrix layout policy.

---

# 61. Open design questions

> **Disposition (Revision 3).** Every question below is resolved or explicitly
> carried with an owner and trigger in the Revision 3 ledger (`P54-01 … P54-13`).
> This list is retained for Revision-2 provenance.

The following remain intentionally open after Revision 2:

1. future additions to the bounded predicate grammar of §23;
2. whether signed integers should be added after the usize-only v1;
3. when to add fieldless enums and bool after integer const generics stabilize;
4. exact repetition syntax for fixed arrays;
5. exact implicit array-to-slice coercion rules;
6. element-level partial moves through runtime indices;
7. implementation details for the reverse-order destruction specified in §34;
8. precise zero-sized ABI rules;
9. exact slice type representation and access-mode integration;
10. whether `[T; N]` is ever added as syntax sugar;
11. migration of existing array/slice spellings to the proposed Array/Slice family;
12. future rules beyond the required normalization set in §23;
13. whether symbolic arithmetic inference beyond structural matching is ever supported.

These are not to be inferred accidentally from the first compiler implementation.

---

# 62. Decisions to freeze in Phase 54

> **Adoption (Revision 3).** These 25 candidates are adopted as the normative
> core in the Revision 3 ledger §3, with the stated amendments.

The following are strong candidates for normative freezing:

```text
1. Array<T> is a dynamic owning collection.

2. Array<T, N> is a fixed-size owning collection.

3. Slice<T> is a dynamic non-owning contiguous view.

4. Array<T> and Slice<T> are distinct concepts.

5. vec<T, N> is a mathematical vector, not an alias for Array<T, N>.

6. mat<T, R, C> is a mathematical matrix, not nested-array syntax sugar.

7. N, R, and C are compile-time const generic values.

8. Const generic values participate in type identity.

9. Generic const substitutions participate in monomorphization identity.

10. Fixed array length may be zero.

11. Negative array length is invalid.

12. Fixed array elements are contiguous.

13. Runtime indexing is bounds-checked by default.

14. Compile-time-known out-of-bounds indexing is a compile-time error.

15. Const generics reuse TypedNative's existing compile-time evaluation model.

16. Const type equality does not require unrestricted symbolic theorem proving.

17. Fully concrete const expressions are compared by evaluated value.

18. Generic const terms use conservative canonical structural equality.

19. Whole-array read/write/move follows normal TypedNative ownership semantics.

20. Element-level ownership integrates with the general partial-move model.

21. Fixed arrays with NeedsDrop elements require exactly-once destruction.

22. Fixed arrays do not imply stack allocation.

23. Layout compatibility does not imply type identity.

24. Dynamic Array representation is not assumed C-compatible.

25. Fixed Array may participate in C-compatible layout when its element type
    and representation satisfy FFI requirements.
```

---

# 63. Compiler architecture

A possible internal representation is:

```text
Type :=
    DynamicArray {
        element: TypeId
    }

    FixedArray {
        element: TypeId
        length: ConstTermId
    }

    Slice {
        element: TypeId
    }

    GenericInstance {
        def: DefId
        type_substs: [TypeId]
        const_substs: [ConstValueOrTerm]
    }
```

Const terms should be interned and canonicalized.

Possible representation:

```text
ConstTerm :=
    Value(ConstValue)
    Parameter(ConstParamId)
    Unary(...)
    Binary(...)
    MetaResult(ConstValue)
```

Only expressions legal in const-type position should survive into this representation.

---

# 64. Lowering model

For:

```tn
Array<T, N>
```

with fully known `N`, layout lowering computes a fixed aggregate layout.

Conceptually:

```text
layout(T)
× N
→ FixedArrayLayout
```

with overflow and target limits checked.

Dynamic:

```tn
Array<T>
```

lowers through its runtime owning container representation.

Slices lower through non-owning view metadata.

Mathematical vectors and matrices remain free to use specialized backend representations.

---

# 65. Relationship to earlier phases

Phase 54 builds on earlier TypedNative rules.

From the ownership model:

```text
read / write / move
```

remain the only fundamental access modes.

From lifecycle rules:

```text
Uninitialized
→ Initializing
→ Live
→ Moved/Dropped
```

also apply to arrays.

From Phase 45:

```text
const
```

remains a compile-time value concept, not global storage.

Const generics consume that compile-time value model.

From Layer B:

```text
meta function
```

may compute legal compile-time values but does not create a second runtime or type-equality language.

From generic identity rules:

```text
TypeSubsts
ConstSubsts
```

both participate in generic instance identity.

---

# 66. Recommended implementation order

A practical implementation sequence is:

| Stage | Deliverable |
|---|---|
| 1 | Parse `Array<T, N>` and const generic parameters |
| 2 | Add `ConstParamId` and const substitutions to generic identity |
| 3 | Support concrete integer const arguments |
| 4 | Implement `FixedArray` type and layout |
| 5 | Implement fixed-array literals |
| 6 | Implement indexing and compile-time bounds diagnostics |
| 7 | Integrate read/write/move for whole arrays |
| 8 | Integrate NeedsDrop and partial initialization |
| 9 | Add const inference from exact array shapes |
| 10 | Add simple const expressions such as `N + 1` |
| 11 | Add conservative const-term normalization |
| 12 | Add array-to-slice view creation |
| 13 | Integrate dynamic `Array<T>` semantics/API |
| 14 | Add generic property propagation |
| 15 | Enable `vec<T, N>` / `mat<T, R, C>` consumers |
| 16 | Add broader const-generic scalar domains if justified |

---

# 67. Required tests

Initial acceptance tests should include:

### Type identity

```text
Array<i32, 3> != Array<i32, 4>
```

### Generic inference

```tn
function f<T, const N: usize>(x: Array<T, N>) { ... }

let a: Array<u8, 3> = [1, 2, 3]
f(a)
```

must infer:

```text
T = u8
N = 3
```

### Zero length

```tn
let empty: Array<Resource, 0> = []
```

must not construct or destroy any `Resource`.

### Compile-time bounds

```tn
let a: Array<i32, 3> = [1, 2, 3]
a[3]
```

must be rejected.

### Runtime bounds

```tn
a[i]
```

must remain checked unless proven safe.

### Whole-array move

```tn
let b = move a
```

must leave `a` moved.

### Element move

Known-index element moves must obey partial-move rules.

### Drop correctness

Arrays of `NeedsDrop` elements must destroy each live element exactly once.

### Const expression normalization

Concrete:

```text
Array<T, 2 + 2>
```

must normalize to:

```text
Array<T, 4>
```

### Symbolic conservatism

The compiler must not require arbitrary proof that:

```text
N + 1
```

equals:

```text
1 + N
```

unless the canonical normalization rules explicitly guarantee it.

### Nested shapes

```tn
Array<Array<u8, 4>, 8>
```

must produce a deterministic nested fixed layout.

### Dynamic versus fixed

```text
Array<T>
```

must not unify with:

```text
Array<T, N>
```

without an explicit conversion/view rule.

---

# 68. Final design position

Phase 54 establishes one coherent collection and const-generic model:

```text
owning collections
    Array<T>          dynamic
    Array<T, N>       fixed

non-owning views
    Slice<T>

mathematical shapes
    vec<T, N>
    mat<T, R, C>
```

The apparent overloading of:

```text
Array<T>
Array<T, N>
```

is a source-level family, not a requirement that both share the same internal representation.

The compiler may model them as:

```text
DynamicArray(T)
FixedArray(T, N)
```

while preserving one ergonomic public name.

Const generics are not an array feature.

They are the general ability for compile-time structural values to participate in generic instantiation:

```text
Generic<T, const N>
```

Their design is deliberately conservative:

```text
evaluate concrete values aggressively
normalize simple terms deterministically
do not turn type equality into symbolic theorem proving
```

This gives TypedNative enough power for:

```tn
Array<T, N>
vec<T, N>
mat<T, R, C>
Buffer<T, N>
```

without inheriting the full complexity of unrestricted dependent types.

The design also preserves the language's existing ownership philosophy:

```text
read
write
move
```

apply uniformly to arrays, while element-level movement integrates with the existing partial-move model instead of creating array-specific ownership rules.

The result is a collection model that remains explicit about:

```text
ownership
size knowledge
mathematical meaning
compile-time identity
```

while keeping the source syntax compact and consistent.


## Revision 2 acceptance additions

- HOST/TARGET usize evaluation and cache identity must remain separate.
- Type-only declarations cannot be read before initialization.
- Literal construction is left-to-right; cleanup reverses live initialization.
- Empty arrays perform no element construction/drop; repetition still evaluates its operand once.
- Constant out-of-bounds indices fail after substitution; runtime indices remain checked.
- Const predicates are deferred while symbolic and validated before instance emission.
- Existing native vec/mat identity, dimensions and operators remain unchanged.

## Revision 3 — Adopted specification ledger (G14)

**Status:** Adopted specification draft. Identifier **Phase 54 — Fixed Arrays +
Const Generics**. This revision resolves the Revision-2 open questions (§61) and
adopts the freeze candidates (§62) as the normative core, or records each
unresolved item with an owner and trigger. It performs **no frozen-phase
change**: the dependent revisions named in §5 remain separate spec changes.

### 1. Numbering and authority (resolves “Phase: Unassigned”)

- **Adopted identifier: Phase 54 — Fixed Arrays + Const Generics.**
- **Rationale.** The frozen roadmap is 0–47 and the provisional draft family
  holds 48–53 (generic methods, generic-`extends` addendum, FFI, core library,
  OS/process, construction/casts, public ABI). The next unused identifier is
  **54**. The numeric label is an identity key, not a dependency rank: Phase 54
  precedes Phases 48 and 49 in the dependency DAG.
- **Alternatives rejected.** (a) Renumbering the 48–53 drafts to free 48 for
  this feature — rejected as churn across artifacts outside this gate; (b)
  `47A`/`47.5` — rejected because it reads as a sub-phase of the frozen async
  Phase 47; (c) leaving the feature unnumbered — rejected because it blocks the
  dependent Phase 48/49 sections and leaves `docs/design/README.md` without an
  owner.
- **Filename collision.** The historical name
  `typednative_phase_47_fixed_arrays_const_generics.md` is retained only for link
  stability and provenance. It is **not** the frozen
  [Phase 47](../plans/phase-47-async-parallel.md). Within this document,
  “Phase 47” means this feature.

### 2. Resolved open questions (Revision-2 §61)

| ID | Question (§61) | Disposition | Decision / boundary | Owner, trigger |
|---|---|---|---|---|
| P54-01 | Additions to the bounded predicate grammar | **Deferred** | The shared Phase 42 predicate grammar (`== != < <= > >=`, `! && ||`, parentheses, structural predicates) is the v1 set. Unknown/unevaluable constraints are never assumed true and are checked after substitution before instance emission. | Phase 54; trigger: a concrete use needing another operator. |
| P54-02 | Signed-integer const parameters | **Deferred** | v1 domain is `usize` only; a signed const argument is rejected at the const-parameter boundary. | Phase 54; trigger: a signed consumer plus canonicalization/mangling. |
| P54-03 | `bool` / fieldless-enum const parameters | **Deferred** | Not accepted in v1; the domain stays `usize`. | Phase 54; trigger: post-v1 integer stabilization plus a representation/layout rule. |
| P54-04 | Repetition syntax | **Resolved** | Adopt `[value; N]`: evaluate `value` exactly once, then initialize `N` elements; requires `Copyable<T>`; non-`Copyable` repetition is rejected (no hidden clone). At `N == 0` the operand is still evaluated once. | Phase 54. |
| P54-05 | Implicit array-to-slice coercion | **Resolved (conservative)** | v1 has **no implicit** `Array<T, N>` → `Slice<T>` coercion; a view is formed by an explicit operation. Contextual `read` coercion is deferred. | Phase 54 (+ Phase 50); trigger: an overload/lifetime design preserving ownership, lifetime, access, and overload determinism. |
| P54-06 | Element partial move via a runtime index | **Resolved (conservative)** | v1 permits an element move only when `T: Copyable` or the index is compile-time known; a runtime-indexed element move is rejected unless a dedicated consuming container operation supplies bookkeeping. Adopts §33's first-implementation rule as normative. | Phase 54 (+ Phase 28). |
| P54-07 | Reverse-order destruction details | **Resolved** | Normative ordering: elements construct in increasing index order; live elements destroy in reverse index order, skipping moved/uninitialized elements; partial-construction cleanup reverses live initialization. The internal `ArrayInitializationState` representation is implementation-defined. | Phase 54. |
| P54-08 | Precise zero-sized ABI rules | **Partially resolved** | `Array<T, 0>` performs no element construction/destruction and has zero logical element storage; alignment follows target layout. Exact ABI size is target-sensitive and is asserted only under `@repr(C)` with `CLayoutEligible` + `CReprEligible`; no universal size is frozen. | Phase 54 + Phase 49; trigger: the 49A C layout table. |
| P54-09 | Exact `Slice<T>` representation / access-mode integration | **Open (bounded)** | Phase 54 fixes only that `Slice<T>` is a distinct non-owning contiguous view; its physical representation and `read`/`write` view integration belong to the Phase 50/S2 library contract. No representation is invented here. | Phase 50/S2 + Phase 54; trigger: Phase 50 freeze. |
| P54-10 | Whether `[T; N]` is added as sugar | **Resolved (conflict recorded)** | Semantic identity is `FixedArray(T, N)`. `[T; N]` is already implemented (`TyKind::Array(TyId, u64)`; Phase 42 `const` staging), so it is retained as an accepted spelling for the **same** identity; `Array<T, N>` is adopted as the canonical generic spelling. Both lower to one array kind — no second competing type. | G14 / Phase 54 + Phases 1/3/42. |
| P54-11 | Migration of existing array/slice spellings | **Open (bounded)** | The dynamic owning `Array<T>` does not exist today, and an array literal currently produces a slice (`ExprKind::Array` → `TyKind::Slice`). Source migration to the owning `Array<T>`/view `Slice<T>` surface requires the Phase 50 library contract and a recorded Phase 1/3/42 migration; until then the adopted spec does not silently redefine `Array<T>`. | G14 + Phase 50/S2; trigger: Phase 50 freeze + migration plan. |
| P54-12 | Normalization rules beyond §23 | **Deferred** | The required v1 normalization is §23's concrete folding plus `N+0`/`0+N`/`N*1` elimination. Any addition must be decidable, canonical, and must not introduce symbolic theorem proving. | Phase 54; trigger: demonstrated need. |
| P54-13 | Symbolic arithmetic inference | **Resolved (not supported)** | Type equality is evaluated-when-concrete or canonical-structural. `N + 1 = 5`-style solving is unsupported; an explicit const argument is required where inference would need solving. | Phase 54. |

### 3. Adopted freeze core (Revision-2 §62)

All 25 §62 candidates are adopted as the normative core, with these amendments:

- **#2 / #4 / #5 / #10** (canonical `Array<T,N>`, distinct `Array`/`Slice`,
  zero length): apply with the P54-04/P54-08/P54-10 amendments above.
- **#6** (`mat` not nested-array sugar): retained; Phase 30 owns `vec`/`mat`
  semantics (C5).
- **#22–#25** (stack-allocation freedom, layout ≠ identity, dynamic `Array` not
  C-compatible, fixed `Array` may be C-compatible): retained; the C-layout
  clauses cross-reference Phase 49's `CLayoutEligible`/`CReprEligible` (C6) and
  the Phase 50 representation (C3).

### 4. Conflict register

Recorded, not silently resolved (ENG-1.3). Each conflict names the retained rule
and the required future change.

| # | Conflict | Sources | Recorded disposition |
|---|---|---|---|
| C1 | Draft identifier 47 vs frozen async Phase 47 | this draft's filename vs `docs/plans/phase-47-async-parallel.md` | Adopted as **Phase 54**; filename kept for links; body “Phase 47” means this feature. |
| C2 | `[T; N]` deprecation vs an implemented `[T; N]` | Revision-2 §6 vs `TyKind::Array(TyId, u64)`, Phase 1 `TypeRefKind::Array`, Phase 42 increment 7 | One identity `FixedArray(T,N)`; `[T; N]` retained as an accepted spelling; `Array<T,N>` canonical. No competing type. (P54-10) |
| C3 | Dynamic owning `Array<T>` vs the current slice-producing literal | Revision-2 §§4, 51 vs `ExprKind::Array` → `TyKind::Slice`, Phase 50 draft | New surface; owned by Phase 50/S2. Phase 54 does not redefine `Array<T>` before that freeze. (P54-11) |
| C4 | `Slice<T>` covariance / representation | Revision-2 §§8–9 vs `docs/design/README.md` deferred item “`Slice` covariance” (G16) | Not defined by Phase 54; carried by G16/Phase 50. No covariance rule invented. |
| C5 | `vec`/`mat` const dimensions are a builtin special case | Revision-2 §60 vs Phase 30 `TypeRefKind::Const`, registry item 12, `IMPLEMENTATION_PLAN.md` §2 “Done-on-Partial policy” (22→31→42) | Phase 54 generalizes dimension substitution, not Phase 30 spellings; any const-generics work must regression-test Phase 30 and revisit the Phase 31 `simd_load` surface. |
| C6 | Zero-sized ABI size wording | Revision-2 §15 vs §44 and Phase 49 C layout | Target-sensitive; frozen only under `@repr(C)` eligibility. (P54-08) |
| C7 | `usize` const evaluation host vs target | Revision-2 §13 vs Phase 44 HOST/TARGET identity | HOST/TARGET instantiations stay separated; target-dependent const results must not share a cache entry or truncate. Retained as normative. |

### 5. Cross-phase obligations before Phase 54 freezes

Each item that changes a frozen document is a separate spec change (CHANGELOG +
revision/status banner + index/roadmap sync):

- **Phases 1/3/42** — `[T; N]`/`Array<T,N>` shared identity (C2) and const
  staging; record the accepted dual spelling.
- **Phases 30/31** — confirm const-dimension generalization does not alter
  native `vec`/`mat` identity or the `simd_load` lane-count surface (C5).
- **Phase 22** — const substitutions join type/monomorphization identity
  (consistent with canonical substitutions; regression-test).
- **Phase 45** — const-generic values consume the Phase 45 compile-time value
  model, not global storage.
- **Phase 49** — fixed-array fields follow 49A `CLayoutEligible`/`CReprEligible`;
  direct aggregate calls stay rejected (C6).
- **Phase 50/S2** — dynamic `Array<T>`/`Slice<T>` representation and library API
  (C3/C4).

**Readiness.** Type identity, substitution, `usize` const evaluation, the bounded
predicate contract, fixed-array ownership/bounds/destruction, and the Phase 49
layout boundary are decision-grade. P54-09 and P54-11 (library representation
and source migration) remain open with owners and triggers; they block the
corresponding Phase 50/S2 sections, not the core Phase 54 rules.
