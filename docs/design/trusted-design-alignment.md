# TypedNative — Design Alignment: `unsafe` → `trusted`

## Status

**Revision:** 1  
**Purpose:** replace a broad Rust-style `unsafe { ... }` model with a narrower, more explicit `trusted` model aligned with TypedNative's design philosophy.

The guiding principle is:

> TypedNative does not provide an "unsafe mode". It provides narrowly scoped trusted operations where specific compiler-unprovable invariants are assumed by the programmer.

This document supersedes earlier wording such as:

```text
unsafe block
unsafe memory layer
Narrow Unsafe Memory
```

The preferred terminology is:

```text
trusted declaration
raw operation
unchecked operation
proof obligation
invariant-carrying type
trusted/raw memory boundary
```

---

# 1. Motivation

The classic:

```ts
unsafe {
    ...
}
```

model creates a broad lexical region in which many operations may rely on programmer assumptions.

That is not ideal for TypedNative.

The language already aims for:

```text
explicit intent
local reasoning
compiler guidance
narrow semantic escape hatches
```

A block-wide unsafe mode weakens that model.

Looking at a line inside:

```ts
unsafe {
    ptr += stride;
    value = *ptr;
    ...
}
```

does not make clear:

```text
which exact operation is unproven?
which invariant is assumed?
which line introduces the real risk?
what remains statically checked?
```

TypedNative should localize trust more precisely.

---

# 2. Core Design Decision

TypedNative should not have a general-purpose:

```ts
unsafe {
    ...
}
```

construct.

Instead, use three complementary mechanisms:

```text
1. trusted declarations
2. explicit raw / unchecked operations
3. types that carry validated invariants
```

Together:

```text
safe code
    default

trusted function/module
    explicit proof boundary

raw_* / *_unchecked
    exact low-level operation

invariant-carrying types
    move proof obligations out of normal code
```

---

# 3. `trusted` Declaration

A `trusted` declaration marks a function, method, or module whose implementation assumes invariants the compiler cannot fully prove.

Example:

```ts
trusted function from_raw_parts<T>(
    ptr: NonNull<T>,
    len: usize
): Slice<T> {
    return Slice.raw_from_parts(ptr, len);
}
```

Meaning:

> The implementation contains operations whose correctness depends on programmer-supplied invariants.

This is a review/audit boundary.

---

# 4. `trusted` Is Not a Type-System Disable Switch

Inside a trusted declaration, ordinary typing still applies.

The compiler still checks:

```text
types
arity
generic constraints
read/write/move rules
ownership
drop correctness
control flow
return types
layout
alignment where known
```

Only specific low-level proof obligations may be assumed.

Therefore:

```text
trusted != untyped
trusted != unchecked language mode
trusted != arbitrary UB permission
```

---

# 5. Exact Dangerous Operations Remain Explicit

Even inside a `trusted function`, low-level operations should look low-level.

Prefer:

```ts
ptr.raw_offset(index)
ptr.raw_read()
ptr.raw_write(value)
```

or:

```ts
slice.get_unchecked(index)
```

Avoid making them look like ordinary safe operations.

Bad:

```ts
trusted function get<T>(
    ptr: Ptr<T>,
    index: usize
): T {
    return ptr[index];
}
```

Preferred:

```ts
trusted function get<T>(
    ptr: NonNull<T>,
    index: usize
): T {
    return ptr
        .raw_offset(index)
        .raw_read();
}
```

This makes review local.

---

# 6. `raw_*` Operations

`raw_*` denotes low-level memory behavior.

Examples:

```text
raw_read
raw_write
raw_offset
raw_copy
raw_move
raw_slice_from_parts
raw_ptr_cast
raw_address
```

These APIs should be narrow and mechanically understandable.

Example:

```ts
let next = ptr.raw_offset(1);
let value = next.raw_read();
```

The naming communicates that ordinary safety guarantees may not be derivable automatically.

---

# 7. `*_unchecked` Operations

`unchecked` should mean something more specific than `trusted`.

It should express:

> A known runtime/static check is intentionally skipped because the caller/implementation assumes the corresponding condition.

Examples:

```ts
slice.get_unchecked(index)
```

proof obligation:

```text
index < slice.len
```

Example:

```ts
NonNull.from_ptr_unchecked(ptr)
```

proof obligation:

```text
ptr != null
```

Example:

```ts
assume_aligned(ptr, 32)
```

proof obligation:

```text
address(ptr) % 32 == 0
```

Each unchecked API should document its exact obligation.

---

# 8. Proof Obligations

Trusted operations should be specified in terms of explicit proof obligations.

Conceptual example:

```ts
trusted function get_unchecked<T>(
    read slice: Slice<T>,
    index: usize
): read T
requires index < slice.len
{
    ...
}
```

Possible obligation categories:

```text
non-null
bounds
alignment
initialized memory
valid layout
unique ownership
valid lifetime
stable address
valid foreign handle
no overlap
correct element count
correct provenance
```

The language may eventually formalize some of these as contracts.

---

# 9. `requires` as Future Contract Syntax

A future extension may allow:

```ts
requires condition
```

for trusted or normal functions.

Example:

```ts
trusted function load_unchecked<T>(
    ptr: NonNull<T>,
    index: usize,
    len: usize
): T
requires index < len
{
    ...
}
```

Potential compiler behavior:

```text
if condition is statically provable:
    allow call normally

if condition requires runtime check:
    use checked API

if condition is not provable and programmer explicitly assumes it:
    trusted boundary
```

This creates a spectrum:

```text
proven
    safe

runtime-checked
    safe checked API

assumed
    trusted
```

---

# 10. Invariant-Carrying Types

The preferred way to reduce trusted code is to encode invariants in types.

Examples:

```text
NonNull<T>
UniquePtr<T>
ValidHandle
Pinned<T>
AlignedPtr<T, N>
Initialized<T>
MappedMemory<T>
```

Instead of repeatedly assuming:

```text
ptr != null
```

convert once:

```ts
let ptr = NonNull.from_ptr(...);
```

and carry the invariant afterward.

This is a core design principle:

> Prove or assume once; represent the result as a type; reuse safely afterward.

---

# 11. Example — Raw Handle Validation

Instead of:

```ts
trusted function open(raw: RawHandle): File {
    ...
}
```

prefer a two-stage design:

```ts
trusted function assume_valid_handle(
    raw: RawHandle
): ValidHandle {
    ...
}
```

then:

```ts
function File.from_handle(
    move handle: ValidHandle
): File {
    ...
}
```

Normal code works with:

```text
ValidHandle
```

not raw assumptions.

---

# 12. Example — `RawColumn<T>`

ECS/storage internals may use a small trusted boundary:

```ts
struct RawColumn<T> {
    data: NonNull<T>;
    len: usize;
    capacity: usize;
}
```

Safe API:

```ts
extension RawColumn<T> {
    function len(read self): usize {
        return self.len;
    }

    function get(read self, index: usize): read T? {
        if (index >= self.len) {
            return null;
        }

        return self.get_unchecked(index);
    }
}
```

Trusted primitive:

```ts
trusted function get_unchecked(
    read self,
    index: usize
): read T
requires index < self.len
{
    return self.data
        .raw_offset(index)
        .raw_read();
}
```

The ordinary ECS/query code never needs `trusted`.

---

# 13. Example — Typed Allocator

Low-level allocator:

```ts
trusted function allocate_raw(
    layout: Layout
): NonNull<u8> {
    ...
}
```

Typed wrapper:

```ts
function allocate<T>(
    count: usize
): NonNull<T> {
    let layout = Layout.array<T>(count);
    let raw = allocate_raw(layout);

    return raw.cast<T>();
}
```

The trusted boundary remains near the allocator implementation.

---

# 14. Example — Alignment

Checked API:

```ts
function aligned_ptr<T, const N: usize>(
    ptr: Ptr<T>
): AlignedPtr<T, N>? {
    if (ptr.address() % N != 0) {
        return null;
    }

    return AlignedPtr.from_verified(ptr);
}
```

Trusted escape hatch:

```ts
trusted function assume_aligned<T, const N: usize>(
    ptr: Ptr<T>
): AlignedPtr<T, N> {
    ...
}
```

The trusted function makes the proof obligation explicit.

---

# 15. Call-Site Policy

TypedNative should avoid requiring a generic block at every call site.

This:

```ts
unsafe {
    foo();
}
```

is not the preferred model.

Instead, one of these should be true:

```text
A. the function is safe because its arguments already encode the invariant

B. the trusted assumption occurs at the conversion boundary

C. the call itself is explicitly marked as trusted only if the obligation cannot be represented otherwise
```

Preferred hierarchy:

```text
safe function
    best

trusted constructor/conversion
    acceptable

trusted call
    exceptional

trusted block
    not supported
```

---

# 16. Trusted Calls

Some APIs may still require call-site acknowledgment.

Possible syntax:

```ts
trusted call foreign_fn(ptr);
```

or:

```ts
trusted foreign_fn(ptr);
```

This remains an open syntax decision.

The key requirement is:

> call-site trust should identify the exact call, not open a lexical mode.

Avoid:

```ts
trusted {
    ...
}
```

for the same reason `unsafe {}` is rejected.

---

# 17. `trusted function` vs `trusted call`

Recommended responsibility split:

```text
trusted function
    implementation contains unprovable assumptions

trusted call
    caller is responsible for satisfying a documented precondition
```

Example:

```ts
trusted function slice_from_raw_parts<T>(
    ptr: NonNull<T>,
    len: usize
): Slice<T>
requires valid_range(ptr, len)
{
    ...
}
```

A future compiler may distinguish:

```text
trusted declaration obligation
caller obligation
```

more formally.

---

# 18. Trusted Modules

For very low-level subsystems, a module-level audit boundary may be useful.

Example:

```ts
trusted module memory.raw {
    ...
}
```

But module trust should not make all operations implicitly unchecked.

Inside such a module:

```text
raw_read
raw_write
unchecked
```

should still remain explicit.

The module annotation communicates:

```text
this module is part of the trusted computing base
```

not:

```text
all checks are disabled here
```

---

# 19. Trusted Computing Base

The compiler and standard library should make the TCB inspectable.

Possible compiler tooling:

```text
tn check --trusted-report

tn build --deny-trusted

tn build --trusted-budget 20

tn lint trusted
```

Possible report:

```text
trusted declarations:
    std.memory.allocate_raw
    std.memory.slice_from_raw_parts
    std.ffi.assume_valid_handle
    ecs.storage.RawColumn.get_unchecked
```

This makes low-level assumptions auditable.

---

# 20. Trusted Code Budget

Optional project policy:

```text
trusted code must remain small
```

A project may define:

```text
trusted_allowed = [
    "std.memory",
    "std.ffi",
    "engine.ecs.storage"
]
```

or deny new trusted declarations in ordinary application modules.

This is a tooling/policy feature, not a type-system rule.

---

# 21. Diagnostics

Recommended diagnostics:

```text
E4001 raw operation outside trusted boundary

E4002 unchecked operation requires trusted proof

E4003 trusted precondition not proven

E4004 invalid trusted conversion

E4005 trusted operation violates known invariant

E4006 pinned value cannot be relocated

E4007 raw pointer operation requires valid layout

E4008 overlapping raw move/copy not allowed

E4009 trusted call missing explicit acknowledgment
```

Exact code range may be adjusted to fit the global diagnostic map.

---

# 22. Relationship to `read` / `write` / `move`

`trusted` must not bypass Access semantics by default.

For example:

```ts
trusted function foo(
    read value: T
) {
    ...
}
```

must not mutate `value` through ordinary typed operations.

If raw memory is used to violate read/write rules, the programmer is assuming a stronger invariant and the operation must be explicit.

Therefore:

```text
trusted
    does not erase Access semantics
```

This remains a core rule.

---

# 23. Relationship to Ownership

`trusted` does not automatically allow:

```text
use-after-move
double-drop
double-free
```

Those remain invalid through normal typed operations.

Raw primitives may require the programmer to maintain ownership invariants explicitly, but the operation must be localized.

Example:

```ts
ptr.raw_move_to(dst)
```

must specify:

```text
source becomes dead
destination becomes live
```

in its semantics.

---

# 24. Relationship to Relocation

Relocation helpers:

```text
relocate_range<T>
```

should prefer safe compile-time properties:

```text
TriviallyRelocatable
Movable
NonMovable
```

rather than raw memory APIs.

Only low-level implementation layers should use:

```text
raw_copy
raw_move
raw_write
```

Trusted code is an implementation mechanism, not the semantic model of relocation.

---

# 25. Relationship to Pinning

Pinned values must not be physically relocated.

Even trusted code should not silently move a `Pinned<T>` through typed operations.

A raw escape hatch may exist for FFI/platform internals, but it should be exceptionally explicit.

Conceptually:

```text
Pinned<T>
    stable-address guarantee

trusted
    does not revoke that guarantee casually
```

---

# 26. Relationship to FFI

FFI is a major trusted boundary.

Example:

```ts
extern "C" function native_open(...): RawHandle;
```

The returned value may require validation:

```ts
let raw = native_open(...);

let handle = validate_handle(raw)?;
```

or, when the platform contract cannot be checked directly:

```ts
let handle = trusted assume_valid_handle(raw);
```

This isolates foreign assumptions.

---

# 27. Relationship to GC

GC internals may require trusted operations for:

```text
object header access
trace metadata traversal
conservative root scanning
raw allocation
mark bitmap access
```

This should remain inside the runtime/GC implementation.

User code should not need `trusted` merely because an object is managed.

---

# 28. Relationship to ECS

ECS internals may require trusted code for:

```text
column pointer arithmetic
stride-based element access
type-erased move/drop
chunk relocation
alignment assumptions
```

But ordinary systems remain fully safe:

```ts
function movement(
    query: Query<
        read Position,
        write Velocity
    >
) {
    for (position, velocity) of query {
        ...
    }
}
```

The trusted boundary belongs inside storage internals.

---

# 29. Relationship to SIMD

Normal SIMD APIs remain safe:

```ts
simd_load(slice, index)
simd_store(slice, index, value)
```

Checked variants perform bounds/alignment checks as required.

Possible expert APIs:

```ts
simd_load_unchecked(...)
```

or:

```ts
trusted simd_load_aligned(...)
```

must document exact obligations.

SIMD support must not require an unsafe block.

---

# 30. Capability-Based APIs

Capabilities may be introduced for selected domains.

Examples:

```text
RawMemory
ForeignMemory
MappedGpuMemory
KernelMemory
```

Then:

```ts
function raw_read<T>(
    read cap: RawMemory,
    ptr: NonNull<T>
): T
```

can restrict which subsystems may perform certain operations.

This is powerful but more verbose.

Recommendation:

```text
use capabilities selectively
do not require them for every low-level API
```

---

# 31. Why Not Make Everything Capability-Based

A universal capability system would increase:

```text
API verbosity
generic complexity
capability plumbing
library implementation burden
```

For TypedNative, the simpler baseline is:

```text
trusted declarations
+
explicit raw/unchecked operations
+
invariant-carrying types
```

Capabilities can be layered on where they provide real value.

---

# 32. Syntax Recommendation

Freeze now:

```ts
trusted function ...
```

and reserve:

```text
trusted
```

as a language keyword.

Keep open:

```text
trusted call syntax
trusted module syntax
requires contract syntax
```

Do not add:

```ts
unsafe {
}
```

Do not add:

```ts
trusted {
}
```

as broad lexical modes.

---

# 33. Recommended Core Primitives

Initial low-level set:

```text
Ptr<T>
NonNull<T>
Layout

raw_offset
raw_read
raw_write

raw_copy
raw_move

raw_slice_from_parts

assume_aligned

get_unchecked
from_ptr_unchecked
```

This set should remain small.

Every primitive must define:

```text
preconditions
postconditions
ownership effects
lifetime effects
alignment requirements
alias requirements
```

---

# 34. Trusted API Documentation Requirements

Every trusted/raw operation should document:

```text
Safety / Trust Contract

Requires:
    ...

Guarantees:
    ...

Ownership:
    ...

Aliasing:
    ...

Alignment:
    ...

Lifetime:
    ...

Source state after call:
    ...
```

Example:

```text
raw_move(dst, src, count)

Requires:
    dst/src valid for count elements
    regions do not overlap unless operation explicitly allows it
    src contains initialized T values

Guarantees:
    destination contains moved values
    source is considered uninitialized/dead

Drop:
    source must not be dropped afterward
```

---

# 35. Standard Library Policy

The standard library should expose:

```text
safe checked APIs by default
trusted/raw APIs in explicit low-level namespaces
```

Example:

```text
std.slice.get
std.slice.get_unchecked

std.memory.allocate
std.memory.raw.allocate

std.ptr.NonNull
std.ptr.raw_offset
```

Exact module names remain open.

---

# 36. Library Design Principle

Preferred API layering:

```text
high-level safe API
        ↓
checked typed primitive
        ↓
invariant-carrying type
        ↓
small trusted function
        ↓
raw primitive
```

Example:

```text
Column.get
    ↓
index check
    ↓
RawColumn.get_unchecked
    ↓
NonNull<T>
    ↓
raw_offset
    ↓
raw_read
```

---

# 37. Compiler Optimization

Trusted operations may expose useful facts to optimization.

Example:

```ts
let p = assume_aligned(ptr, 32);
```

may permit:

```text
aligned load/store
vectorization
better alias reasoning
```

But incorrect assumptions are programmer responsibility.

The optimizer must not infer more than the trusted contract states.

---

# 38. Trusted vs `@address_sensitive`

These are different concepts.

```text
@fixed_after_pin
    property of a type

trusted
    proof boundary for an operation/implementation
```

Example:

```ts
@fixed_after_pin
struct Node {
    ...
}
```

may have a:

```ts
trusted function relocate_node(...)
```

that preserves invariants through explicit back-pointer updates.

---

# 39. Trusted vs `@non_movable`

A `@non_movable` type remains non-movable through the normal type system.

Trusted code should not casually turn it into movable.

If a platform-specific primitive truly permits relocation, that should require a dedicated, narrowly specified operation rather than generic raw copying.

---

# 40. Trusted vs Reflection

Reflection metadata does not itself imply trust.

Safe reflection may expose:

```text
field names
types
offsets
read-only traversal
```

Raw reflective mutation, if ever supported, may require trusted APIs.

Keep:

```text
reflection
```

and:

```text
trusted memory access
```

as separate features.

---

# 41. Trusted vs Type Erasure

`TypeInfo` permits type-erased operations such as:

```text
move_fn
drop_fn
```

The caller should use these as safe descriptor-defined operations when possible.

Only the implementation of those functions may require trusted/raw primitives.

This keeps type erasure from becoming equivalent to raw memory access.

---

# 42. Trusted Code and Self-Hosting

A self-hosted compiler will likely require trusted code in:

```text
allocators
FFI
process handling
memory-mapped files
LLVM C API wrappers
platform abstractions
```

This makes a small trusted model important.

The compiler source should be auditable with a trusted-code report.

---

# 43. Trusted Code and Plugins

Plugin boundaries may require assumptions about:

```text
ABI
symbol signatures
version compatibility
layout
ownership
```

Prefer validated descriptors where possible.

When assumptions cannot be mechanically verified, isolate them in trusted plugin-loader code.

---

# 44. Error Handling

Trusted operations do not imply panic/abort.

A checked wrapper should still prefer recoverable errors:

```ts
function from_raw_handle(
    raw: RawHandle
): Result<ValidHandle, HandleError>
```

Use trusted assumptions only when validation is impossible or deliberately bypassed.

---

# 45. Debug Mode Support

Debug builds may optionally validate trusted assumptions.

Examples:

```text
get_unchecked
    assert index < len in debug

assume_aligned
    assert alignment in debug

raw_slice_from_parts
    validate null/size where possible
```

This does not change release semantics.

It provides a strong debugging aid.

---

# 46. Sanitizer Integration

Future tooling should support trusted-boundary diagnostics with:

```text
ASan
UBSan
Valgrind-like tooling
custom allocator checks
GC verification
bounds instrumentation
```

Trusted code should be easier, not harder, to instrument.

---

# 47. Recommended Roadmap Rename

Previous wording:

```text
Phase 40 — Narrow Unsafe Memory + Pinning
```

should become:

```text
Phase 40 — Trusted Low-Level Operations + Pinning
```

Deliverables:

```text
trusted declaration
raw operations
unchecked operations
NonNull<T>
Layout
raw memory primitives
Pin / Pinned<T>
trusted diagnostics
```

---

# 48. Phase 40 — Revised Scope

## Goal

Provide low-level capabilities without introducing a broad unsafe lexical mode.

## Deliverables

```text
trusted function declarations

raw memory operations

unchecked operations

invariant-carrying pointer/handle types

NonNull<T>

Layout

Pin / Pinned<T>

trusted-code diagnostics/reporting
```

## Explicitly out of scope

```text
unsafe { ... }

trusted { ... }

arbitrary disabling of type checking

global "unsafe mode"
```

---

# 49. Phase 40 Acceptance Tests

Examples that should compile:

```ts
trusted function get_unchecked<T>(
    read slice: Slice<T>,
    index: usize
): read T {
    return slice.ptr
        .raw_offset(index)
        .raw_read();
}
```

Safe wrapper:

```ts
function get<T>(
    read slice: Slice<T>,
    index: usize
): T? {
    if (index >= slice.len) {
        return null;
    }

    return slice.get_unchecked(index);
}
```

Invalid ordinary use:

```ts
function bad<T>(
    ptr: Ptr<T>
): T {
    return ptr.raw_read();
}
```

Diagnostic:

```text
raw_read requires a trusted boundary
```

---

# 50. Trusted Boundary Invariants

1. No broad `unsafe {}` mode exists.
2. No broad `trusted {}` mode exists.
3. `trusted` does not disable ordinary type checking.
4. `trusted` does not automatically bypass read/write/move semantics.
5. Raw operations remain syntactically explicit.
6. Unchecked operations describe a narrow omitted check.
7. Every unchecked/raw operation has documented proof obligations.
8. Invariants should be carried by types whenever practical.
9. Trust should be introduced once and propagated through safe types.
10. Normal application code should rarely contain `trusted`.
11. Low-level libraries should concentrate trusted code in small modules/functions.
12. Type erasure should prefer generated safe operations over raw memory.
13. Relocation should use `Movable`/`TriviallyRelocatable` before raw copying.
14. Pinning cannot be silently bypassed by ordinary trusted code.
15. Trusted code is part of the auditable TCB.
16. Tooling should be able to report trusted declarations.
17. Debug builds may validate assumptions where possible.
18. FFI assumptions should be localized at conversion/wrapper boundaries.
19. ECS user systems should not require trusted code.
20. SIMD user code should not require trusted code.

---

# 51. Final Model

The preferred TypedNative low-level model is:

```text
SAFE BY DEFAULT

        ↓

checked API

        ↓

invariant-carrying types
    NonNull
    ValidHandle
    Pinned
    AlignedPtr

        ↓

trusted function

        ↓

raw / unchecked operation
```

Not:

```text
unsafe {
    arbitrary low-level code
}
```

The central semantic distinction is:

```text
trusted
    programmer assumes a specific invariant

raw
    exact low-level operation

unchecked
    a specific check is omitted

type invariant
    previously proven/assumed guarantee encoded in the type
```

This keeps low-level programming possible without turning part of the language into a broad "safety off" mode.

---

# 52. Final Design Principle

> The programmer should not enter an unsafe world. The programmer should state the exact invariant the compiler cannot prove, at the narrowest possible boundary, and then return to ordinary safe code.

That principle aligns with the broader TypedNative philosophy:

```text
programmer expresses intent

compiler proves what it can

runtime checks what is practical

trusted boundaries cover only the remaining unprovable invariants
```

This provides a more precise and auditable systems-programming model than a general-purpose `unsafe {}` block while preserving the low-level control required for allocators, FFI, ECS storage, GC internals, custom containers, SIMD, and platform integration.
