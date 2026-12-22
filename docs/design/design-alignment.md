# TypedNative — Design Alignment: Syntax, Metadata, Self-Hosting, and ECS

## Status

**Revision:** 1  
**Purpose:** align the recent design suggestions with the current TypedNative implementation plan and the generic type/ECS infrastructure design.

This document records the decisions that should now be treated as the preferred direction unless superseded by a later dedicated specification.

The main alignment goals are:

- preserve TypedNative's TypeScript-like surface ergonomics;
- keep ownership/access/storage semantics explicit and orthogonal;
- avoid importing Rust syntax where TypedNative has a cleaner alternative;
- keep ECS as a library-level validation target;
- formalize self-hosting requirements as a first-class roadmap concern;
- keep compile-time metadata, runtime type erasure, GC tracing, and runtime reflection separate;
- preserve a small and auditable unsafe boundary;
- avoid over-expanding compiler-level effect/region analysis.

---

# 1. Frozen Control-Flow Surface Syntax

The preferred surface syntax is now:

```ts
if (condition) {
    ...
}

while (condition) {
    ...
}

match (value) {
    ...
}
```

Parentheses around the scrutinee/condition are **required** for these constructs.

This decision is intentional and not merely stylistic.

It provides:

- consistent parsing;
- clear visual separation between condition and body;
- no ambiguity with struct literals;
- a uniform grammar across `if`, `while`, and `match`;
- familiar syntax for developers coming from C, C++, JavaScript, TypeScript, C#, Java, and similar languages.

---

# 2. `if` Syntax

Canonical form:

```ts
if (condition) {
    ...
}
```

With `else`:

```ts
if (condition) {
    ...
} else {
    ...
}
```

With chained conditions:

```ts
if (condition_a) {
    ...
} else if (condition_b) {
    ...
} else {
    ...
}
```

The condition must evaluate to `bool`.

No truthiness is introduced.

Invalid:

```ts
if (1) {
}

if ("hello") {
}
```

---

# 3. `while` Syntax

Canonical form:

```ts
while (condition) {
    ...
}
```

The condition must be `bool`.

`while let` remains a distinct pattern-oriented construct, but should follow the same visual grouping rule where practical.

Preferred form:

```ts
while (let pattern = expression) {
    ...
}
```

or, if the existing parser retains the earlier syntax:

```ts
while (let pattern = expression) {
    ...
}
```

The final `while let` spelling may remain a dedicated syntax decision, but ordinary `while` always requires parentheses.

---

# 4. `match` Is an Expression

`match` should be a true expression.

Example:

```ts
let state = match (health) {
    0 => HealthState.Dead,
    1 => HealthState.Critical,
    else => HealthState.Alive,
};
```

This permits use in:

```ts
let result = match (value) {
    ...
};
```

and:

```ts
return match (result) {
    ...
};
```

`match` should not be defined semantically as merely "syntactic sugar for chained `if let`".

The first implementation may lower to branches similarly to `if let`, but the semantic model should remain dedicated to pattern matching.

This allows future support for:

```text
exhaustiveness
unreachable arms
or-patterns
enum-discriminant optimization
decision trees
jump tables
binding consistency
```

---

# 5. Canonical `match` Syntax

Preferred syntax:

```ts
match (health) {
    h if h <= 0 => {
        commands.destroy(entity);
    },

    h if h < 35 => {
        log_low_health();
    },

    else => {
    },
}
```

Rules:

1. `match` requires parentheses around its scrutinee.
2. `=>` separates pattern/guard from the arm body.
3. Every arm ends with a comma, except that the comma after an arm whose body is a block is optional (Phase 46 rev 25).
4. `else` is the canonical catch-all arm.
5. `else` must be the final arm; an arm after `else` is unreachable and reports E4602 (phase 46 rev 8 is the applicable rule).
6. `else` cannot have a guard.
7. `match` is an expression.
8. A block body and a single-expression body are both allowed.
9. Guards are evaluated only after the pattern matches.
10. Guard failure continues matching subsequent arms.

Single-expression example:

```ts
let category = match (value) {
    0 => Category.Zero,
    1 => Category.One,
    else => Category.Other,
};
```

---

# 6. `else` Is Preferred Over `_` for Catch-All Match Arms

The canonical wildcard/catch-all syntax in `match` is:

```ts
else => ...
```

Example:

```ts
match (value) {
    0 => zero(),
    1 => one(),
    else => other(),
}
```

This is preferred over:

```ts
_ => ...
```

for the final catch-all arm.

The `_` token may still remain available elsewhere in the pattern system where it represents an ignored binding or wildcard sub-pattern.

Examples:

```ts
if (let (_, value) = pair) {
    ...
}
```

or:

```ts
match (message) {
    Message.Data(_, payload) => consume(payload),
    else => ignore(),
}
```

Therefore:

```text
else
    canonical final fallback arm

_
    general pattern wildcard / ignored binding
```

They are related but not identical concepts.

---

# 7. Or-Patterns Use `|`, Not Commas

Pattern alternatives should use:

```ts
0 | 1 => ...
```

not:

```ts
(0, 1) => ...
```

because commas are already semantically important for tuple patterns.

Canonical examples:

```ts
match (value) {
    0 | 1 => "small",
    2 | 3 => "medium",
    else => "other",
}
```

Tuple pattern:

```ts
match (pair) {
    (0, 0) => Origin,
    (x, 0) => Horizontal(x),
    (0, y) => Vertical(y),
    else => Other,
}
```

This preserves an orthogonal pattern grammar:

```text
|
    alternative pattern

,
    tuple/aggregate separator
```

---

# 8. Match Guards

Guards are supported:

```ts
match (health) {
    h if h <= 0 => dead(),
    h if h < 35 => critical(),
    else => alive(),
}
```

A guard does not normally contribute to exhaustiveness.

For example:

```ts
match (value) {
    x if is_special(x) => ...
}
```

is not exhaustive unless a later arm covers all remaining values.

Compiler diagnostics may later detect trivially subsumed guards such as:

```ts
h if h < 35 => ...
h if h < 20 => ...
```

but only when the relationship is provable using simple compiler-known rules.

The compiler is **not** required to solve arbitrary logical implication between guards.

---

# 9. Pattern Matching Implementation Strategy

Recommended semantic pipeline:

```text
Source Match
    ↓
Pattern AST
    ↓
Pattern Type Checking
    ↓
Exhaustiveness / Reachability Analysis
    ↓
Decision Tree / Branch Structure
    ↓
HIR / CFG
```

The first implementation may lower a match to sequential branch checks.

However, the language specification should leave room for later optimization into:

```text
SwitchInt
enum-discriminant switch
jump table
binary decision tree
range decision tree
```

---

# 10. Full Patterns in `for`

`for` should accept a complete pattern rather than only a single identifier.

Current conceptual limitation:

```text
For {
    binding: Symbol
}
```

should evolve toward:

```text
For {
    pattern: Pat
}
```

Canonical examples:

```ts
for (position, velocity) of query {
    ...
}
```

```ts
for (key, value) of map {
    ...
}
```

```ts
for User { name, age } of users {
    ...
}
```

```ts
for value of values {
    ...
}
```

This is required for ergonomic ECS query iteration.

---

# 11. Pattern Access Qualifiers

Pattern bindings should preserve the language's access semantics.

Examples:

```ts
for (read position, write velocity) of query {
    ...
}
```

or, depending on query item typing:

```ts
for (position, velocity) of query {
    ...
}
```

where the yielded tuple already carries:

```text
read Position
write Velocity
```

The compiler must not invent new ownership rules for `for`.

Patterns participate in the existing:

```text
read
write
move
```

semantics.

---

# 12. Struct Field Shorthand

Struct field shorthand should be supported.

Example:

```ts
let x = 10;
let y = 20;

let position = Position {
    x,
    y,
};
```

Equivalent to:

```ts
let position = Position {
    x: x,
    y: y,
};
```

This is low-cost syntax and should be considered independently from struct spread.

---

# 13. Struct Spread Is Deferred or Restricted

Struct spread:

```ts
Position {
    x,
    ..base
}
```

is not equivalent in complexity to field shorthand.

It interacts with:

```text
partial moves
Copy fields
non-Copy fields
drop flags
reinitialization
ownership of remaining fields
```

Therefore one of these strategies should be chosen:

### Initial option

Allow spread only when all implicitly copied fields are `Copy`.

### Later option

Enable full ownership-aware struct spread after Phase 28 partial moves are complete.

The language should not silently perform unexpected partial moves.

---

# 14. Optional Coalescing `??`

Recommended syntax:

```ts
let name = user.nickname ?? "Anonymous";
```

**Informational note (non-normative), phase 03 §5.4n rev 21.**
`user.nickname` is a non-`Copy` field consumed in value position, so this line
requires `--partial-moves`; without the flag it is **E0012**. Use
`user.nickname.clone()` when the field must stay owned (and needs no flag). A
whole-local left operand is a whole-local move and needs neither.

Semantics:

```text
if lhs contains a value:
    return lhs payload

otherwise:
    evaluate rhs
    return rhs
```

The RHS is lazy.

Example:

```ts
let value = cached ?? expensive();
```

`expensive()` executes only when `cached` is empty.

`??` is specifically tied to `Optional<T>`-like semantics.

It must not introduce JavaScript-style falsy coalescing.

For example:

```ts
0 ?? 10
false ?? true
"" ?? "fallback"
```

do not use truthiness.

---

# 15. Contextual Enum Variant Syntax

Contextual enum variant inference is recommended.

Example:

```ts
@component(storage = .Sparse)
```

when `storage` has an expected enum type.

Likewise:

```ts
let mode: StorageKind = .Dense;
```

The compiler resolves:

```text
.Dense
```

against the expected type.

Without an expected type:

```ts
let mode = .Dense;
```

should fail:

```text
error: cannot infer enum type for `.Dense`
```

This keeps inference local and predictable.

---

# 16. Optional Chaining `?.`

Optional chaining is a reasonable future feature:

```ts
user?.address?.city
```

but is not part of the immediate core roadmap.

Initial support, when added, should focus on read-only chaining.

Questions to resolve later:

```text
write through optional chain
method calls
assignment
interaction with `?` propagation
nested Optional flattening
short-circuit behavior
```

Therefore:

```text
status:
    accepted direction
    deferred implementation
```

---

# 17. Trailing Closures

Trailing closures remain deferred.

Potential syntax:

```ts
query.for_each {
    ...
}
```

or:

```ts
query.for_each((value) => {
    ...
});
```

The first form may introduce ambiguity with block statements and call syntax.

Do not freeze trailing closure syntax until the ordinary closure grammar is stable.

---

# 18. Named and Default Parameters

Named/default parameters remain deferred.

They interact with:

```text
overload resolution
generic inference
default evaluation
ABI
method resolution
call-site ambiguity
```

They should be designed separately rather than inserted into the overload model incrementally.

---

# 19. Remove `::` from TypedNative Surface Syntax

TypedNative should not use `::` as a surface-language path separator.

Prefer:

```text
.
```

for:

```text
module.member
type.associated_member
value.field
value.method
```

Examples:

```ts
engine.ecs.World
```

```ts
Position.typeid()
```

```ts
player.health
```

This keeps the language visually coherent and closer to TypeScript/Python-style navigation than Rust/C++ namespace syntax.

---

# 20. Type as Receiver

Operations whose natural subject is a type should use the type as receiver.

Preferred:

```ts
T.typeid()
T.type_name()
T.size_of()
T.align_of()
T.typeinfo()
T.has_attr("component")
T.is_trivially_relocatable()
```

This integrates cleanly with UFCS/method-call sugar.

Conceptually:

```text
T.typeid()
```

may resolve to:

```text
typeid(T)
```

internally.

No special turbofish syntax is required for these operations.

---

# 21. Type/Value Disambiguation Must Not Depend on Capitalization

Do **not** define:

```text
uppercase identifier = type
lowercase identifier = value
```

Capitalization is a naming convention, not a semantic rule.

The resolver already has enough information to distinguish namespaces.

For:

```ts
T.typeid()
```

the parser produces a normal path/member expression.

Name resolution determines whether `T` is:

```text
type
value
module
associated namespace
```

This is more robust than capitalization-based parsing.

---

# 22. Generic Call Syntax Remains Open

Do not freeze:

```ts
default[Position]()
```

as the generic-call fallback.

Square brackets overlap conceptually with indexing:

```ts
foo[index]()
```

The preferred direction is:

```ts
default<Position>()
```

with contextual parser/lookahead rules if explicit generic arguments are necessary.

However, many type-oriented APIs should avoid this issue entirely through:

```ts
Position.default()
Position.typeid()
Position.typeinfo()
```

Generic call syntax should receive its own grammar decision.

---

# 23. Module System Becomes a Self-Hosting Requirement

The current compiler plan needs an explicit module/package roadmap before serious self-hosting.

Required capabilities include:

```text
module declaration
import
qualified paths
visibility
aliases
re-export
package boundaries
dependency resolution
cycle diagnostics
```

Preferred path separator:

```text
.
```

Example conceptual syntax:

```ts
import compiler.hir;
import compiler.mir;
import compiler.ty.TypeContext;
```

The exact import grammar remains open.

---

# 24. Self-Hosting Is a Dedicated Roadmap Track

Self-hosting requirements should not be hidden in unrelated feature phases.

Recommended parallel roadmap track:

```text
SELF-HOST READINESS

S1  Modules / Packages

S2  Core Dynamic Collections
    - Vec<T>
    - Map<K,V>
    - Set<T>
    - StringBuilder / ByteBuffer

S3  Full Pattern Matching
    - match expression
    - exhaustiveness
    - guards
    - full for patterns

S4  FFI / OS Interop
    - extern "C"
    - process invocation
    - filesystem
    - environment
    - dynamic/static library linkage

S5  Compiler Runtime Utilities
    - arenas
    - index vectors
    - diagnostics buffers
    - path handling
    - source maps

S6  Bootstrap Pipeline
    - stage0
    - stage1
    - stage2
    - stage1/stage2 equivalence checks
```

This track may progress alongside Phases 35–41.

---

# 25. Growable Collections Are Critical for Self-Hosting

A self-hosted compiler requires efficient dynamic collections.

At minimum:

```text
Vec<T>
Map<K,V>
Set<T>
StringBuilder
ByteBuffer
```

These should be first-class standard-library facilities.

The compiler implementation should not rely on exotic runtime features merely to build basic IR and symbol tables.

---

# 26. Generic FFI Is Critical for Self-Hosting

Current internal compiler whitelists are not sufficient for a compiler written in TypedNative.

The language eventually needs:

```ts
extern "C" function ...
```

or equivalent.

Required use cases:

```text
clang invocation
linker invocation
OS APIs
LLVM C API if retained
filesystem
process creation
environment variables
dynamic libraries
```

FFI should be a dedicated design, not an ad hoc list of privileged compiler functions.

---

# 27. Static Pass Manager Is Preferred Where the Pass Set Is Known

The compiler pass pipeline is normally known at compile time.

Therefore a static pipeline is preferred when practical.

Conceptually:

```ts
type Passes = (
    ResolvePass,
    TypeCheckPass,
    HirLoweringPass,
    MirLoweringPass,
    AccessPass,
);

for type Pass of Passes {
    Pass.run(ctx);
}
```

Benefits:

```text
direct calls
monomorphization
possible inlining
no required vtable
no required heap allocation for pass objects
```

Dynamic dispatch remains valid for plugin/extensible pipelines.

The recommendation is:

```text
known compiler pipeline
    static

runtime-extensible/plugin pipeline
    dynamic
```

---

# 28. Metadata Layers Must Remain Separate

Do not collapse all type metadata into one descriptor.

Maintain distinct concerns:

```text
TypeMeta<T>
    compile-time rich metadata

TypeInfo<T>
    runtime minimal type-erasure descriptor

GcTypeDesc<T>
    runtime GC tracing metadata

ReflectionData<T>
    runtime rich reflection, opt-in
```

They may share compiler-generated layout and operation metadata.

They should not necessarily share one physical runtime table.

---

# 29. `TypeMeta<T>`

Compile-time only.

Contains potentially rich information:

```text
type identity
name
fields
attributes
interfaces
generic arguments
layout
Movable
TriviallyRelocatable
NeedsDrop
AddressSensitive
NonMovable
```

Using `TypeMeta<T>` should not retain rich runtime reflection data.

---

# 30. `TypeInfo<T>`

Compact runtime descriptor for type-erased storage.

Conceptually:

```text
TypeInfo {
    id
    size
    alignment

    flags

    move_fn
    drop_fn
}
```

Emitted only when needed.

---

# 31. `GcTypeDesc<T>`

GC-specific descriptor.

Conceptually:

```text
GcTypeDesc {
    size
    alignment
    trace_fn
}
```

It may share:

```text
layout_of(T)
```

with `TypeInfo`, but should remain semantically separate.

This keeps the GC replaceable and prevents every erased type from depending on the collector.

---

# 32. `ReflectionData<T>`

Rich runtime reflection is opt-in.

Example:

```ts
@reflect
struct Transform {
    position: vec3;
    rotation: Quat;
    scale: vec3;
}
```

May emit:

```text
field names
field offsets
field runtime type information
selected retained attributes
editor metadata
serialization metadata
```

No `@reflect` means no mandatory rich runtime reflection.

The "selected retained attributes" are fixed by Phase 38 P38.2.15 (rev 8): every attribute on
the `@reflect` declaration except `@reflect` itself, in source order, encoded as bool/int/string
values only.

---

# 33. `Movable`

Definition:

> A live value can be transferred to another storage location while preserving its semantic invariants.

The move may require code.

Possible custom move work:

```text
transfer ownership
update back-pointers
update external registries
move fields
invalidate source
```

Therefore:

```text
Movable != memcpy-safe
```

---

# 34. `TriviallyRelocatable`

Definition:

```text
memcpy(dst, src, sizeof(T))
+
treat src as dead
```

is sufficient.

Invariant:

```text
TriviallyRelocatable => Movable
```

---

# 35. Custom `drop` Does Not Disable Trivial Relocation

A custom destructor alone must not imply:

```text
TriviallyRelocatable = false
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

may validly be:

```text
Movable               = true
TriviallyRelocatable  = true
NeedsDrop             = true
```

Relocation:

```text
copy bytes to destination
source becomes dead
destination becomes live
drop destination later
```

The source must not be dropped after relocation.

---

# 36. Custom Move/Relocate Does Disable Trivial Relocation

If a type requires a custom move or relocate operation to preserve invariants:

```text
TriviallyRelocatable = false
```

but it may remain:

```text
Movable = true
```

Example:

```text
address-sensitive registered object
```

whose move operation updates a registry.

---

# 37. `@address_sensitive`

Meaning:

> The type may depend semantically on its physical address.

Effect:

```text
automatic TriviallyRelocatable derivation disabled
```

It does not automatically imply:

```text
Movable = false
```

A valid custom move may still exist.

---

# 38. `@non_movable`

Meaning:

```text
Movable = false
TriviallyRelocatable = false
```

The type requires stable-address storage after initialization.

---

# 39. Relocatability Is Representation-Aware

Do not derive relocatability only from generic parameters.

Example:

```text
Vec<T>
```

typically stores:

```text
ptr
len
capacity
```

Moving the `Vec<T>` object does not move its heap elements.

Therefore the container itself may be trivially relocatable even when `T` is not.

By contrast:

```text
Array<T,N>
SmallVec<T,N>
```

with inline `T` values inherit relocation constraints from those inline values.

The compiler must reason from physical inline representation.

---

# 40. ECS Access/Effect Regions Stay Out of the Critical Path

For:

```ts
Query<
    read Position,
    write Velocity
>
```

the ECS library has enough information to generate:

```text
SystemAccess {
    reads  = { Position }
    writes = { Velocity }
}
```

The scheduler compares these masks.

No compiler-level generalized effect system is required.

Responsibility split:

```text
compiler:
    validates actual read/write/move handles

ECS library:
    derives Query metadata

scheduler:
    compares SystemAccess
```

Generalized effects remain future research.

---

# 41. ECS Remains a Library Validation Target

The target API remains:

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

The compiler must not acquire ECS-specific branches merely to support this API.

---

# 42. Revised Feature Classification

## Freeze now

```text
if/while/match require parentheses

match is an expression

match guards

else as canonical final catch-all arm

or-pattern uses |

for accepts full patterns

struct field shorthand

?? Optional coalescing

contextual .Variant inference

. as preferred path/member separator

type-as-receiver APIs

no capitalization-based type parsing

TypeMeta / TypeInfo / GcTypeDesc / ReflectionData separation

custom drop does not disable TriviallyRelocatable

compiler effect regions not required for ECS

self-hosting gets an explicit roadmap track
```

## Accepted direction, defer implementation

```text
?. optional chaining

full struct spread

Pin / Pinned

general module syntax

runtime-rich reflection

stable type GUID

generic FFI details
```

## Keep open

```text
explicit generic call syntax

while-let final spelling

import syntax

visibility syntax

package format

trailing closures

named/default parameters
```

---

# 43. Revised Roadmap Interaction

Existing:

```text
30  Native vectors & matrices
31  Explicit SIMD
32  Generic structured attribute infrastructure
33  Target features & FP modes
34  Auto-vectorization
```

Generic infrastructure:

```text
35  Type Packs + TypeId + TypeMeta + Type-Comptime

36  Structured Attributes + Type Properties

37  Relocation + Generated Type Operations

38  Runtime TypeInfo + Opt-in Reflection

39  Tuple Packs + Distinct Types + ZST

40  Narrow Unsafe Memory + Pinning

41  Generic Storage Utilities
```

Parallel self-hosting track:

```text
S1  Modules / Packages
S2  Dynamic Collections
S3  Full Pattern Matching
S4  FFI / OS Interop
S5  Compiler Runtime Utilities
S6  Bootstrap Pipeline
```

Validation:

```text
Archetype ECS Reference Library
Self-Hosted Compiler Prototype
```

---

# 44. Final Alignment Summary

The revised TypedNative direction is:

```text
SURFACE LANGUAGE

if (condition)
while (condition)
match (value)

match:
    expression
    guards
    =>
    comma-terminated arms
    else fallback
    | or-patterns

for:
    full patterns

paths:
    dot-based

type operations:
    Type.member()
```

The runtime/type system remains:

```text
Type
Access
Storage
ABI/Representation
```

Metadata remains layered:

```text
TypeMeta
    compile-time

TypeInfo
    runtime type erasure

GcTypeDesc
    runtime tracing

ReflectionData
    runtime reflection
```

Relocation remains separate from ownership:

```text
Move
    semantic ownership transfer

Movable
    legal physical relocation

TriviallyRelocatable
    bytewise relocation

Pinned / NonMovable
    stable-address requirements
```

ECS remains:

```text
library-level
metadata-driven
type-pack-driven
scheduler-owned access masks
```

Self-hosting becomes:

```text
an explicit parallel roadmap concern
```

rather than an accidental late-stage milestone.

The resulting design keeps TypedNative ergonomic at the surface while preserving the explicitness, analyzability, and low-level control expected from a native systems language.
