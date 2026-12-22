# Generic Type Infrastructure and ECS Integration — Revised Design

## Status

**Revision:** 2  
**Purpose:** integrate the generic type/ECS design with the current `IMPLEMENTATION_PLAN.md` without disrupting the existing compiler roadmap.

> **Superseded terminology (2026-09-17).** Later alignment layers refine this
> document's surface/terminology without changing its intent; where they
> conflict, the newer layer wins (see `docs/design/README.md`):
> `comptime for` → `for type`; `typemeta::<T>()`/`is_*()`/`field_*` intrinsics →
> property-like structural facts (`T.Movable`, `T.Size`, `T.Fields`, …) with
> `where`/`when`; `AddressSensitive`/`NonMovable` as public names →
> `FixedAddress`/`FixedAfterPin`; "narrow unsafe" → `trusted`/`raw_*`/
> `*_unchecked`; general `comptime` → the three-layer A/B/C model
> (`meta function` / `build generator`).

This revision assumes the current compiler architecture already contains:

```text
Type · Access · Storage · ABI/Representation

HIR → CFG → MIR

whole-local move
liveness / NLL-style access
read / write
Access Analysis
Escape Analysis
Storage Analysis

Owned / Region / Traced storage

monomorphized generics

interfaces / implements / extension
classes / virtual dispatch
interface dispatch

native vectors / matrices
SIMD
alignment / representation attributes
```

The new work should extend that foundation rather than replace it.

The key architectural rule remains:

> ECS is a validation target for the language and standard library, not a compiler-owned language feature.

The compiler must not introduce built-in semantic concepts such as:

```text
World
Entity
Component
Archetype
Query
System
Scheduler
```

Instead, it should provide reusable generic mechanisms that make a high-performance ECS possible as a normal library.

---

# 1. Relationship to the Current Implementation Plan

The existing roadmap already provides most of the low-level prerequisites.

Relevant existing phases:

```text
22  Generics Monomorphized
23  Advanced Alias Analysis
24  Interfaces / Extensions / Method calls / Overloads
25  Classes: reference semantics
26  Class inheritance & virtual dispatch
27  Interface dynamic dispatch
28  Partial / consuming moves
29  Tooling / Optimization / MLIR
30  Native vectors & matrices
31  Explicit SIMD & masks
32  Alignment & representation attributes
33  Target features & floating-point modes
34  Auto-vectorization & advanced SIMD
```

The revised generic/ECS infrastructure should begin **after the SIMD/attribute foundation**, as a new roadmap family.

Recommended extension:

```text
35  Type Packs + TypeId + TypeMeta + Type-Comptime
36  Structured Attributes + Type Properties
37  Relocation + Generated Type Operations
38  Runtime TypeInfo + Opt-in Reflection
39  Tuple Packs + Distinct Types + ZST
40  Narrow Unsafe Memory + Pinning
41  Generic Storage Utilities

then:

Validation Project — Archetype ECS
```

This preserves the existing roadmap and keeps ECS outside the compiler.

---

# 2. Important Correction: Do Not Interrupt Phase 30–34

The current vector/matrix/SIMD sequence should remain intact:

```text
30  Native vectors / matrices
31  Explicit SIMD
32  Attributes / alignment / representation
33  Target features / floating-point modes
34  Auto-vectorization / advanced SIMD
```

The generic/ECS infrastructure should **not** interrupt this sequence.

However, Phase 32 should be designed now so that it becomes a reusable attribute foundation instead of a narrow list of hard-coded compiler attributes.

---

# 3. Phase 32 Correction — Generic Structured Attribute Infrastructure

The attribute AST should not be permanently modeled as:

```rust
enum Attribute {
    Align(u64),
    Repr(ReprKind),
    FastMath,
}
```

That representation would force future compiler changes for every new attribute.

Instead, the parser/AST should preserve a generic structure.

Recommended model:

```rust
struct Attribute {
    path: Symbol,
    args: Vec<AttributeArg>,
    span: Span,
}

enum AttributeArg {
    Positional(ConstValue),

    Named {
        name: Symbol,
        value: ConstValue,
    },
}
```

Examples:

```ts
@align(32)
```

```ts
@repr(C)
```

```ts
@component(
    storage = sparse,
    replicate = true
)
```

```ts
@networked(
    reliable = true,
    channel = 2
)
```

The frontend should distinguish:

```text
compiler-known attributes
library-defined attributes
```

Compiler-known examples:

```text
@align
@repr
@fast_math
@fixed_after_pin
@fixed_address
@reflect
@type_guid
```

Library-defined examples:

```text
@component
@serialize
@networked
@editor
@gpu
```

The parser should preserve all valid attributes.

Semantic passes may reject unknown attributes only when the language/module policy requires it.

---

# 4. Attribute Values Must Be Structured

Attributes must not be exposed to libraries as raw strings.

Bad:

```text
"component(storage = sparse, replicate = true)"
```

Preferred:

```text
Attribute {
    name: component

    arguments: {
        storage: Symbol(sparse)
        replicate: Bool(true)
    }
}
```

Supported initial attribute value forms may include:

```text
Bool
Integer
Float
String
Symbol
Type
Tuple
Array
```

The first implementation can remain smaller, but the representation should permit future growth.

---

# 5. Centralize `layout_of(T)` Before Type Metadata

The compiler should expose one authoritative layout API.

Conceptually:

```rust
struct Layout {
    size: usize,
    align: usize,
    fields: Vec<FieldLayout>,
    abi: AbiClass,
}
```

with:

```text
layout_of(T)
```

used consistently by:

```text
LLVM backend
C backend
GC metadata
Owned allocation
Region allocation
@align / @repr
TypeMeta
TypeInfo
relocatability derivation
typed allocators
ECS storage
FFI
```

There should not be separate layout computations for codegen, reflection, GC, and ECS.

The layout engine is part of the ABI/Representation axis.

---

# 6. Do Not Add General Zig-Style `comptime` Yet

The ECS/type-metadata design does not require arbitrary execution of the full language during compilation.

A general-purpose `comptime` system immediately introduces large questions:

```text
compile-time heap allocation
IO during compilation
filesystem access
network access
side effects
cross-compilation behavior
termination
compiler sandboxing
interpreter/VM
incremental invalidation
```

These are not required for the initial design.

Instead, Phase 35 should introduce a restricted mechanism:

```text
Compile-Time Type Evaluation
```

or surface syntax such as:

```ts
for type T of Types {
    ...
}
```

Its initial domain should be limited to:

```text
types
type packs
TypeId
TypeMeta
attributes
compile-time integers
compile-time booleans
compile-time symbols
type sets
constant expressions
```

This is sufficient for ECS metadata generation and many generic-library use cases.

A more general `comptime` evaluator may be considered later.

---

# 7. Phase 35 — Type Packs + TypeId + TypeMeta + Type-Comptime

## Goal

Add variadic type abstraction and compile-time type introspection.

## Dependencies

```text
22 Generics
24 Interfaces / generic constraints
32 Generic attribute AST + layout
```

## Deliverables

```text
type packs
pack expansion
access-qualified pack elements
restricted type-level comptime iteration
TypeId<T>
TypeMeta<T>
```

---

# 8. Type Packs

Recommended conceptual syntax:

```ts
struct Query<...Components> {
    ...
}
```

Example:

```ts
Query<
    read Position,
    write Velocity,
    read Health
>
```

A type pack is a compile-time sequence.

Conceptually:

```text
TypePack = [
    PackElement,
    PackElement,
    ...
]
```

with:

```text
PackElement {
    ty: TyId,
    access: AccessQualifier
}
```

Possible qualifiers:

```text
None
Read
Write
Move
```

This preserves the language's existing `read/write/move` vocabulary instead of introducing wrapper types such as:

```ts
Read<Position>
Write<Velocity>
```

unless a library deliberately wants those wrappers.

---

# 9. Generic Representation Changes for Packs

The generic system may evolve conceptually from:

```text
GenericParam:
    Type
    Const
```

toward:

```text
GenericParam:
    Type
    Const
    TypePack
```

and substitutions from:

```text
Substitution:
    Type(TyId)
    Const(ConstValue)
```

toward:

```text
Substitution:
    Type(TyId)
    Const(ConstValue)
    TypePack(Vec<PackElement>)
```

The monomorphization system should still produce concrete instances.

No unresolved pack reaches backend codegen.

---

# 10. Pack Expansion

The language should support expansion where semantically valid.

Conceptually:

```ts
function invoke<...Args>(
    fn,
    ...args: Args
) {
    return fn(...args);
}
```

For ECS:

```text
Components...
```

may become:

```text
(read Position, write Velocity, read Health)
```

for a generated query item type.

---

# 11. Compile-Time Type Iteration

Example:

```ts
for type item of Components {
    let id = typeid<item.type>();

    if (item.access == read) {
        read_set.add(id);
    }

    if (item.access == write) {
        write_set.add(id);
    }
}
```

This loop executes during compilation.

No runtime loop is emitted unless its result is explicitly materialized into runtime data.

---

# 12. `TypeId<T>`

`TypeId<T>` is a compact identity for a concrete type.

Example:

```ts
let id = typeid<Position>();
```

Required properties:

```text
cheap equality
cheap hashing
unique in the intended compilation/runtime domain
usable as registry key
usable for type erasure
```

A normal `TypeId` is not guaranteed stable across builds.

---

# 13. Stable Type Identity

Persistent identity is a separate feature.

Distinguish:

```text
TypeId
    build/runtime-local identity

TypeGuid / StableTypeId
    persistent identity
```

Possible syntax:

```ts
@type_guid("4f38b6d2-...")
struct Position {
    ...
}
```

Stable IDs are useful for:

```text
serialization
plugins
hot reload
save games
network replication
editor persistence
```

They should not be required for ordinary generic code.

---

# 14. `TypeMeta<T>` — Rich Compile-Time Metadata

Example:

```ts
comptime let meta = typemeta<Position>();
```

Conceptual model:

```text
TypeMeta<T> {
    id
    name

    size
    alignment
    layout

    fields
    generic_arguments
    interfaces
    attributes

    movable
    trivially_relocatable
    needs_drop
    address_sensitive
    non_movable
}
```

`TypeMeta<T>` is compile-time metadata.

It may be rich because it does not need to survive in the executable.

---

# 15. TypeMeta Must Be Runtime-Free by Default

Using:

```ts
comptime let meta = typemeta<Player>();
```

must not automatically retain:

```text
field names
source names
attribute strings
reflection tables
generic debug information
```

in the final binary.

Compile-time metadata should disappear unless runtime retention is explicitly requested.

---

# 16. Phase 36 — Structured Attributes + Type Properties

## Goal

Turn the generic attribute representation from Phase 32 into semantic type metadata and derive properties required for safe storage/relocation.

## Deliverables

```text
library-readable structured attributes

@fixed_after_pin
@fixed_address
@type_guid
@reflect

Movable
NeedsDrop
AddressSensitive
NonMovable
```

`TriviallyRelocatable` is finalized in Phase 37 after relocation rules are available.

---

# 17. `Movable`

Definition:

> A value of type `T` can be transferred to another storage location while preserving all semantic invariants.

A move may require code.

Conceptually:

```text
move_fn(dst, src)
```

may perform:

```text
ownership transfer
field moves
back-pointer updates
external registry updates
source invalidation
```

Therefore:

```text
Movable != bytewise movable
```

---

# 18. `NeedsDrop`

`NeedsDrop` means a live value requires destruction logic when its lifetime ends normally.

Examples:

```text
owned heap allocation
file handle
socket
GPU handle
runtime registration
custom resource
```

Important:

```text
NeedsDrop
```

is independent from:

```text
TriviallyRelocatable
```

A type may require drop but still support bytewise relocation.

---

# 19. `@address_sensitive`

Example:

```ts
@fixed_after_pin
struct IntrusiveNode {
    ...
}
```

Meaning:

> The type's invariants may depend on its physical address.

This property cannot be reliably inferred from field types alone.

Examples:

```text
intrusive list node
self-referential object
object registered externally by address
foreign runtime object
platform synchronization primitive
```

`@address_sensitive` disables automatic `TriviallyRelocatable`.

It does **not** automatically mean non-movable.

---

# 20. `@non_movable`

Example:

```ts
@fixed_address
struct NativeMutex {
    ...
}
```

Semantics:

```text
Movable = false
TriviallyRelocatable = false
```

The value requires stable-address storage after initialization.

---

# 21. Pinning Is Separate from Non-Movable Types

Do not model:

```text
Pinned
```

as merely another spelling for:

```text
@fixed_address
```

Pinning is a value/storage state.

Conceptually:

```ts
let object = Object();

let pinned = pin(move object);
```

Before pinning:

```text
Object may be movable
```

After pinning:

```text
Pinned<Object>
    address must remain stable
```

This distinction is important for async runtimes, intrusive data structures, FFI, and stable component storage.

---

# 22. Phase 37 — Relocation + Generated Type Operations

## Goal

Formalize physical relocation independently from semantic ownership moves.

## Deliverables

```text
TriviallyRelocatable
move glue
drop glue integration
relocate behavior
relocate_range
representation-aware derivation
```

---

# 23. Semantic Move vs Physical Relocation

These are separate concepts.

Semantic move:

```ts
let move b = a;
```

means:

```text
ownership responsibility transfers from a to b
```

Physical relocation asks:

```text
can the live representation of T move from address A to address B?
```

Phase 28 partial moves handle ownership state.

Phase 37 relocation handles physical storage movement.

Neither phase should absorb the other.

---

# 24. `TriviallyRelocatable`

Definition:

```text
memcpy(dst, src, sizeof(T))
+
treat src as dead
```

is sufficient to move a live value from `src` to `dst`.

No move function is required.

The source must not be dropped after relocation.

Invariant:

```text
TriviallyRelocatable => Movable
```

---

# 25. `NeedsDrop` Does Not Block Trivial Relocation

A resource wrapper can be:

```text
Movable               = true
TriviallyRelocatable  = true
NeedsDrop             = true
```

Example:

```ts
struct FileHandle {
    handle: OSHandle;

    drop(self) {
        close(self.handle);
    }
}
```

If its invariants are address-independent:

```text
memcpy to destination
mark source dead
eventually drop destination
```

is valid.

A custom destructor alone must not disable trivial relocation.

---

# 26. Representation-Aware Relocatability

Relocatability must be derived from physical representation, not merely generic parameters.

Bad rule:

```text
Container<T> relocatable iff T relocatable
```

Correct rule:

```text
inspect the inline physical representation of Container<T>
```

---

# 27. Example — Heap-Backed `Vec<T>`

Typical representation:

```text
Vec<T>
┌──────────┐
│ ptr      │─────→ heap buffer
│ len      │
│ capacity │
└──────────┘
```

Relocating the `Vec<T>` object does not relocate its elements.

Therefore:

```text
Vec<SelfReferential>
```

may still be trivially relocatable as a container object, because its element buffer remains at the same address.

---

# 28. Example — Inline Container

```text
SmallVec<T,4>
┌────────────────┐
│ inline T       │
│ inline T       │
│ inline T       │
│ inline T       │
│ len            │
└────────────────┘
```

Here the inline `T` values move when the container moves.

Its relocatability therefore depends on `T`.

The layout engine must expose enough representation information for this distinction.

---

# 29. Recommended Relocation Derivation

Conceptually:

```text
derive_relocation(T):

    if T is @fixed_address:
        Movable = false
        TriviallyRelocatable = false
        return

    if T is @fixed_after_pin:
        TriviallyRelocatable = false

        if valid custom move exists:
            Movable = true
        else:
            Movable = false

        return

    if T has custom move / relocate behavior:
        Movable = true
        TriviallyRelocatable = false
        return

    inspect physical inline representation

    if all required inline fields are TriviallyRelocatable:
        Movable = true
        TriviallyRelocatable = true

    else if all required inline fields are Movable:
        Movable = true
        TriviallyRelocatable = false

    else:
        Movable = false
        TriviallyRelocatable = false
```

---

# 30. Generated Type Operations

The compiler may generate or resolve:

```text
drop<T>
move<T>
relocate<T>
copy<T>
```

depending on type capabilities.

Examples:

```text
TriviallyRelocatable:
    relocate may lower to memmove

Movable but non-trivial:
    call move_fn per element

NonMovable:
    reject relocating storage
```

Existing drop glue from the ownership/heap phases should be reused instead of duplicated.

---

# 31. Phase 38 — Runtime TypeInfo + Opt-In Reflection

## Goal

Expose compact runtime type-erasure metadata without forcing rich reflection into every binary.

## Deliverables

```text
TypeInfo<T>
on-demand descriptor emission
ReflectionData<T>
@reflect
```

---

# 32. Keep Three Metadata Layers Separate

Do not merge:

```text
TypeMeta
TypeInfo
GC descriptor
ReflectionData
```

into one universal structure.

They solve different problems.

---

# 33. `TypeMeta<T>`

```text
lifetime:
    compile time only

purpose:
    rich introspection
    attributes
    fields
    layout
    derived properties
    generic arguments
```

---

# 34. `TypeInfo<T>`

Compact runtime descriptor:

```text
TypeInfo {
    id: TypeId

    size: usize
    alignment: usize

    flags: TypeFlags

    move_fn: optional fn
    drop_fn: optional fn
}
```

Possible flags:

```text
Movable
TriviallyRelocatable
NeedsDrop
AddressSensitive
NonMovable
```

Only emit it when runtime type erasure requires it.

---

# 35. GC Type Metadata Remains Separate

The GC already needs metadata resembling:

```text
GcTypeDesc {
    size
    alignment
    trace_fn
}
```

This descriptor should remain GC-specific.

It may reuse:

```text
layout_of(T)
```

but should not automatically become `TypeInfo<T>`.

---

# 36. `ReflectionData<T>`

Rich runtime reflection should be explicit.

Example:

```ts
@reflect
struct Transform {
    position: vec3;
    rotation: Quat;
    scale: vec3;
}
```

Possible retained runtime data:

```text
field names
field types
selected attributes
runtime field traversal
editor metadata
serialization metadata
```

Without `@reflect`, rich reflection metadata may be discarded.

The "selected attributes" are fixed by Phase 38 P38.2.15 (rev 8): every attribute on the
`@reflect` declaration except `@reflect` itself, in source order, encoded as bool/int/string
values only.

---

# 37. TypeInfo Generation Order

Required order:

```text
Type Resolution
    ↓
Attribute Resolution
    ↓
Layout / Representation
    ↓
Type Property Derivation
    ↓
Generated move/drop/relocation operations
    ↓
TypeMeta Finalization
    ↓
Optional TypeInfo Emission
    ↓
Optional ReflectionData Emission
```

`TypeInfo` must not be emitted before final move/drop/relocation behavior is known.

---

# 38. Phase 39 — Tuple Packs + Distinct Types + ZST

## Goal

Improve library ergonomics after the generic metadata infrastructure is stable.

## Deliverables

```text
variadic tuples
tuple-pack expansion
destructuring
distinct types
zero-sized types
```

---

# 39. Tuple Packs

For:

```ts
Query<
    read Position,
    write Velocity,
    read Health
>
```

the query item type may be generated as:

```text
(
    read Position,
    write Velocity,
    read Health
)
```

allowing:

```ts
for (position, velocity, health) of query {
    ...
}
```

No `Query1`, `Query2`, `Query3`, etc.

---

# 40. Distinct / Strong Types

Recommended conceptual syntax:

```ts
distinct Entity = u64;
distinct ArchetypeId = u32;
distinct ComponentId = u32;
```

ABI:

```text
Entity -> u64
```

Type semantics:

```text
Entity != u64
Entity != ArchetypeId
Entity != ComponentId
```

This is useful far beyond ECS.

---

# 41. Zero-Sized Types

Example:

```ts
struct Player {}
struct Enemy {}
struct Sleeping {}
```

A zero-sized type still has:

```text
TypeId
attributes
interfaces
type identity
```

but may require no per-instance storage.

This is ideal for ECS tag components.

---

# 42. Phase 40 — Narrow Unsafe Memory + Pinning

## Goal

Provide a minimal low-level memory boundary that libraries can audit.

The language currently should not expose unrestricted "anything goes" unsafe behavior.

`unsafe` means:

> The programmer assumes specific proof obligations that the compiler cannot establish.

It does **not** disable the type system.

---

# 43. Narrow Unsafe Primitives

Possible core primitives:

```text
NonNull<T>
Layout

alloc(Layout)
dealloc(...)

raw_read
raw_write

copy_bytes
move_bytes

pointer_offset

slice_from_raw_parts

alignment checks
```

These should support:

```text
Vec
HashMap
Arena
SmallVec
ECS
custom allocators
FFI
IO buffers
image processing
```

They must not be ECS-specific.

---

# 44. Pinning

Standard/library facilities:

```text
Pin<T>
Pinned<T>
pin(move value)
```

must integrate with Storage Analysis.

Once pinned:

```text
physical relocation forbidden
```

while semantic read/write access remains governed by the normal Access system.

---

# 45. Phase 41 — Generic Storage Utilities

## Goal

Build reusable library abstractions on top of TypeInfo, relocation properties, and the narrow unsafe layer.

## Deliverables

```text
TypeSet<T...>
RawColumn<T>
typed allocators
typed storage
move_range
drop_range
relocate_range
stable storage
```

---

# 46. `TypeSet<T...>`

Initially a library facility.

Example:

```ts
TypeSet<Position, Velocity, Health>
```

Operations:

```text
contains<T>()
union
intersection
difference
is_subset_of
intersects
```

Implementation may use:

```text
type packs
TypeId
type-comptime
```

Do not make TypeSet a compiler primitive unless the library implementation proves inadequate.

---

# 47. `RawColumn<T>`

`RawColumn<T>` is a library abstraction.

It must not become an ECS-specific language primitive.

Conceptual safe API:

```ts
struct RawColumn<T> {
    ...
}

extension RawColumn<T> {
    function len(read self): usize;
    function get(read self, index: usize): read T;
    function get_mut(write self, index: usize): write T;
}
```

Internally, it may contain a very small audited unsafe implementation.

---

# 48. Typed Storage Helpers

Possible APIs:

```text
allocate<T>(count)
drop_range<T>(...)
move_range<T>(...)
relocate_range<T>(...)
```

Behavior:

```text
if T is TriviallyRelocatable:
    relocate_range may use memmove

else if T is Movable:
    relocate element-by-element

else:
    require stable-address storage
```

---

# 49. ECS Is a Validation Project, Not a Compiler Phase

After Phase 41, build:

```text
Archetype ECS Reference Library
```

The rule is:

> The compiler must not receive special ECS-specific branches merely to make the reference ECS work.

If the ECS library reveals a missing capability, first determine whether that capability is broadly useful to:

```text
containers
serialization
reflection
plugin systems
allocators
FFI
data-oriented programming
```

before promoting it into the language.

---

# 50. ECS Validation Target

Target API:

```ts
@component
struct Position {
    value: vec3;
}

@component
struct Velocity {
    value: vec3;
}

@component(tag)
struct Player {}
```

System:

```ts
function movement(
    query: Query<
        read Position,
        write Velocity,
        with Player
    >,
    read time: Time
) {
    for (position, velocity) of query {
        velocity.value += position.value * time.delta;
    }
}
```

No procedural macro should be required.

No compiler-owned `Component` concept should be required.

No unsafe should be exposed to ordinary system code.

---

# 51. ECS Component Metadata

The library can derive:

```text
ComponentInfo {
    type_info
    storage_kind
    ecs_flags
    optional reflection
}
```

from:

```text
TypeMeta<T>
TypeInfo<T>
attributes
```

Example:

```ts
@component(storage = sparse)
struct Inventory {
    ...
}
```

The compiler only preserves/exports structured attributes.

The ECS library interprets `storage = sparse`.

---

# 52. Archetype Storage

Possible representation:

```text
Archetype

Entity[]
Position[]
Velocity[]
Health[]
```

or chunked equivalents.

Each type-erased column can retain:

```text
TypeId
size
alignment
count
capacity
move_fn
drop_fn
relocation flags
```

---

# 53. Archetype Migration

When:

```text
Position + Velocity
```

becomes:

```text
Position + Velocity + Health
```

the library applies:

```text
if component is TriviallyRelocatable:
    bulk relocation

else if component is Movable:
    move_fn per element

else:
    stable-address storage required
```

No ECS-specific compiler relocation logic is needed.

---

# 54. ECS Query Metadata

For:

```ts
Query<
    read Position,
    write Velocity,
    with Player,
    without Sleeping
>
```

the library derives:

```text
required:
    Position
    Velocity
    Player

excluded:
    Sleeping

reads:
    Position

writes:
    Velocity
```

This can be converted to:

```text
bitsets
TypeSet
archetype signatures
cached query descriptors
```

---

# 55. SystemAccess Is Library-Level

For:

```ts
function movement(
    query: Query<
        read Position,
        write Velocity
    >
) {
    ...
}
```

the ECS library creates:

```text
SystemAccess {
    reads:  { Position }
    writes: { Velocity }
}
```

Conflict rules:

```text
A.write ∩ B.read  != ∅ -> conflict
A.write ∩ B.write != ∅ -> conflict
A.read  ∩ B.write != ∅ -> conflict
```

Read/read is compatible.

This logic belongs in the scheduler/library.

---

# 56. Do Not Expand Advanced Alias Analysis for ECS Scheduling

Phase 23 remains responsible for:

```text
precise read/write conflict analysis
storage precision
escape precision
auto-vectorization legality
```

It should **not** be expanded merely to understand:

```text
World.Position
World.Velocity
Query<...>
```

as compiler effects.

The separation is:

```text
compiler:
    validates access to actual values/handles

ECS library:
    interprets Query packs

scheduler:
    compares SystemAccess masks
```

This avoids a generalized effect system in the MVP.

---

# 57. Generalized Effects Remain Future Research

Explicitly deferred:

```text
generalized effects
compiler-understood logical regions
whole-program effect inference
compiler-aware ECS scheduling
automatic data-race scheduling proofs
advanced region polymorphism
```

These should be revisited only if library-level metadata proves insufficient in real programs.

---

# 58. Partial Moves Remain Independent

Phase 28 handles:

```ts
let move name = user.name;
```

and:

```text
partial initialization
field move paths
per-field drop flags
consuming patterns
consuming iteration
```

The generic/ECS roadmap must not depend on Phase 28 merely to introduce:

```text
TypeId
TypeMeta
TypeInfo
relocation
type packs
```

Whole-value move semantics are already enough for the initial generic storage work.

---

# 59. Class Semantics Documentation Correction

The class design must continue to distinguish:

```text
class semantics
```

from:

```text
current storage implementation
```

Avoid wording equivalent to:

```text
class objects are GC objects
```

Preferred wording:

> The initial runtime implementation may allocate class instances using `Heap + Traced`, but tracing GC is not part of `class` semantics.

The semantic invariant remains:

```text
class
    = identity/reference-oriented type
```

while Storage Analysis may eventually choose:

```text
Heap + Owned
Heap + Region
Heap + Traced
```

where valid.

Therefore:

```text
class != GC
```

remains a core design rule.

---

# 60. Metadata Separation for Classes

Class metadata may eventually consume:

```text
TypeMeta
TypeInfo
layout
vtable metadata
GC trace metadata
```

but these structures should not be merged merely because classes use all of them.

For example:

```text
ClassVTable
    virtual dispatch

InterfaceTable
    interface dispatch

GcTypeDesc
    tracing

TypeInfo
    runtime type erasure

ReflectionData
    rich runtime introspection
```

are distinct runtime concerns.

---

# 61. Interaction with Auto-Vectorization

The generic/ECS infrastructure should strengthen Phase 34 rather than replace it.

Example archetype query:

```text
Position[]
Velocity[]
```

plus:

```text
read Position
write Velocity
```

may eventually produce loops that Phase 34 can vectorize.

But legality still comes from:

```text
actual alias/access proofs
```

not from blindly trusting ECS metadata.

The scheduler's `SystemAccess` masks and LLVM loop vectorization solve different problems.

---

# 62. Interaction with Alignment

Phase 32 already establishes:

```text
compiler-selected alignment by default
explicit @align(N)
```

The new metadata APIs should expose the effective layout:

```text
TypeMeta<T>.alignment
TypeInfo<T>.alignment
```

Typed allocators and ECS storage must honor it.

Example:

```ts
@component
@align(32)
struct ParticleBlock {
    positions: simd<f32, 8>;
}
```

The ECS library does not reinterpret `@align`.

It consumes compiler-derived layout.

---

# 63. Recommended Extended Roadmap

```text
EXISTING

30  Native vectors & matrices
31  Explicit SIMD & masks
32  Generic attribute infrastructure
    + built-in @align/@repr semantics
33  Target features & floating-point modes
34  Auto-vectorization & advanced SIMD


NEW CORE INFRASTRUCTURE

35  Type Packs + TypeId + TypeMeta + Type-Comptime

36  Structured Attributes + Type Properties
    - @fixed_after_pin
    - @fixed_address
    - @type_guid
    - @reflect
    - Movable
    - NeedsDrop

37  Relocation + Generated Type Operations
    - TriviallyRelocatable
    - move glue
    - drop glue integration
    - relocate
    - representation-aware derivation

38  Runtime TypeInfo + Opt-in Reflection
    - TypeInfo<T>
    - lazy descriptor emission
    - ReflectionData<T>

39  Tuple Packs + Distinct Types + ZST
    - variadic tuple construction
    - destructuring
    - distinct
    - zero-sized types

40  Narrow Unsafe Memory + Pinning
    - NonNull<T>
    - Layout
    - typed/raw memory primitives
    - Pin / Pinned<T>

41  Generic Storage Utilities
    - TypeSet<T...>
    - RawColumn<T>
    - typed allocators
    - relocation helpers
    - stable storage


VALIDATION

Archetype ECS Reference Library
```

---

# 64. Dependency Sketch

```text
22 Generics
     │
     ├────────────┐
     │            │
24 Interfaces     │
     │            │
     └──────┐     │
            ▼     ▼
        32 Attributes/Layout
              │
              ▼
             35
              │
              ▼
             36
              │
              ▼
             37
              │
              ▼
             38
              │
        ┌─────┴─────┐
        ▼           ▼
       39          40
        └─────┬─────┘
              ▼
             41
              │
              ▼
      ECS Reference Library
```

Phase 28 may evolve independently.

Phase 29 remains independent tooling/optimization work.

---

# 65. Compiler Pipeline Extension

Recommended type-related pipeline:

```text
Source
  ↓
Lexer
  ↓
Parser / AST
  ↓
Name Resolution
  ↓
Type Resolution
  ↓
Attribute Resolution
  ↓
Generic / Pack Resolution
  ↓
Layout / Representation Analysis
  ↓
Type Property Derivation
  ↓
Generated Type Operations
  ↓
TypeMeta Finalization
  ↓
HIR / MIR as appropriate
  ↓
Optional TypeInfo Emission
  ↓
Optional GC TypeDesc Emission
  ↓
Optional ReflectionData Emission
  ↓
Codegen
```

Not every metadata structure needs to be emitted for every type.

---

# 66. Recommended Core Invariants

1. ECS is not a compiler-owned abstraction.
2. Type packs are compile-time only.
3. Pack elements preserve access qualifiers.
4. No unresolved type pack reaches codegen.
5. `TypeId` is cheap runtime identity, not persistent identity.
6. Persistent identity is explicit through `TypeGuid`/`StableTypeId`.
7. `TypeMeta` is rich compile-time metadata.
8. Rich metadata is erased unless runtime retention is requested.
9. Attributes are represented generically and structurally.
10. Compiler-known and library-defined attributes share the same AST representation.
11. `layout_of(T)` is authoritative across codegen/runtime/metadata.
12. Type properties are derived after attributes and layout are resolved.
13. `NeedsDrop` is independent from trivial relocation.
14. `TriviallyRelocatable` implies `Movable`.
15. `@address_sensitive` disables automatic trivial relocation.
16. `@address_sensitive` does not necessarily imply `NonMovable`.
17. `@non_movable` implies not movable and not trivially relocatable.
18. Pinning is a value/storage property, not simply a type annotation.
19. Relocatability depends on physical inline representation.
20. Moving a heap-backed container does not imply moving its elements.
21. Partial moves and physical relocation are separate systems.
22. TypeInfo is generated only after move/drop/relocation behavior is final.
23. GC trace metadata remains separate from TypeInfo.
24. Runtime reflection is opt-in.
25. Unsafe is narrow and preserves normal type checking.
26. SystemAccess is computed by the ECS library.
27. ECS scheduling does not require compiler-level generalized effects.
28. Auto-vectorization continues to rely on actual alias/access legality proofs.
29. `class` semantics remain independent from GC storage.
30. A reference ECS must be implementable without ECS-specific compiler hooks.

---

# 67. Acceptance Test for the New Infrastructure

After Phase 41, the following should be implementable as ordinary library code:

```ts
@component
struct Position {
    value: vec3;
}

@component
struct Velocity {
    value: vec3;
}

@component(tag)
struct Player {}

@component(storage = stable)
@fixed_after_pin
struct PhysicsBody {
    ...
}
```

and:

```ts
function movement(
    query: Query<
        read Position,
        write Velocity,
        with Player
    >,
    read time: Time
) {
    for (position, velocity) of query {
        velocity.value += position.value * time.delta;
    }
}
```

The library must be able to derive:

```text
component TypeIds
required/excluded sets
read/write sets
component layouts
alignment
drop behavior
relocatability
storage compatibility
```

without compiler-specific ECS behavior.

---

# 68. Acceptance Test for Storage Migration

Given:

```text
Archetype A:
    Position
    Velocity
```

and:

```text
Archetype B:
    Position
    Velocity
    Health
```

migration must select:

```text
TriviallyRelocatable:
    bulk copy/memmove

Movable:
    generated/custom move operation

NonMovable:
    stable-address storage or compile-time/library rejection
```

No double-drop or use-after-move may occur.

---

# 69. Acceptance Test for Runtime Metadata Cost

Program A:

```text
uses TypeMeta only
does not use type erasure
does not use @reflect
```

should not retain rich runtime metadata.

Program B:

```text
uses typeinfo<T>()
```

emits compact `TypeInfo`.

Program C:

```text
@reflect
```

emits `ReflectionData`.

This separation should be testable by symbol/binary inspection.

---

# 70. Final Recommendation

The implementation strategy should be:

```text
finish the current math/SIMD roadmap
        ↓
make Phase 32 attribute representation generic
        ↓
add type-level generic infrastructure
        ↓
add relocation/type-erasure infrastructure
        ↓
add a narrow unsafe/storage foundation
        ↓
build ECS as a normal library
        ↓
only then evaluate whether more language features are actually needed
```

The central architecture remains:

```text
LANGUAGE
    Type packs
    TypeId
    TypeMeta
    structured attributes
    relocation properties
    TypeInfo
    tuple packs
    distinct/ZST
    narrow unsafe
    pinning

STANDARD LIBRARY
    TypeSet
    RawColumn
    typed allocators
    relocation helpers
    stable storage

ECS LIBRARY
    Entity
    Archetype
    Component registry
    Query
    With/Without
    Commands
    Scheduler
    SystemAccess
```

The important boundary is:

```text
compiler:
    generic semantics + actual read/write/move safety

library:
    domain-specific interpretation

scheduler:
    domain-specific access-mask comparison
```

This keeps TypedNative general-purpose while still making archetype ECS, data-oriented programming, high-performance containers, runtime type erasure, serialization, plugin systems, editors, and custom allocators practical and ergonomic.
