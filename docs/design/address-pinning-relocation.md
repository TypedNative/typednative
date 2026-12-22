# TypedNative — Design Alignment: Address Stability, Pinning, Construction, and Relocation

## Status

**Revision:** 2  
**Purpose:** consolidate the TypedNative design for copying, moving, relocation, address stability, pinning, direct construction, generic type-property constraints, and initialization lifecycle.

This revision supersedes the previous address/pinning/relocation alignment where the two conflict.

The revised model explicitly separates:

```text
Construction
Ownership Move
Physical Relocation
Address Stability
Pinning
Destruction
```

This separation is required to make `FixedAddress`, `Pinned<T>`, self-referential values, generic storage, ECS, and direct construction consistent.

---

# 1. Design Goal

TypedNative should answer these questions independently:

```text
Can this value be duplicated?
Can ownership of this live value be moved?
Can this live value be physically relocated as raw bytes?
Must every live instance keep a fixed physical address?
If this value becomes pinned, may that pin later be released?
Does this value require destruction?
```

The primary type properties are:

```text
Copyable
Movable
TriviallyRelocatable
FixedAddress
NeedsDrop
```

Pin lifecycle may additionally use the structural property:

```text
FixedAfterPin
```

The primary value/storage state is:

```text
Pinned<T>
```

with:

```text
pin(...)
unpin(...)
```

---

# 2. Preferred Public Terminology

Use publicly:

```text
Copyable
Movable
TriviallyRelocatable
FixedAddress
FixedAfterPin
NeedsDrop

Pinned<T>
pin()
unpin()

@fixed_address
@fixed_after_pin
```

Avoid as primary public terminology:

```text
AddressIndependent
AddressSensitive
DynamicAddress
StaticAddress
Unpin
```

The design should describe the observable rule, not an abstract reason for it.

---

# 3. Three Operations That Must Not Be Confused

The compiler must distinguish:

```text
Construction
    materializes a new value directly in destination storage

Ownership Move
    transfers semantic ownership/responsibility of an already-live value

Physical Relocation
    changes the physical address of an already-live value
```

These are not synonyms.

This distinction is essential for `FixedAddress`.

A fixed-address value may be **constructed** even though it cannot later be **moved/relocated**.

---

# 4. Construction Is Not a Move

Consider:

```ts
@fixed_address
struct NativeMutex {
    ...
}
```

and:

```ts
let mutex = NativeMutex();
```

The semantic model must **not** be:

```text
construct temporary NativeMutex
        ↓
move temporary into mutex
```

because:

```text
NativeMutex.Movable = false
```

Instead:

```text
reserve final destination for mutex
        ↓
construct NativeMutex directly in destination
        ↓
mark value Live
```

This is destination/in-place construction.

---

# 5. Guaranteed Direct Construction

For non-movable/fixed-address values, direct construction is mandatory.

Conceptually:

```text
destination slot
    ↓
Initializing
    ↓
write fields directly into destination
    ↓
Live
```

No live temporary exists.

This applies to:

```text
local initialization
return values
field initialization
container insertion
pinned construction
FFI out-values
```

where required.

The surface syntax should remain ergonomic:

```ts
let mutex = NativeMutex();
```

The user should not need an `emplace<T>()` syntax for ordinary initialization merely because the type is fixed-address.

---

# 6. Destination-Passing Returns

Returning a fixed-address/non-movable value must also support direct construction.

Example:

```ts
function create_mutex(): NativeMutex {
    return NativeMutex();
}
```

Conceptually:

```text
caller reserves final result slot
        ↓
callee constructs NativeMutex directly into result slot
        ↓
return completes without relocating a live NativeMutex
```

The implementation may use ABI-level hidden result pointers or another backend strategy.

The semantic guarantee is:

> Returning a non-movable value does not require moving a live value.

---

# 7. `Copyable`

`Copyable` answers:

> Can another logically valid instance be created through the language's copy semantics?

Examples commonly expected to be copyable:

```text
i32
f32
bool
vec3
small POD-like structs
```

Resource owners such as file handles are normally not copyable.

`Copyable` concerns duplication, not relocation.

---

# 8. `Movable`

`Movable` answers:

> Can an already-live value transfer ownership into another physical storage location while preserving its invariants?

A move may require code:

```text
field transfer
back-pointer repair
external registry update
source invalidation
ownership transfer
```

Therefore:

```text
Movable != TriviallyRelocatable
```

A type may be:

```text
Movable = true
TriviallyRelocatable = false
```

---

# 9. `TriviallyRelocatable`

Definition:

```text
memcpy(dst, src, sizeof(T))
+
treat src as dead
```

is sufficient to relocate an already-live `T`.

Invariant:

```text
TriviallyRelocatable => Movable
```

The source must not subsequently be dropped.

---

# 10. `NeedsDrop`

`NeedsDrop` means a live value must execute destruction logic when its lifetime normally ends.

Examples:

```text
file handle
owned allocation
socket
GPU resource
runtime registration
```

It is independent from trivial relocation.

This is valid:

```text
Copyable               = false
Movable                = true
TriviallyRelocatable   = true
FixedAddress           = false
NeedsDrop              = true
```

---

# 11. Custom `drop` Does Not Disable Trivial Relocation

Example:

```ts
struct FileHandle {
    handle: OSHandle;

    drop(self) {
        close(self.handle);
    }
}
```

The type may still be trivially relocatable if its representation has no address-dependent invariant.

Valid relocation:

```text
copy bytes to destination
mark source dead
eventually drop destination
```

A custom destructor by itself does not imply non-trivial movement.

---

# 12. Custom Move Means Non-Trivial Relocation

If moving a value requires semantic repair:

```text
Movable = true
TriviallyRelocatable = false
```

Example:

```ts
struct RegisteredObject {
    registration: Registration;
}
```

whose move operation performs:

```text
unregister old address
move state
register new address
```

This type is not necessarily `FixedAddress`.

Its address may change, but only through its valid custom move operation.

---

# 13. `FixedAddress`

`FixedAddress` means:

> Once an instance reaches the `Live` state, its physical address must never change.

For a fixed-address type:

```text
FixedAddress           = true
Movable                = false
TriviallyRelocatable   = false
```

Example:

```ts
@fixed_address
struct NativeMutex {
    ...
}
```

Important:

```text
FixedAddress prevents moving/relocating a live value.
It does not prevent direct construction.
```

---

# 14. `@fixed_address`

Recommended annotation:

```ts
@fixed_address
struct NativeMutex {
    ...
}
```

It affects:

```text
construction lowering
Storage Analysis
allocator selection
container compatibility
ECS storage
FFI
relocation diagnostics
pinning
```

A `@fixed_address` value must be created directly in storage that can satisfy its lifetime and address-stability requirements.

---

# 15. `FixedAfterPin`

A different category is useful for types that are movable before pinning but must remain permanently pinned once address-dependent invariants may be established.

Recommended annotation:

```ts
@fixed_after_pin
struct SelfRef {
    ...
}
```

Semantics:

```text
before pin:
    value may be Movable

after pin:
    pinned state is permanent
    normal unpin is forbidden
```

This avoids flow-sensitive attempts to prove whether a particular value has already created a self-reference or other address-dependent invariant.

---

# 16. Why `FixedAfterPin` Is Structural

The compiler should not attempt to infer:

> this specific instance has not yet stored a pointer to itself, therefore it may safely unpin.

That would require flow-sensitive reasoning over arbitrary aliases and user code.

Instead:

```text
normal type
    pin may later be released

@fixed_after_pin type
    once pinned, unpin is permanently forbidden

@fixed_address type
    address is fixed from first Live state
```

This rule is structural, decidable, and auditable.

---

# 17. No Public `Unpin` Trait

Do not expose:

```ts
struct Foo implements Unpin {
}
```

The language does not need Rust's public `Unpin` auto-trait model.

Use:

```text
Pinned<T>
pin
unpin
FixedAddress
FixedAfterPin
```

The compiler may internally query:

```text
can_unpin(T)
```

but that query is structural, not a user-implemented interface and not a flow-sensitive proof.

---

# 18. `Pinned<T>` Is a Value/Storage State

`Pinned<T>` means:

> This specific value currently has a stable physical address that must be preserved.

Pinning is not immutability.

Valid:

```ts
write pinned: Pinned<Node>;
pinned.value = 42;
```

Forbidden:

```text
relocate the underlying Node
```

Thus:

```text
Pinning != const
Pinning != read-only
```

---

# 19. Pinning an Existing Movable Value

For a normal movable value:

```ts
let state = FutureState();
let pinned = pin(move state);
```

is valid.

Semantically:

```text
existing Live movable T
        ↓
select final stable storage
        ↓
move T into final stable storage
        ↓
establish pinned state
        ↓
Pinned<T>
```

This form requires:

```text
T.Movable = true
```

---

# 20. Direct Pinned Construction

A second form is required when no intermediate movable value should exist:

```ts
let pinned = pin(NativeMutex());
```

or for any value where direct pinned construction is desirable.

Semantically:

```text
construction expression
        ↓
select final stable destination
        ↓
construct T directly there
        ↓
mark T Live
        ↓
establish pinned state
        ↓
Pinned<T>
```

No live temporary is created.

This is the correct route for `@fixed_address` types that need a `Pinned<T>` handle.

---

# 21. `pin(move value)` and `pin(T(...))` Are Different Operations Internally

Surface syntax may remain compact, but lowering must distinguish:

```text
pin(move existing_value)
    requires Movable
    relocates an existing live value before pinning

pin(construction_expression)
    performs direct construction in stable storage
    does not require moving an existing live value
```

This resolves the earlier contradiction between:

```text
FixedAddress => Movable = false
```

and pin construction.

---

# 22. `unpin(...)`

Preferred operation:

```ts
let value = unpin(move pinned);
```

For an ordinary type:

```text
FixedAddress = false
FixedAfterPin = false
```

unpinning may be permitted.

For:

```text
FixedAfterPin = true
```

normal `unpin` is forbidden after pinning.

For:

```text
FixedAddress = true
```

the underlying live value cannot be converted into a freely movable value.

No public `Unpin` trait is required.

---

# 23. `Pinned<T>` Handle and Lifetime

A `Pinned<T>` handle may refer to storage whose lifetime is shorter than the whole program.

TypedNative should not require Rust-style lifetime syntax such as:

```text
Pinned<'a, T>
```

in the normal surface language.

Instead, lifetime/provenance is tracked through:

```text
Escape Analysis
Region Analysis
Storage Analysis
```

The compiler must ensure that a pinned handle cannot outlive the storage containing its object.

---

# 24. Stack-Pinned Values

Stack storage may be used when the compiler proves:

```text
the value does not escape the frame
the storage address remains stable
the pinned handle does not outlive the slot
```

Conceptually:

```text
Stack + Local + StableAddress
```

may therefore be valid.

But stack storage is not inherently stable by language definition.

---

# 25. Final Storage Must Be Chosen Before Pinning

A critical rule:

> Storage Analysis must determine the final stable storage of a pinned value before the pinned state is established.

Forbidden strategy:

```text
pin object on stack
        ↓
later discover escape
        ↓
promote/move object to heap
```

because the promotion would relocate an already-pinned value.

Correct strategy:

```text
analyze escape/storage requirements
        ↓
choose stack / owned heap / region / traced storage
        ↓
construct or move value there
        ↓
establish pin
```

---

# 26. Escaping Pinned Values

Example:

```ts
function create(): Pinned<State> {
    return pin(State());
}
```

If the value escapes, the compiler must select an escaping stable storage strategy before pin establishment:

```text
Heap + Owned + StableAddress
Heap + Region + StableAddress
Heap + Traced + StableAddress
```

or reject the program if no valid strategy exists.

---

# 27. Initialization State Machine

The compiler should model construction lifecycle explicitly:

```text
Uninitialized
      ↓
Initializing
      ↓
Live
      ↓
 ┌────┴────┐
 ↓         ↓
Moved    Dropped
```

`FixedAddress` relocation restrictions begin when the value becomes:

```text
Live
```

During `Initializing`, the compiler is constructing the value directly in its final storage.

There is not yet a complete live `T` that can be semantically moved.

---

# 28. Whole-Object `drop` Requires `Live`

Normative rule:

> The destructor of `T` may execute only after the whole `T` reaches `Live`.

Therefore:

```text
Initializing T
```

must never invoke:

```text
T.drop()
```

because the destructor may assume that all type invariants and fields are fully initialized.

---

# 29. Panic/Abort During Initialization

TypedNative v1 uses:

```text
panic => abort
```

with no user-visible stack unwinding.

Therefore, if panic occurs during initialization:

```text
Initializing
    ↓ panic
process abort
```

no partial-object destructor path is required for panic handling.

This significantly simplifies the v1 construction model.

---

# 30. Recoverable Initialization Failure

Recoverable failure through ordinary control flow, such as:

```text
Result<T, E>
```

is different from panic.

If construction fails after some fields became live:

```text
field A initialized
field B initialized
field C initialization fails
```

the whole object never reaches `Live`.

Therefore:

```text
T.drop()
```

must not run.

Instead, compiler-generated cleanup must:

```text
drop initialized fields in reverse initialization order
release raw destination storage if required
```

Only fields that reached their own live state are destroyed.

---

# 31. Future Limited Unwind

If TypedNative later introduces limited runtime unwind to a task/thread boundary, the same partial-initialization mechanism should be reused.

Rule:

```text
partially initialized T
    never runs whole-T drop

initialized fields
    may receive compiler-generated cleanup
```

The v1 language does not need unwind to implement this model.

---

# 32. Self-Referential Values Before Pinning

A value must remain completely valid and non-self-address-dependent before pinning.

Normative rule:

> Fields that will become self-referential after pinning must hold a valid non-self-referencing state before pin establishment.

Incorrect:

```ts
let value = SelfRef();
value.ptr = value.data.address();
let pinned = pin(move value);
```

because pinning may move `value`.

---

# 33. Safe Pre-Pin Representation

Recommended shape:

```ts
@fixed_after_pin
struct SelfRef {
    data: string;
    ptr: Ptr<u8>?;
}
```

Before pinning:

```text
ptr = null
```

or another valid non-self-referencing state.

Then:

```ts
let pinned = pin(SelfRef {
    data: "...",
    ptr: null,
});

pinned.initialize_self_reference();
```

Only after pinning may:

```text
ptr -> pinned.data
```

be established.

---

# 34. Post-Pin Initialization Rule

General rule:

```text
construct valid movable/non-self-referencing representation
        ↓
place in final stable storage
        ↓
establish pin
        ↓
create address-dependent invariants
```

This is the preferred lifecycle for:

```text
self-references
intrusive structures
async state machines
foreign registrations
callbacks storing self pointers
```

---

# 35. Representation-Aware Relocation

Relocation properties derive from physical inline representation.

A heap-backed:

```text
Vec<T>
```

typically contains:

```text
ptr
len
capacity
```

Relocating the `Vec<T>` object does not relocate its elements.

Therefore the container object may be trivially relocatable even when `T` is not.

---

# 36. Inline Containers

Inline storage behaves differently.

Examples:

```text
Array<T,N>
SmallVec<T,N>
InlineArray<T,N>
```

physically contain `T` values.

Their relocation properties must account for the relocation properties of those inline elements.

The compiler must reason from representation, not merely generic arguments.

---

# 37. Property Matrix

## Primitive/value type

```text
i32

Copyable               true
Movable                true
TriviallyRelocatable   true
FixedAddress           false
FixedAfterPin          false
NeedsDrop              false
```

## Resource handle

```text
FileHandle

Copyable               false
Movable                true
TriviallyRelocatable   true
FixedAddress           false
FixedAfterPin          false
NeedsDrop              true
```

## Custom-relocated type

```text
RegisteredObject

Copyable               false
Movable                true
TriviallyRelocatable   false
FixedAddress           false
FixedAfterPin          false
NeedsDrop              maybe
```

## Self-referential-after-pin type

```text
SelfRef

Copyable               false
Movable                true
TriviallyRelocatable   maybe before pin, normally false by declaration
FixedAddress           false
FixedAfterPin          true
NeedsDrop              maybe
```

## Permanently stable-address type

```text
NativeMutex

Copyable               false
Movable                false
TriviallyRelocatable   false
FixedAddress           true
FixedAfterPin          irrelevant
NeedsDrop              maybe
```

---

# 38. Derivation Rules

Conceptually:

```text
derive_type_properties(T):

    determine Copyable
    determine NeedsDrop
    determine FixedAfterPin annotation/property

    if T has @fixed_address:
        FixedAddress = true
        Movable = false
        TriviallyRelocatable = false
        return

    FixedAddress = false

    if T has custom move/relocate:
        Movable = true
        TriviallyRelocatable = false
        return

    inspect physical inline representation

    if all required inline fields are TriviallyRelocatable:
        Movable = true
        TriviallyRelocatable = true
        return

    if all required inline fields are Movable:
        Movable = true
        TriviallyRelocatable = false
        return

    Movable = false
    TriviallyRelocatable = false
```

`NeedsDrop` remains orthogonal.

`FixedAfterPin` governs pin lifecycle rather than ordinary pre-pin relocation.

---

# 39. Important Inference Rules

Do not infer:

```text
FixedAddress = true
```

merely because:

```text
TriviallyRelocatable = false
```

A custom-movable type may still change address.

Likewise, do not infer:

```text
FixedAfterPin = true
```

from arbitrary pointer fields or runtime behavior.

It is structural/compiler-known.

---

# 40. Generic Property Constraints Use `where`

For generic input requirements, the preferred syntax is:

```ts
function relocate<T>(
    write dst: T,
    move src: T
)
where T.Movable
{
    ...
}
```

For trivial relocation only:

```ts
function relocate_trivial<T>(
    write dst: T,
    move src: T
)
where T.TriviallyRelocatable
{
    ...
}
```

This produces diagnostics at the call site.

Compiler properties are not nominal interfaces.

Avoid modeling:

```ts
T: TriviallyRelocatable
```

as if `TriviallyRelocatable` were a user-implemented interface.

---

# 41. `where` vs Interface Constraints

Keep these distinct:

```text
<T: Drawable>
    nominal/interface constraint

where T.TriviallyRelocatable
    compiler-derived structural property constraint
```

This prevents type properties from becoming fake traits or runtime-dispatch concepts.

---

# 42. Structural Specialization Uses `when`

TypedNative should not introduce Zig-style general `comptime`.

For compile-time structural specialization inside a generic body, use:

```ts
when (T.TriviallyRelocatable) {
    ...
} else {
    ...
}
```

Example:

```ts
function relocate<T>(
    write dst: T,
    move src: T
)
where T.Movable
{
    when (T.TriviallyRelocatable) {
        raw_memmove(dst, src);
    } else {
        T.move_into(dst, src);
    }
}
```

---

# 43. `when` Is Not General Compile-Time Execution

Normative rule:

> `when` evaluates only a closed, compiler-known structural predicate language. It never invokes arbitrary user code, an interpreter, a VM, or runtime execution during type checking.

This is an architectural boundary.

Initially allowed predicate categories may include:

```text
T.Copyable
T.Movable
T.TriviallyRelocatable
T.FixedAddress
T.FixedAfterPin
T.NeedsDrop

!predicate
predicate && predicate
predicate || predicate
```

Additional predicates must remain compiler-defined and structurally decidable.

---

# 44. Type Checking Never Executes Arbitrary User Code

This rule should be global:

> Type checking never invokes arbitrary user-code execution.

Therefore TypedNative does not adopt Zig's general-purpose `comptime` execution model.

Compile-time facilities should remain structural:

```text
where
when
for type
TypeMeta
type packs
compiler-known constants/metadata
```

---

# 45. Type-Level Pack Iteration Uses `for type`

Instead of:

```ts
for type T of Components {
    ...
}
```

prefer:

```ts
for type T of Components {
    ...
}
```

This is not runtime iteration and not arbitrary compile-time execution.

It is compiler-owned structural expansion over a type pack.

---

# 46. Generic Bodies Are Still Checked Abstractly

A generic body can be validated once against abstract facts.

Example:

```ts
function relocate<T>(...)
where T.Movable
{
    when (T.TriviallyRelocatable) {
        ...
    } else {
        ...
    }
}
```

Compiler facts:

```text
outer function:
    T.Movable = true

true branch:
    T.TriviallyRelocatable = true
    therefore T.Movable = true

false branch:
    T.Movable = true
    T.TriviallyRelocatable = false
```

This does not require knowing a concrete `T`.

---

# 47. Monomorphization Resolves Property Selection

TypedNative's generic model assumes monomorphization.

For:

```text
relocate<Position>
```

if:

```text
Position.TriviallyRelocatable = true
```

the `when` true branch is selected.

For:

```text
relocate<RegisteredObject>
```

the custom-move branch is selected.

No runtime trait/interface dispatch is required.

Normative rule:

> Type-property queries and `when` specialization are resolved by the compiler's type-property system and monomorphization, not through runtime interface dispatch.

---

# 48. Storage Analysis

Storage Analysis must respect:

```text
FixedAddress
FixedAfterPin
Pinned<T>
alignment
escape behavior
lifetime strategy
ownership strategy
```

Possible stable storage includes:

```text
Stack + Local + StableAddress
Heap + Owned + StableAddress
Heap + Region + StableAddress
Heap + Traced + StableAddress
```

The correct choice depends on escape/lifetime analysis.

---

# 49. GC v1 Is Explicitly Non-Moving

TypedNative v1 GC is:

```text
tracing
stop-the-world
mark-and-sweep
non-moving
```

This is a v1 architectural decision.

Consequences:

```text
managed objects naturally retain physical address
Pinned<T> does not require GC pin bits
@fixed_address does not require special compacting-GC regions
```

---

# 50. Future Moving GC

A future moving collector is not part of the v1 design.

If introduced later, it must preserve the existing language contract.

Possible implementation techniques could include:

```text
non-moving regions
pinned allocations
segregated heaps
collector-specific pinning
```

But the language-level meaning of stable address must not change.

---

# 51. ECS Integration

ECS storage may use compile-time type properties.

```text
TriviallyRelocatable = true
    dense migration may use memmove

Movable = true
TriviallyRelocatable = false
    migration uses move_fn/custom move

FixedAddress = true
    use stable/sparse/boxed/pinned storage
    or reject incompatible storage
```

For generic library code:

```ts
when (T.TriviallyRelocatable) {
    ...
} else when (T.Movable) {
    ...
} else {
    ...
}
```

is resolved structurally during monomorphization.

---

# 52. FFI Integration

FFI often requires stable addresses only for selected instances.

Prefer:

```text
Pinned<T>
```

when the foreign API retains a pointer to a particular object.

Use:

```text
@fixed_address
```

only when every live instance of the type inherently requires stable address.

Use:

```text
@fixed_after_pin
```

when the value is movable until it enters an address-dependent lifecycle.

---

# 53. Interaction with `trusted`

`trusted` does not revoke address guarantees.

Generic raw relocation must reject:

```text
FixedAddress values
Pinned values
```

unless a dedicated trusted primitive has a narrowly specified semantic reason to do otherwise.

Likewise, trusted code does not turn construction into relocation.

The compiler should preserve the distinctions:

```text
construct
move
relocate
pin
unpin
drop
```

even inside trusted low-level code.

---

# 54. `TypeMeta<T>`

Recommended compile-time metadata:

```text
TypeMeta<T> {
    copyable
    movable
    trivially_relocatable
    fixed_address
    fixed_after_pin
    needs_drop
}
```

Potential type-level queries:

```ts
T.is_copyable()
T.is_movable()
T.is_trivially_relocatable()
T.has_fixed_address()
T.is_fixed_after_pin()
T.needs_drop()
```

Exact spelling may still evolve.

---

# 55. `TypeInfo<T>`

Runtime type-erasure metadata may include compact flags only when useful:

```text
Copyable
Movable
TriviallyRelocatable
FixedAddress
NeedsDrop
```

`FixedAfterPin` may remain compile-time/storage metadata unless runtime-erased storage needs it.

Compile-time properties must not force runtime descriptor emission unnecessarily.

---

# 56. Diagnostics

Recommended direct diagnostics:

```text
cannot move live value of fixed-address type

fixed-address value must be constructed directly in final storage

cannot relocate pinned value

cannot unpin value of @fixed_after_pin type

type requires stable-address storage

pinned value would escape stack storage; select escaping stable storage or reject

self-reference may only be established after pinning

whole-object drop cannot run before initialization completes

generic type T does not satisfy `where T.TriviallyRelocatable`

`when` accepts only compiler-known type predicates

raw relocation requires TriviallyRelocatable or an explicit valid move operation
```

Diagnostics should explain the concrete failed guarantee.

---

# 57. Core Invariants

1. `Construction`, `Ownership Move`, and `Physical Relocation` are distinct operations.
2. Direct construction does not require `Movable`.
3. `FixedAddress` restrictions begin when the value reaches `Live`.
4. `Copyable` is independent from `Movable`.
5. `TriviallyRelocatable => Movable`.
6. `NeedsDrop` is independent from `TriviallyRelocatable`.
7. Custom `drop` alone does not disable trivial relocation.
8. Custom move/relocate implies non-trivial relocation.
9. `FixedAddress = true` implies a live value is not movable/relocatable.
10. `TriviallyRelocatable = false` does not imply `FixedAddress`.
11. `FixedAfterPin` is structural and does not depend on flow-sensitive self-reference analysis.
12. `Pinned<T>` is a value/storage state.
13. Pinning does not imply immutability.
14. Moving a `Pinned<T>` handle must not move the underlying value.
15. Final stable storage is selected before pin establishment.
16. A pinned object cannot later be promoted by relocation.
17. `@fixed_address` values use direct construction.
18. `pin(move value)` requires an already-live movable value.
19. `pin(T(...))` may direct-construct into final pinned storage.
20. Whole-object `drop` runs only for `Live` objects.
21. Recoverable partial initialization destroys only initialized live fields.
22. Panic is abort in v1 and performs no user-visible unwind.
23. Self-address-dependent invariants are established only after pinning.
24. Generic property requirements use `where`.
25. Structural generic specialization uses `when`.
26. Type-pack structural iteration uses `for type`.
27. Type checking never executes arbitrary user code.
28. `when` evaluates only compiler-known structural predicates.
29. Type-property specialization is resolved through monomorphization, not interface dispatch.
30. TypedNative v1 GC is non-moving.
31. Trusted/raw operations do not silently revoke pin/fixed-address guarantees.
32. `StaticAddress`, `DynamicAddress`, `AddressSensitive`, `AddressIndependent`, and public `Unpin` are not part of the primary surface model.

---

# 58. Recommended Compiler Model

```text
TYPE PROPERTIES

T
├── Copyable
├── Movable
├── TriviallyRelocatable
├── FixedAddress
├── FixedAfterPin
└── NeedsDrop
```

Construction lifecycle:

```text
Uninitialized
      ↓
Initializing
      ↓
Live
      ↓
 ┌────┴────┐
 ↓         ↓
Moved    Dropped
```

Pinned lifecycle:

```text
ordinary movable T
        │
        │ pin(move T)
        ▼
    Pinned<T>
        │
        │ unpin(), if structurally permitted
        ▼
        T
```

Direct pinned construction:

```text
construction expression
        ↓
final stable destination
        ↓
Initializing
        ↓
Live + Pinned
```

Fixed-address construction:

```text
@fixed_address T
        ↓
direct construction in final stable slot
        ↓
Live
        ↓
relocation permanently forbidden
```

---

# 59. Generic Compile-Time Model

TypedNative should expose structural compile-time facilities, not general compile-time execution.

```text
where
    declares compiler-known constraints

when
    selects/refines compiler-known structural branches

for type
    expands/iterates compiler-known type packs

TypeMeta
    exposes compiler-known metadata
```

Not:

```text
general comptime interpreter
arbitrary user-code execution during type checking
runtime interface dispatch for relocation properties
```

---

# 60. Final Recommended Vocabulary

Primary public vocabulary:

```text
Copyable
Movable
TriviallyRelocatable
FixedAddress
FixedAfterPin
NeedsDrop

Pinned<T>
pin()
unpin()

@fixed_address
@fixed_after_pin

where
when
for type
```

Avoid as primary public terminology:

```text
AddressIndependent
AddressSensitive
DynamicAddress
StaticAddress
Unpin
comptime
```

---

# 61. Final Design Principle

> TypedNative should make construction, movement, relocation, and address stability explicit as separate semantic operations.

The resulting questions are direct:

```text
Can I duplicate it?
    Copyable

Can I move an already-live value?
    Movable

Can I relocate a live value as raw bytes?
    TriviallyRelocatable

Must every live instance remain at its first address?
    FixedAddress

If this value is pinned, must the pin become permanent?
    FixedAfterPin

Is this particular value currently locked to stable storage?
    Pinned<T>

Must a live value execute destruction logic?
    NeedsDrop
```

And for generics:

```text
Does a type satisfy a required property?
    where

Does implementation behavior structurally differ by a compiler-known property?
    when

Does the compiler expand a type pack?
    for type
```

This model keeps TypedNative low-level and predictable without introducing Rust-style public `Unpin`, Zig-style general `comptime`, explicit user-facing lifetime syntax for ordinary pinning, or an ambiguous broad notion of "address sensitivity".
