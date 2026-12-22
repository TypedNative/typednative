# TypedNative Design — Phase 50

## Core Standard Library

**Status:** Draft Design — Revision 5  
**Phase:** 50  
**Scope:** standard-library layering, compiler/library boundary, prelude, foundational protocols, memory and pointer APIs, allocation layer, smart pointers, strings, dynamic collections, atomics, byte I/O and encoding protocols, portability, and cross-phase integration.

> **Revision 5 (P50-09 resolution).** Resolves the P50-09 open decision with
> the concrete `core.io`/`core.encoding` + `alloc.io`/`alloc.encoding`
> ownership, one shared protocol surface, associated error types, and dependency
> graph (§§2, 5, 32, 38). The allocation-free borrowed protocols and codecs live
> in `core`; the owning/allocating wrappers and adapters live in `alloc`; `std`
> providers consume them. Associated errors use the interface-type-parameter
> spelling (`Reader<E>`) because frozen Phase 24/27 keep associated types out of
> scope; the associated-type spelling is residual P50-09-R1. No OPEN decision
> remains. Revision 4 (P50-07), Revision 3 (P50-08), and Revision 2 (P50-06)
> remain otherwise unchanged.

> **Revision 4 (P50-07 resolution).** Resolves the P50-07 open decision with
> concrete declarations and rules: the `Allocator`/`ThreadSafeAllocator`/
> `DefaultAllocator` and `Layout`/`AllocError` surface, the runtime-carried
> allocator capability and its provenance invariants, the OOM
> fallible/infallible boundary, and the `Rc`/`Arc` copy/mutable-access/thread
> rules (§§14–17, 19, 21–24, 28). `Layout`'s shape is Phase 40 §3; its
> aggregate is the frozen Phase-41 deferral **not implemented in Phase 40**
> (`phase-40-trusted-low-level-pinning.md` banner), supplied by `alloc.allocator`.
> Residual sub-points are P50-07-R1…R6. Revision 3
> (P50-08 resolution) and Revision 2 (P50-06 resolution) remain otherwise
> unchanged.

---

# 1. Objective

Phase 50 defines the foundational standard-library architecture of TypedNative.

The guiding principle is:

> The compiler provides mechanisms; the standard library builds policies.

Whenever functionality can be expressed normally in TypedNative without losing semantic power, correctness, or required compiler knowledge, it should live in the library rather than become compiler magic.

The standard library is layered as:

```text
language/compiler primitives
        ↓
core
        ↓
alloc
        ↓
std
```

Dependencies flow downward only.

---

# 2. Library layers

## 2.1 `core`

`core` is portable and must not require:

```text
heap allocation
libc
operating-system APIs
filesystem
networking
host process APIs
host threads
hidden runtime initialization
```

Typical contents:

```text
Result<T,E>
Range<T>
Ordering
Equatable
Comparable
Iterator<T>

Ptr<T>
NonNull<T>

Deref
DerefWrite
AsPtr

memory helpers
slice helpers
numeric helpers
atomics
fundamental metadata helpers

byte-I/O protocols (core.io): Reader<E>, Writer<E>, ReadAt<E>, WriteAt<E>,
  Flush<E>, ByteLimit, IoError, allocation-free completion algorithms
encoding protocols (core.encoding): DecodeCodec<E,D>, EncodeCodec<E,D>,
  DecodeStep/EncodeStep/status, domain markers, DecodeError/EncodeError
```

Compiler intrinsics may be used only where the operation cannot be expressed as ordinary TypedNative code.

## 2.2 `alloc`

`alloc` contains abstractions that require dynamic allocation or allocator participation:

```text
Allocator
ThreadSafeAllocator
DefaultAllocator
Layout
AllocError

UniquePtr<T>

Rc<T>
Weak<T>

Arc<T>
ArcWeak<T>

Array<T>
String
StringSlice

Map<K,V>
Set<T>

alloc.io: IoBuffer, IoBufferMut, IoWriteRegion, owned-buffer completion,
  BufReader<R>, BufWriter<W>, read_to_end/read_all, copy_to
alloc.encoding: Decoder<R,C>, Encoder<W,C>, built-in codec adapters,
  fluent .decode/.encode extensions
```

(`Deque<T>` and the other collections are deferred, §27; the `alloc.collections`
module path is unchanged.)

`alloc` may depend on `core`, but not on `std`.

## 2.3 `std`

`std` is the hosted/platform layer:

```text
filesystem
environment
process
time
thread
synchronization
networking
platform integration
```

`std` may depend on both `core` and `alloc`. The byte-I/O and codec protocols
are **not** a `std` module: `core.io`/`core.encoding` own the allocation-free
protocols and `alloc.io`/`alloc.encoding` the owning wrappers (§38). `std`
supplies the OS-backed providers (`std.fs`/`std.process`/`std.env`/`std.os`)
and may re-export the protocol modules as a convenience without changing
ownership.

---

# 3. Dependency invariant

Normative dependency graph:

```text
compiler primitives
       ↓
core
       ↓
alloc
       ↓
std
```

Forbidden:

```text
core → alloc
core → std
alloc → std
```

This keeps `core` suitable for freestanding, embedded, kernel, custom-runtime, restricted, and WASM-like environments.

---

# 4. Compiler versus library responsibility

Likely compiler-known mechanisms include:

```text
primitive scalar types
Ptr<T>
Slice<T> representation
Array<T,N> representation
dynamic Array<T> representation where language semantics require it
T?
none
read/write/move
Size/Align metadata primitives
required low-level intrinsics
```

Library-defined functionality should include where possible:

```text
Result<T,E>
Range<T>
comparison protocols
iterator adapters
hashing
smart pointers
collections
string algorithms
slice algorithms
numeric helpers
```

A library type should not become compiler-special merely because it is common.

---

# 5. Prelude

TypedNative has a deliberately small, **fixed** prelude: declarations implicitly
visible in every module, independent of imports.

**Prelude-active (implicitly visible in every module):**

```text
Result<T,E>     core.result
Ordering        core.cmp
Iterator<T>     core.iter
```

plus the single documented Phase 48 prelude exemption: the required
`Result.map_error<E2>` generic extension, which is active in every module and
adds no user-visible lookup tier or implicit conversion (Phase 48 §5.6/§5.12).

`Result` is recognized through the Phase 46 `@extraction_target`/
`@must_handle` mechanisms, not by the spelling `Result`. Primitive types are
**not** imported through the prelude (`T?`/`none` and the scalar types are
compiler-known).

**Always-importable but not prelude-active** — nameable only after an explicit
import of the owning module:

```text
core.cmp     Equatable, Comparable
core.hash    Hashable, Hasher, DefaultHasher
core.range   Range<T>, RangeInclusive<T>, RangeFrom<T>, RangeTo<T>,
             RangeToInclusive<T>, RangeFull
core.ptr     Ptr<T>, NonNull<T>
core.ops     Deref<T>, DerefWrite<T>, AsPtr<T>
core.mem     size_of, align_of, swap, replace
core.atomic  Atomic<T>, AtomicOrdering
core.io      Reader<E>, Writer<E>, ReadAt<E>, WriteAt<E>, Flush<E>,
             ByteLimit, IoError, completion algorithms, default vectored ops
core.encoding DecodeCodec<E,D>, EncodeCodec<E,D>, steps/status, Bytes/Utf8Text,
             DecodeError, EncodeError
alloc.*      Allocator, ThreadSafeAllocator, DefaultAllocator, Layout,
             AllocError, UniquePtr<T>, Rc<T>, Weak<T>, Arc<T>, ArcWeak<T>,
             Array<T>, String, StringSlice, Map<K,V>, Set<T>,
             alloc.io (owned-buffer/IoBuffer surface), alloc.encoding
             (Decoder/Encoder, codec adapters)
std.*        fs, env, process, time, sync, thread, net
```

The prelude must not implicitly inject large APIs such as `Map`, `Set`,
filesystem, formatting, networking, large algorithm packages, or optional
extension packs. Importing a module makes its exported declarations nameable;
it does **not** activate extensions (Phase 48 §5.6). Implicit activation of a
non-prelude member or an extension pack is **E5004**.

---

# 6. `Result<T,E>`

`Result<T,E>` is library-defined rather than compiler-special.

Conceptually:

```tn
export enum Result<T, E> {
    @extraction_target
    Ok(T),

    @must_handle
    Err(E),
}
```

This reuses Phase 46.

Example:

```tn
function parse(input: StringSlice)
    -> Result<Value, ParseError>
```

```tn
if (let value = parse(input)) {
    use(value)
} else {
    handle_error()
}
```

The compiler knows the mechanisms:

```text
@extraction_target
@must_handle
```

not `Result` by name.

Native optional remains:

```text
T?
none
```

and is not redefined as a library enum.

---

# 7. Comparison foundations

```tn
export enum Ordering {
    Less,
    Equal,
    Greater,
}

export interface Equatable {
    function equals(
        read self,
        read other: Self
    ) -> bool
}

export interface Comparable {
    function compare(
        read self,
        read other: Self
    ) -> Ordering
}
```

**Operator integration (resolved).** TypedNative v1 defines **no operator
overloading**. `Equatable` and `Comparable` are ordinary interfaces dispatched
by Phase 24 method lookup, not by `==`/`!=`/`<`/…; those operators keep their
built-in meaning on primitive types. Operator dispatch backed by these
protocols is a Phase 24 open decision and is **deferred** (recorded as
P50-06-R2). No operator spelling is reserved or assumed.

**Hashing (P50-08, resolved).** `Hashable` must not choose one global hash
algorithm: a value contributes to an external `Hasher`. The exact declarations
(placed in `core.hash`, always-importable, not prelude-active):

```tn
export interface Hashable extends Equatable {
    function hash(read self, write hasher: Hasher) -> void
}

export interface Hasher {
    function write_bool(write self, value: bool) -> void
    function write_i8(write self, value: i8) -> void
    function write_i16(write self, value: i16) -> void
    function write_i32(write self, value: i32) -> void
    function write_i64(write self, value: i64) -> void
    function write_isize(write self, value: isize) -> void
    function write_u8(write self, value: u8) -> void
    function write_u16(write self, value: u16) -> void
    function write_u32(write self, value: u32) -> void
    function write_u64(write self, value: u64) -> void
    function write_usize(write self, value: usize) -> void
    function write_f32(write self, value: f32) -> void
    function write_f64(write self, value: f64) -> void
    function write_bytes(write self, bytes: Slice<u8>) -> void
    function finish(read self) -> u64
}

export struct DefaultHasher {
    // implementation-private accumulator
}

DefaultHasher implements Hasher {
    // write_* update the accumulator; finish returns the hash value
}

// v1 construction:
DefaultHasher.new() -> DefaultHasher
```

Invariants: `a.equals(b) ⇒ hash(a) == hash(b)` (so `Hashable` requires
`Equatable` via `extends`; `implements Hashable` supplies the flattened `equals`
and satisfies `T: Equatable`; a missing method is E2501/E2508); hashing performs
no allocation in `core`; `Hasher` is object-safe and used as a value, while
`Hashable`/`Equatable` are static-bounds-only (a `Self`-typed `equals` parameter,
Phase 27 §5.2). The concrete `DefaultHasher` is deterministic and seedless in
v1; the algorithm is implementation-defined and hash values are not a stable
ABI. v1 implements `Equatable`/`Hashable` for the primitive scalar kinds
(`bool`, `char`, `i8..i64`, `u8..u64`, `isize`/`usize`, `f32`/`f64`), `String`,
`StringSlice`, and `Array<T,N>`/`Slice<T>` when `T: Hashable`; user types conform
explicitly (derived/blanket conformance deferred). Primitive `f32`/`f64`
`equals` is IEEE equality, so the standard hashing canonicalizes `-0.0` to
`0.0` (both hash equally) and `NaN` hashes deterministically but is unequal to
itself (not a usable map key). P50-08-R1…R9 record the residuals (seed policy,
custom hashers, scalar `StringSlice` iteration, `panic` lowering, interior
mutability, formatting protocol, superinterface-conformance clarification,
I1-skeleton reconciliation, derived conformance).

---

# 8. Range family

`Range` is a core library family (`core.range`); the construction syntax is
compiler sugar.

```tn
export struct Range<T>            { start: T, end: T }
export struct RangeInclusive<T>   { start: T, end: T }
export struct RangeFrom<T>        { start: T }
export struct RangeTo<T>          { end: T }
export struct RangeToInclusive<T> { end: T }
export struct RangeFull           { }
```

Construction sugar (all open forms are implemented by the parser; Phase 1 §3.3
enumerates five forms — `a..b`, `a..=b`, `..b`, `a..`, `..` — and omits the
leading-inclusive `..=end`, which the parser accepts and the `docs/design/README.md`
"open-ended ranges" row records as adopted):

```text
start..end    -> Range<T>            { start, end }
start..=end   -> RangeInclusive<T>   { start, end }
start..       -> RangeFrom<T>        { start }
..end         -> RangeTo<T>          { end }
..=end        -> RangeToInclusive<T> { end }
..            -> RangeFull           { }
```

Principle:

```text
syntax sugar → compiler
range behavior → library
```

Endpoint and overflow semantics:

- The sugar performs **no arithmetic**: endpoints are ordinary values built by
  ordinary construction, so endpoint evaluation overflow (if any) is the
  enclosing arithmetic's behavior, never a range-library concern.
- `Range<T>` and `RangeInclusive<T>` are fully bounded and iterable for integer
  `T` through the built-in `for` lowering (Phase 13/24). `Range<T>` is empty
  when `start >= end`. `RangeInclusive<T>` terminates through an explicit
  **exhaustion state** and never computes `end + 1`, so an endpoint at the
  element type's maximum is reachable without overflow. `RangeFrom<T>` is
  iterable and terminates at the domain maximum (yields `none`).
- `RangeTo<T>`, `RangeToInclusive<T>`, and `RangeFull` are **bound
  descriptors** (index/slice bounds); they are not iterable on their own, and a
  `for` over one is a violation of the iteration protocol (Phase 24
  E2401/MVP boundary), never an implicit start.
- A successor step that would leave the element type's domain yields `none`,
  never a silent wraparound.
- Non-integer range iteration requires a successor/step contract and is
  **deferred** (P50-06-R4).

The current compiler builtin `TyKind::Range(inner, inclusive)` is a bootstrap
representation; migrating `Range`/`RangeInclusive` onto these library structs
is an implementation concern of increment I2 (P50-10 freedom).

---

# 9. Iterator

Candidate fundamental protocol:

```tn
export interface Iterator<T> {
    function next(
        write self
    ) -> T?
}
```

This composes naturally with Phase 46:

```tn
while (let value = iterator.next()) {
    process(value)
}
```

Iterator adapters such as:

```text
map
filter
fold
enumerate
take
skip
```

are strong candidates for named generic extension packs from Phase 48.

Example activation:

```tn
import core.iter.IteratorMethods
```

when those adapters are not part of the fundamental protocol.

---

# 10. `core.mem`

Candidate ordinary helpers:

```text
size_of<T>()
align_of<T>()
swap()
replace()
```

Lifecycle-sensitive helpers such as:

```text
forget
raw_copy
raw_move
uninitialized access
```

must integrate with the existing `trusted` model and may not bypass:

```text
NeedsDrop
FixedAddress
initialization state
move state
```

Phase 50 preserves:

```text
semantic copy ≠ raw byte copy
```

---

# 11. `core.ptr`

Foundational pointer types:

```text
Ptr<T>
NonNull<T>
```

Candidate ordinary operations:

```text
is_null
cast<U>
address inspection
comparison where valid
```

Raw read/write, unchecked pointer access, and raw-to-safe construction remain `trusted` where Phase 40 requires it.

`Ptr<T>` is a raw address carrier. It implies none of:

```text
ownership
non-nullness
valid lifetime
alignment
initialized pointee
exclusive access
thread safety
```

`NonNull<T>` adds only the non-null invariant. It still does not imply ownership.

---

# 12. Smart pointers are not `Ptr<T>` subtypes

The following types must not derive from or subtype `Ptr<T>`:

```text
UniquePtr<T>
Rc<T>
Arc<T>
```

They may contain pointer-like fields internally, but:

> implemented using a pointer does not mean is a raw pointer.

This avoids accidentally inheriting operations such as pointer arithmetic or unchecked address manipulation into ownership wrappers.

Smart pointers use:

```text
composition
+
protocols
```

rather than pointer inheritance.

---

# 13. Dereference protocols

The semantic contract is: **each implementer determines exactly one deref
target**.

Normative v1 spelling (expressible under frozen Phase 24, where associated
types are out of scope), using an interface type parameter:

```tn
export interface Deref<T> {
    function deref(
        read self
    ) -> read T
}

export interface DerefWrite<T> extends Deref<T> {
    function deref_write(
        write self
    ) -> write T
}

export interface AsPtr<T> {
    function as_ptr(
        read self
    ) -> Ptr<T>
}
```

- **Target uniqueness (Phase 50 rule):** at most **one** `Deref<T>`
  implementation per receiver type across all `T`. A second target is a
  conflicting implementation, so target inference is unique and the protocol
  behaves like an associated type without requiring one.
- `Deref` gives read access to the target; `DerefWrite` gives write access.
- `AsPtr<T>` is a **separate raw-address exposure protocol**:
  `UniquePtr<T>`/`Rc<T>`/`Arc<T>` may expose `as_ptr() -> Ptr<T>` through it.
  There is no subtype conversion.
- No dereference operator is defined: `Deref` does not make `Ptr<T>` safe
  implicitly and does not bypass the `trusted` boundary (Phase 40 retains
  raw-pointer authority).

**Associated-type alternative (P50-06-R1).** The preferred long-term spelling
is the associated-type form (`type Target`, `deref(read self) -> read Target`).
It requires a Phase 24 revision, because associated types are currently out of
scope there; adopting it later is a pure spelling change with identical method
semantics and does not alter target uniqueness.

---

# 14. `UniquePtr<T>`

Phase 50 adopts:

```text
UniquePtr<T>
```

as the name of the unique-owning indirect pointer abstraction, replacing `Box<T>`.

Semantic meaning:

```text
indirect value
+
unique ownership
+
allocator-backed storage
+
destruction responsibility
```

It belongs to `alloc`.

Conceptual representation:

```tn
struct UniquePtr<T> {
    ptr: NonNull<T>,
    alloc: Allocator,   // non-owning capability; representation is implementation freedom (§23)
}
```

The actual representation remains allocator-model-dependent; the non-owning
allocator capability is carried by the value (§23). Exact constructors (P50-07):

```tn
UniquePtr<T>.new(value: move T) -> UniquePtr<T>                              // default; aborts on OOM
UniquePtr<T>.try_new(value: move T) -> Result<UniquePtr<T>, AllocError>
UniquePtr<T>.with_allocator(a: Allocator, value: move T) -> UniquePtr<T>     // aborts on OOM
UniquePtr<T>.try_with_allocator(a: Allocator, value: move T) -> Result<UniquePtr<T>, AllocError>
UniquePtr<T>.allocator(read self) -> read Allocator
```

Properties:

```text
Movable
NeedsDrop
TriviallyRelocatable
not Copyable        (implicit copy of an owner is a move; duplication is explicit)
```

`UniquePtr<T>` supports:

```text
read UniquePtr<T>  → read T
write UniquePtr<T> → write T
```

through `Deref<T>`/`DerefWrite<T>`, and `AsPtr<T>` for raw exposure. On drop it
runs `T`'s drop glue once (Phase 37) then deallocates through the stored
capability with `Layout.of<T>()`.

---

# 15. `Rc<T>`

`Rc<T>` is a local/non-atomic shared-ownership handle.

Conceptually:

```tn
struct Rc<T> {
    ptr: NonNull<RcStorage<T>>,
}
```

with library-private storage similar to:

```tn
struct RcStorage<T> {
    strong: usize,
    weak: usize,
    value: T,
}
```

`Rc<T>` provides read dereference only.

It must not automatically provide mutable dereference because multiple strong
owners may alias the same `T`.

Mutation requires an explicit uniqueness mechanism (P50-07): `Rc<T>.get_mut(write
self) -> write T?` yields `some(write T)` **iff** `strong == 1 && weak == 0`, else
`none`. `Rc<T>` is `Movable`/`NeedsDrop`/`TriviallyRelocatable` and **not
`Copyable`**; duplication is explicit `Rc<T>.clone(read self)` (strong += 1).
Interior-mutability cells remain a v1 non-goal (P50-08-R5). The count updates
(`clone`/`downgrade`/`get_mut`/drop) are library `trusted` raw accesses; there is
no user-visible interior mutability, and `Rc`/`Weak` are never
thread-transferable/shareable (§19).

---

# 16. `Weak<T>`

`Weak<T>` is the non-owning counted companion of `Rc<T>` (P50-08).

It does not keep `T` alive through a strong count.

`Rc<T>::downgrade(read self) -> Weak<T>` and
`Weak<T>::upgrade(read self) -> Rc<T>?` are the counted-companion surface; a
failed upgrade is `none` (a defined negative result, not an error). `Weak<T>` is
not `Copyable`; duplication is explicit `Weak<T>::clone(read self) -> Weak<T>`
(weak += 1). An upgrade succeeds (`some`) only while `strong > 0`; once the strong
count reaches 0 and `T` is dropped, it always yields `none`.

`Arc<T>` uses a distinct companion, `ArcWeak<T>` (§17): the two handle families
have different counts (plain vs `Atomic`) and are not interchangeable.

---

# 17. `Arc<T>`

`Arc<T>` is the atomic shared-ownership handle.

Conceptually:

```tn
struct Arc<T> {
    ptr: NonNull<ArcStorage<T>>,
}
```

with storage similar to:

```tn
struct ArcStorage<T> {
    strong: Atomic<usize>,
    weak: Atomic<usize>,
    value: T,
}
```

`Arc<T>` belongs to `alloc`, not `std`.

It requires allocation and atomic support, but not necessarily host OS threads.

Its weak companion is (P50-08):

```text
ArcWeak<T>
```

with `Arc<T>::downgrade(read self) -> ArcWeak<T>` and
`ArcWeak<T>::upgrade(read self) -> Arc<T>?` (a failed upgrade is `none`).
`Rc<T>` uses `Weak<T>` instead; the two companions are distinct types.

P50-07 rules. `Arc<T>`/`ArcWeak<T>` are `Movable`/`NeedsDrop`/
`TriviallyRelocatable` and **not `Copyable`**; duplication is explicit
`Arc<T>::clone(read self)` / `ArcWeak<T>::clone(read self)` (atomic increments).
`Arc<T>` implements `Deref<T>` (read) and `AsPtr<T>`, not `DerefWrite<T>`; mutation
is `Arc<T>.get_mut(write self) -> write T?`, yielding `some(write T)` only when
`strong == 1 && weak == 0` (atomically observed), else `none`. Construction
requires a `ThreadSafeAllocator` capability (§22): `Arc<T>::new`/
`try_new`/`with_allocator`/`try_with_allocator`. The counts are `Atomic<usize>`;
a target lacking the required atomic width/operation is **E4714** (Phase 47).
Thread conditions (normative): `ThreadTransferable(Arc<T>)` and
`ThreadShareable(Arc<T>)` hold **iff** `T` is both `ThreadTransferable` and
`ThreadShareable`; the same holds for `ArcWeak<T>`. Because the raw-pointer
representation understates this contract, a **positive** thread-property
assertion is needed (P50-07-R3); `Rc`/`Weak` are never thread-transferable/
shareable.

---

# 18. Atomics

Fundamental atomics belong to `core`:

```text
Atomic<T>
AtomicOrdering
```

Their availability is target-dependent.

This allows:

```text
alloc.Arc<T>
```

without requiring `std`.

If the target lacks a required atomic width or operation, the compiler/library should diagnose capability absence rather than silently lowering to an unrelated synchronization mechanism.

---

# 19. Thread properties of `Arc<T>`

`Arc<T>` integrates with:

```text
ThreadTransferable
ThreadShareable
```

The conditions are fixed by P50-07 (§17): `Arc<T>`/`ArcWeak<T>` are transferable
and shareable **iff** `T` is both `ThreadTransferable` and `ThreadShareable`;
`Rc<T>`/`Weak<T>` are neither, unconditionally (`UniquePtr<T>` follows `T`). The
preferred design is structural/library-driven rather than compiler special-casing
`Arc` by name. However, the structural derivation reads a raw-pointer field as
transferable-but-not-shareable, which understates `Arc`'s contract, so a
library-declared **positive** thread-property assertion is required
(**P50-07-R3**); the conditions above are normative regardless. An `Arc<T>` used
where its condition does not hold is a Phase 47 rejection (**E4702**/**E4703**).

---

# 20. Smart pointers should be ordinary library abstractions

The target design is that all of:

```text
UniquePtr<T>
Rc<T>
Arc<T>
user-defined smart pointer
```

can gain pointer-like ergonomics through ordinary mechanisms:

```text
interfaces
Deref
DerefWrite
AsPtr
NeedsDrop
move semantics
generic code
```

The compiler should not require special knowledge of these type names.

---

# 21. Copy semantics for `Rc` and `Arc`

Resolved by P50-07. `Copyable` means "another logically valid instance can be
created through the language's copy semantics" (`address-pinning-relocation.md`
§7); resource owners such as file handles are normally not copyable. Therefore:

```text
Rc<T>
Arc<T>
Weak<T>
ArcWeak<T>
UniquePtr<T>
```

are **not `Copyable`** — `Rc`/`Weak`/`Arc`/`ArcWeak`/`UniquePtr` are
`NeedsDrop`/`Movable`/`TriviallyRelocatable` (their count updates or destruction
are not a trivial byte copy). A language assignment of an owning handle is a
**move**, never an implicit copy. Duplication of a refcounted handle is explicit:

```tn
let other = value.clone()
```

(`Rc<T>.clone`/`Arc<T>.clone`/`Weak<T>.clone`/`ArcWeak<T>.clone`, §15–§17).
`Rc`/`Arc` never re-implement operator-based or implicit copying. A frozen
Phase 36/37 `Copyable` derivation that reports these pointer-only handles as
`Copyable` must be overridden/refined (P50-07-R4); the language's move semantics
already refuse an implicit copy of a `NeedsDrop` value, so observable behavior is
unaffected in the meantime. If `Copyable` is later allowed to represent
non-trivial semantic copy, this decision must be revisited.

---

# 22. Allocation layer

Dynamic ownership requires:

```text
Allocator
Layout
AllocError
```

Exact declarations (P50-07). `Layout` is the raw-memory size/alignment descriptor
whose **shape is fixed by Phase 40 §3** (`trusted-design-alignment.md` §13); its
**aggregate is a frozen Phase-41 deferral and is not implemented in Phase 40**
(`phase-40-trusted-low-level-pinning.md` banner), so `alloc.allocator` supplies it
and Phase 41 consumes it. `Allocator`/`ThreadSafeAllocator` are object-safe
interfaces used as dynamic capability values; `reallocate` is a default method
(Phase 24):

```tn
export struct Layout { size: usize, align: usize }    // shape fixed by Phase 40 §3;
                                                      // aggregate is a Phase-41 deferral

Layout.of<T>() -> Layout
Layout.new(size: usize, align: usize) -> Result<Layout, AllocError>
Layout.array<T>(count: usize) -> Result<Layout, AllocError>

export enum AllocError {
    OutOfMemory,     // a valid request could not be satisfied
    SizeOverflow,    // a computed layout exceeds the addressable object size
    InvalidLayout,   // align == 0, or align not a power of two
}

export interface Allocator {
    function allocate(write self, layout: Layout) -> Result<NonNull<u8>, AllocError>
    function deallocate(write self, ptr: NonNull<u8>, layout: Layout) -> void
    function reallocate(write self, ptr: NonNull<u8>, old: Layout, new: Layout)
        -> Result<NonNull<u8>, AllocError>          // default method
}

export interface ThreadSafeAllocator extends Allocator { }   // concurrent allocate/deallocate

export struct DefaultAllocator { }                          // target default; zero-sized
DefaultAllocator implements ThreadSafeAllocator { /* target/runtime-supplied */ }
```

Design goals realized: ergonomic default allocation (`DefaultAllocator`),
custom/arena support (`with_allocator`), freestanding support, no libc
requirement, correct deallocation through the originating allocator (the
capability is stored; §23). TypedNative avoids both extremes: there is no single
mandatory hidden global allocator (explicit capabilities coexist and are never
re-routed through a global), and the allocator is not repeated in every method
(it is a construction-time capability carried by the value):

```tn
let values = Array<i32>.new()                  // DefaultAllocator; aborts on OOM
let values = Array<i32>.with_allocator(arena)  // explicit capability; aborts on OOM
let values = Array<i32>.try_with_capacity(n)   // Result<_, AllocError>
```

**OOM policy.** Allocation is fallible by default: `Allocator::allocate` and the
`try_*` owning operations return `Result<_, AllocError>` (`OutOfMemory`/
`SizeOverflow` recoverable; `InvalidLayout` a programmer error). The infallible
owning operations (`new`, `with_capacity`, `push`, …) treat allocation failure as
fatal and take the `panic`/abort path (§28). A failed multi-element construction
drops constructed elements and deallocates through the originating capability,
leaving no partial value.

---

# 23. Allocator identity

An owning allocation must retain enough information to deallocate correctly.

**Resolved strategy (P50-07):** the allocator capability is **stored in the
owning value** (Design candidate 1), carrying the capability it was created with.
A concrete `A: Allocator` is erased to a non-owning capability handle; the
representation (an inline erased handle, or provenance encoded in a library-private
allocation header) is implementation freedom, subject to: it must not require
libc/OS, must not impose managed/GC-traced storage on `alloc`/`core` values
(P50-07-R1), and must preserve provenance. Alternative strategies remain
permitted only if the observable rules below hold.

Why runtime-carried identity rather than a type parameter: frozen Phase 22
monomorphization is **type-only** with no default type parameters
(`phase-22-generics-monomorphized.md`), so a type-parameterized allocator
(`UniquePtr<T, A>`) would change the declared single-parameter shapes and require
a Phase 22 revision; runtime capability storage keeps `UniquePtr<T>`/`Rc<T>`/
`Arc<T>`/`Array<T>`/`String` as declared.

Provenance invariants (normative):

```text
the stored capability is exactly the handle passed to deallocate
the exact Layout used at allocate is passed to deallocate
the library never deallocates through a capability it did not store
a manual mismatch (capability or Layout) is a trusted contract violation
  (Phase 40), not a recoverable AllocError
re-binding an allocation to another allocator requires allocate + relocate + deallocate
zero-size layouts are valid (non-null aligned dangling pointer; deallocate is a no-op)
```

Provenance truth table:

| Allocation | Through | Owner stores | Deallocated through | Outcome |
|---|---|---|---|---|
| `new`/`try_new` | `DefaultAllocator` | `DefaultAllocator` | `DefaultAllocator`, exact layout | correct |
| `with_allocator(a)`/`try_with_allocator(a)` | `a` | `a` | `a`, exact layout | correct |
| manual deallocate, matching `(ptr, layout)` | `a` | — | `a` | correct |
| manual deallocate, different capability | `a` | — | `b ≠ a` | trusted contract violation |
| manual deallocate, wrong `Layout` | `a` | — | `a`, wrong layout | trusted contract violation |
| double deallocate | `a` | — | `a` twice | Phase 37/40 double-free |

The capability is **non-owning**: it borrows the allocator object, which must
outlive every allocation made through it (a library lifetime contract;
P50-07-R5). This affects `UniquePtr<T>`, `Array<T>`, `String`, `Rc<T>`, `Arc<T>`,
and the collections, and is unchanged by representation choice.

---

# 24. `Array<T>`, `Array<T,N>`, and `Slice<T>`

Phase 47 distinction remains:

```text
Array<T>
    dynamic owning sequence

Array<T,N>
    fixed owning sequence

Slice<T>
    dynamic non-owning view
```

Dynamic `Array<T>` belongs to `alloc`.

`Array<T,N>` is fundamentally non-allocating and can participate in core-level algorithms.

`Slice<T>` belongs to the foundational/core layer.

Candidate dynamic-array operations:

```text
len
capacity
is_empty
push
pop
reserve
resize
clear
get
slice
iter
```

v1 dynamic-array surface (P50-07): `len`, `capacity`, `is_empty`, `push`, `pop`,
`reserve`, `resize`, `clear`, `get`, `slice`, `iter`, with `try_push`/
`try_reserve`/`try_resize` returning `Result<_, AllocError>` and the unsuffixed
forms aborting on OOM (§22/§28). `Array<T>` stores its construction capability
(`new` → `DefaultAllocator`; `with_allocator(a)` → `a`). Growth allocates a new
block through that capability, relocates elements with Phase 37 move/relocate
glue (never a raw byte copy of a non-trivially-relocatable `T`), and deallocates
the old block through the same capability; `Allocator::reallocate` (byte-preserving)
is used only for trivially-relocatable byte storage (`Array<u8>`, the `String`
buffer). The concrete representation/identity is reconciled with Phase 54
(P54-11/C3).

---

# 25. `Slice<T>`

Most slice behavior should be library code.

Candidate operations:

```text
len
is_empty
first
last
get
subslice
contains
starts_with
ends_with
iter
```

Fundamental slice methods should not require activation of optional extension packs merely to perform ordinary access.

---

# 26. `String`

Recommended model:

```text
String
    owning UTF-8 string
```

Because it owns dynamic storage, `String` belongs to `alloc`.

A non-owning validated UTF-8 view is distinct from:

```text
Slice<u8>
```

Name (P50-08):

```text
StringSlice
```

`StringSlice` is the canonical name; `StringView` is **not** a second type and
no alias is defined. Invariants: the view references initialized bytes that form
valid UTF-8; it owns nothing and has no drop obligation (an ordinary borrow);
`len` is the byte length and the v1 access surface is byte-oriented (`is_empty`,
`as_bytes`, byte-bounded `get`/`slice`); Unicode-scalar iteration/indexing is
deferred (P50-08-R3). Conversion:

```text
Slice<u8> → StringSlice
```

must validate UTF-8 unless a `trusted` operation explicitly establishes an
external guarantee; an invalid byte sequence must not silently become a valid
string. The validation entry point is
`StringSlice.from_utf8(bytes: Slice<u8>) -> Result<StringSlice, Utf8Error>`,
where `Utf8Error` is the `alloc.string` validation error (first invalid byte
offset; exact fields implementation-defined). `Utf8Error` is distinct from the
`core.encoding.DecodeError`/`core.io.IoError` domains (§38); a caller composes
domains explicitly with `Result.map_error`. `StringSlice → String` allocates.

---

# 27. Initial collection scope

Strong initial allocation types:

```text
UniquePtr<T>
Rc<T>
Weak<T>
Arc<T>
ArcWeak<T>
Array<T>
String
StringSlice
```

v1 collections (P50-08):

```text
Map<K,V>    requires K: Hashable (⇒ Equatable)
Set<T>      requires T: Hashable (⇒ Equatable)
```

`Map`/`Set` use the concrete `DefaultHasher` (§7) by default; custom hashers are
deferred (P50-08-R2). Iteration is deterministic for a fixed insertion sequence
and hasher. The allocator is **not** a per-method parameter (P50-07 §22):
`new`/`with_capacity` bind `DefaultAllocator`; `with_allocator(a)`/
`try_with_allocator(a)` and `try_new`/`try_with_capacity` follow the §22
fallible/infallible split. Access-mode return forms are `read` borrows from the
container bound to the receiver's access.

Explicitly deferred collections (not silently undefined): `Deque<T>`, ordered
`BTreeMap`/`BTreeSet`, `LinkedList`, `BinaryHeap`, and `StringBuilder`/
`ByteBuffer`. They may be added later without changing the v1 names above.

---

# 28. Errors and panic

Recoverable failures use:

```text
Result<T,E>
```

Program invariant failure uses a separate panic/abort mechanism. `panic` is a
non-returning **abort** (P50-08): it unwinds nothing and runs no destructors on
the failing path (Design corpus `design-adjust.md` §22, `panic → abort`; the
no-unwind MVP). Phase 50 does not introduce exception-based unwinding and adds
no exception type, no `std` panic-handler API, and no library `panic` protocol.
An invalid UTF-8 view or a failed weak upgrade is a `Result`/`none`, never a
panic. The concrete abort entry point/lowering is runtime/Phase 08 work
(P50-08-R4).

**Formatting (P50-08).** v1 formatting is the already-frozen template
interpolation and `print` surface (Phase 07 §4.8 / Phase 08 §5.10), with E0313
(owner Phase 03) rejecting a value without a textual form. Phase 50 adds no
`Display`/`Debug`/`ToString` protocol and no `core.fmt`/`alloc.fmt` module in
v1; a library formatting protocol is deferred (P50-08-R6) and must be a Phase 48
named extension pack, never prelude-injected.

Allocation failure policy (P50-07, resolved). Allocation is fallible by default:

```text
fallible allocation returns Result<..., AllocError>   (try_* and Allocator::allocate)
fallible and infallible APIs coexist                  (try_push vs push)
the infallible form terminates (panic/abort) on OOM
a failed multi-element construction cleans up (drop + deallocate), no partial value
```

`OutOfMemory`/`SizeOverflow` are recoverable through `try_*`; `InvalidLayout` is a
programmer error returned by the `Layout` constructors and aborts on an infallible
path. Deallocating through the wrong capability or `Layout` is a `trusted`
contract violation (Phase 40), never an `AllocError`.

---

# 29. No hidden standard-library initialization

Importing:

```text
core
alloc
std modules
```

must not itself execute arbitrary hidden runtime initialization.

This preserves Phase 45.

Platform/runtime bootstrap must remain explicit in the runtime/build model.

---

# 30. No mandatory libc dependency

`core` must not implicitly require:

```text
malloc/free
libc
POSIX
Windows API
host filesystem
environment variables
host threads
network stack
```

Likewise, `alloc` must not inherently mean libc allocation.

Custom allocators and freestanding allocators are first-class use cases.

---

# 31. No mandatory `no_std` source mode

A program that only depends on `core` should naturally remain independent of `alloc` and `std`.

TypedNative should not require a Rust-style source annotation merely to disable dependencies that were never used.

A future build/runtime profile may distinguish:

```text
freestanding
hosted
```

without changing ordinary source semantics.

---

# 32. Proposed module organization

```text
core
├── cmp
│   ├── Ordering
│   ├── Equatable
│   └── Comparable
│
├── hash
│   ├── Hashable
│   ├── Hasher
│   └── DefaultHasher
│
├── result
│   └── Result<T,E>
│
├── iter
│   ├── Iterator<T>
│   └── optional extension packs
│
├── range
│   ├── Range<T>
│   ├── RangeInclusive<T>
│   ├── RangeFrom<T>
│   ├── RangeTo<T>
│   ├── RangeToInclusive<T>
│   └── RangeFull
│
├── mem
│   ├── size_of
│   ├── align_of
│   ├── swap
│   └── replace
│
├── ptr
│   ├── Ptr<T>
│   ├── NonNull<T>
│   └── pointer helpers
│
├── ops
│   ├── Deref<T>
│   ├── DerefWrite<T>
│   └── AsPtr<T>
│
├── slice
│   └── Slice<T> helpers
│
├── atomic
│   ├── Atomic<T>
│   └── AtomicOrdering
│
├── numeric
│   └── primitive numeric helpers
│
├── io
│   ├── Reader<E>, Writer<E>, ReadAt<E>, WriteAt<E>, Flush<E>
│   ├── ByteLimit, IoError
│   ├── read_exact, write_all, read_at_exact, write_at_all, copy_into
│   └── default vectored methods
│
├── encoding
│   ├── DecodeCodec<E,D>, EncodeCodec<E,D>
│   ├── DecodeStep/EncodeStep, DecodeStatus/EncodeStatus
│   ├── Bytes, Utf8Text
│   └── DecodeError, EncodeError
│
└── metadata
    └── supported reflection helpers
```

> **Note (Phase 50 rev 3).** The reflection module is `core.metadata`, not
> `core.meta`: `meta` is a lexer keyword and cannot be a module segment.

```text
alloc
├── allocator
│   ├── Allocator
│   ├── ThreadSafeAllocator
│   ├── DefaultAllocator
│   ├── Layout          (shape Phase 40 §3; Phase-41 aggregate deferral, supplied here)
│   └── AllocError
│
├── unique
│   └── UniquePtr<T>
│
├── rc
│   ├── Rc<T>
│   └── Weak<T>
│
├── arc
│   ├── Arc<T>
│   └── ArcWeak<T>
│
├── array
│   └── Array<T>
│
├── string
│   ├── String
│   └── StringSlice
│
├── collections
│   ├── Map<K,V>       (v1; Deque and the other collections deferred)
│   └── Set<T>         (v1)
│
├── io
│   ├── IoBuffer, IoBufferMut, IoWriteRegion
│   ├── ReadBuffer<B>, WriteBuffer<B>, Read/WriteBufferError<E,B>
│   ├── owned-buffer completion (read_buf/write_buf/read_at_buf/write_at_buf)
│   ├── BufReader<R>, BufWriter<W>, read_to_end
│   └── copy_to
│
└── encoding
    ├── Decoder<R,C>, Encoder<W,C>
    ├── built-in codec adapters
    └── fluent .decode(.codec) / .encode(.codec) extensions
```

Future hosted layer:

```text
std
├── fs
├── env
├── process
├── time
├── sync
├── thread
└── net
```

`std.io` is not a protocol-owner module: the byte-I/O protocols are
`core.io`/`alloc.io` and the codec protocols are `core.encoding`/`alloc.encoding`
(§38); `std` provides the OS-backed providers and may re-export the protocol
modules as a convenience.

---

# 33. Cross-phase alignment

## Phase 24

Interfaces, receivers, method lookup, UFCS, and generic bounds provide the protocol machinery for:

```text
Iterator
Deref
DerefWrite
AsPtr
Equatable
Comparable
Hashable
Hasher
Allocator
ThreadSafeAllocator
Reader / Writer / ReadAt / WriteAt / Flush
DecodeCodec / EncodeCodec
```

## Phase 27

Object safety (Phase 27 §5.2) governs which protocols may be values:

```text
Hasher                  object-safe; usable as write hasher: Hasher
Allocator / ThreadSafeAllocator
                        object-safe; usable as a stored capability handle
Hashable / Equatable    not object-safe (Self-typed equals parameter);
                        static generic bounds only (E2506 at value formation)
```

The stored allocator capability must not impose GC-traced storage on `alloc`/`core`
values (P50-07-R1).

## Phase 07 / Phase 08

v1 formatting is the already-frozen template-interpolation and `print` surface
(Phase 07 §4.8 / Phase 08 §5.10; E0313 owner Phase 03). Phase 50 adds no second
formatting mechanism; `panic` aborts without unwinding (`design-adjust.md` §22).

## Phase 37

Lifecycle/drop/relocation semantics apply normally to:

```text
UniquePtr
Rc
Weak
Arc
String
Array
```

No smart pointer bypasses ordinary lifecycle tracking. Copy semantics are resolved
(P50-07, §21): owning handles are `Movable`/`NeedsDrop`/`TriviallyRelocatable` and
not `Copyable`; refcounted duplication is explicit `clone`; `strong == 0` drops `T`
once and `weak == 0` frees the control block. The `Copyable` property override is
P50-07-R4.

## Phase 40

Raw pointer and trusted-memory operations align with:

```text
Ptr<T>
NonNull<T>
trusted raw-to-safe conversions
```

Phase 50 introduces no parallel unsafe mechanism.

## Phase 45

Standard-library imports do not execute module initialization.

Allocator/runtime setup must not be hidden in import side effects.

## Phase 46

`Result<T,E>` uses:

```text
@extraction_target
@must_handle
```

Iterator composes with:

```text
T?
while (let ...)
```

## Phase 47

Phase 50 preserves:

```text
Array<T>
Array<T,N>
Slice<T>
```

and supplies allocation/library behavior around them.

## Phase 47 (async/parallel)

`Arc<T>`/`ArcWeak<T>` consume the derived `ThreadTransferable`/
`ThreadShareable` properties (§§17, 19): transferable/shareable iff `T` is both;
`Rc`/`Weak` are never thread-safe; `Arc` requires a `ThreadSafeAllocator`. A
positive thread-property assertion mechanism is recorded as P50-07-R3; uses that
violate the conditions are Phase 47 rejections (E4702/E4703). Atomics come from
`core.atomic`; a target lacking the required width/operation is E4714.

## Phase 48

Optional library behavior may use named generic extensions.

Prelude must not silently bypass explicit extension activation.

## Phase 49

Smart pointers, `String`, dynamic arrays, and other rich library abstractions do not acquire implicit C ABI representations.

Raw FFI continues to use explicit ABI-compatible boundary types.

## Phase 51

Phase 51 supplies OS-backed providers over the `core.io`/`alloc.io` and
`core.encoding`/`alloc.encoding` surface and must not fork the protocols inside
`std.fs`/`std.process` (§38). Authority, resource-bound providers, the I/O
lifecycle/cancellation model, effects, confinement, and the `FsError`/
`ProcessError` domains are Phase 51's; the protocol placement and the associated
error mechanism are Phase 50's (P50-09). Error-domain composition uses
`Result.map_error` only.

---

# 34. Required tests

## Core

```text
Result extraction
Iterator + while(let)
prelude active/not-active boundary (Result/Ordering/Iterator vs Equatable/Comparable/Deref/Range)
Result.map_error prelude exemption (no import, no lookup tier)
range family construction (all Phase 01 forms)
empty range (start >= end)
inclusive-max termination (no end + 1 overflow)
bound-descriptor not iterable
comparison protocols
Equatable/Comparable method dispatch (incl. ambiguity rejection)
Hashable/Hasher/DefaultHasher in core.hash (import required, not prelude)
equals => hash agreement; Hashable extends Equatable conformance
Hasher object safety; Hashable/Equatable E2506 as dynamic values
Deref resolution
Deref target uniqueness (one target per receiver)
DerefWrite resolution
AsPtr conversion
NonNull invariant enforcement
slice helpers
atomics on supported targets
core-only freestanding build
```

## Allocation (P50-07)

```text
Allocator/ThreadSafeAllocator object safety
Layout.new / Layout.array validation (InvalidLayout / SizeOverflow)
allocate/deallocate provenance (same capability, exact Layout)
zero-size allocation
try_* vs infallible split (Err(AllocError) vs abort)
mismatched-capability/Layout deallocation => trusted contract violation
DefaultAllocator vs with_allocator provenance
partial-construction cleanup (no leak, no partial value)
```

## `UniquePtr`

```text
construction
move
drop exactly once
mutable dereference
raw pointer exposure
custom allocator correctness + deallocation through the originating capability
no implicit Ptr subtype conversion
not Copyable
```

## `Rc`

```text
strong clone
drop decrement
weak count
downgrade / upgrade success/failure (none)
read dereference
no automatic mutable dereference
is_unique / get_mut (some iff strong == 1 && weak == 0)
explicit clone, not a language copy
never thread-transferable/shareable
```

## `Arc`

```text
atomic clone
atomic drop
ArcWeak behavior (downgrade / upgrade)
is_unique / get_mut
ThreadSafeAllocator bound
thread-property conditions (T: ThreadTransferable + ThreadShareable)
thread-property validation (E4702/E4703)
target atomic capability diagnostics (E4714)
```

## Collections

```text
Map/Set Hashable bound enforcement
insert/lookup/remove/clear
deterministic iteration; DefaultHasher seedless determinism
Deque and the other deferred collections are unknown names in v1
```

## Hash

```text
Hashable extends Equatable conformance (E2501/E2508)
equals => hash agreement (incl. -0.0 == 0.0, NaN != NaN)
Hasher sink; DefaultHasher implements Hasher + DefaultHasher.new()
Hasher object safety vs Hashable/Equatable E2506
hash through a T: Hashable bound is not E4810
v1 implementer set (primitives/String/StringSlice/Array<T,N>/Slice<T>)
```

## Strings

```text
UTF-8 construction
invalid UTF-8 rejection (Result<StringSlice, Utf8Error>)
trusted validated construction
StringSlice borrow lifetime
String <-> StringSlice conversions
StringView is an unknown name
```

## I/O and encoding (P50-09)

```text
core.io allocation-freedom (no alloc/std reference)
Reader<E>/Writer<E>/ReadAt<E>/WriteAt<E> object safety + dynamic use for a concrete E
short read/write; nonempty read returns 0 == EOF (no spurious zero-progress)
read_exact/write_all/read_at_exact/write_at_all UnexpectedEof/WriteZero/OffsetOverflow with Source(E)
alloc.io owned-buffer handoff (read_buf without zero-fill; commit(written) exact)
ByteLimit .Limited exhaustion distinct from AllocError
core.encoding incremental codec step/status/domain (split sequence, incomplete final, NeedOutput)
alloc.encoding Decoder/Encoder drive the loop
core.io/core.encoding/alloc.io/alloc.encoding layer edges (E5001/E5002)
std.fs implements the shared protocols, does not fork them
```

## Layering

```text
core does not link allocator
alloc does not require std
std may depend on alloc/core
core has no hidden libc dependency
```

---

# 35. Strong freeze candidates

1. Standard library is layered as `core → alloc → std`.
2. `core` requires neither heap nor OS services nor libc.
3. `alloc` depends on `core` but not on `std`.
4. `std` is the hosted/platform layer.
5. Expressible behavior belongs in libraries rather than compiler special cases.
6. Prelude remains intentionally small.
7. Prelude does not implicitly activate arbitrary extension packs.
8. `Result<T,E>` is library-defined through Phase 46 mechanisms.
9. Native optional remains `T?`.
10. `Iterator<T>` uses `next(write self) -> T?`.
11. `Ptr<T>` and `NonNull<T>` belong to `core`.
12. Fundamental atomics belong to `core`.
13. Smart pointers do not derive from `Ptr<T>`.
14. Smart pointers use composition plus pointer-like protocols.
15. `Deref`, `DerefWrite`, and `AsPtr` are the preferred protocol direction.
16. The unique-owning smart pointer is named `UniquePtr<T>`.
17. `UniquePtr<T>` belongs to `alloc`.
18. `Rc<T>` and `Weak<T>` belong to `alloc`.
19. `Arc<T>` and `ArcWeak<T>` belong to `alloc`.
20. `Arc<T>` may depend on core atomics without depending on `std`.
21. Smart pointers should not require compiler hardcoding by type name.
22. Dynamic `Array<T>` belongs to `alloc`.
23. `Slice<T>` remains non-owning/foundational.
24. `String` is an owning UTF-8 abstraction in `alloc`.
25. Raw byte slices and validated string views remain distinct.
26. Standard-library imports perform no hidden runtime initialization.
27. The validated string view is named `StringSlice`; `StringView` is not defined.
28. v1 collections are `Map<K,V>`/`Set<T>`; `Deque<T>` and other collections are deferred.
29. `Hashable` requires `Equatable`; a value hashes through an external `Hasher`; hashing allocates nothing in `core`.
30. `panic` aborts without unwinding; v1 formatting is the frozen interpolation/`print` surface.
31. An owning allocation carries the allocator capability it was created with and deallocates exactly through it; `Layout`'s shape is Phase 40 §3, and its aggregate is the frozen Phase-41 deferral supplied by `alloc.allocator` (not implemented in Phase 40).
32. Allocation is fallible by default (`try_*`/`Allocator::allocate` → `Result<_, AllocError>`); the infallible form aborts on failure; a failed multi-element construction cleans up with no partial value.
33. `UniquePtr`/`Rc`/`Weak`/`Arc`/`ArcWeak` are `Movable`/`NeedsDrop` and not `Copyable`; refcounted duplication is explicit `clone`, and mutation is uniqueness-gated `get_mut`.
34. `Rc`/`Weak` are never thread-safe; `Arc`/`ArcWeak` are transferable/shareable iff `T` is both `ThreadTransferable` and `ThreadShareable`, and `Arc` requires a `ThreadSafeAllocator`.
35. The byte-I/O protocols (`Reader`/`Writer`/`ReadAt`/`WriteAt`/`Flush`) and codec protocols (`DecodeCodec`/`EncodeCodec`) are one shared allocation-free surface in `core.io`/`core.encoding`; `alloc.io`/`alloc.encoding` own the allocating wrappers; `std` providers consume, never fork, them.
36. `IoBuffer`/`IoBufferMut`/`IoWriteRegion` and owned-buffer completion belong to `alloc.io`, not `core`, because `commit(written)` reaches an `alloc`-owned backing buffer.
37. An implementer's I/O/codec error domain is an interface type parameter (the Phase 24-compatible spelling of an associated error); canonical `IoError`/`DecodeError`/`EncodeError` enums serve providers without a richer domain; domains compose only through `Result`/`Result.map_error`.
38. `Slice<T>` in an I/O surface always means initialized values; uninitialized spare capacity is the opaque `IoWriteRegion`, never a fake `write Slice<u8>`.

---

# 36. Open decisions

**Resolved by Revision 2 (P50-06):**

```text
exact prelude contents            -> fixed set in §5
associated-type syntax for Deref  -> v1 generic-parameter spelling in §13;
                                     associated-type spelling recorded as
                                     P50-06-R1 (needs a Phase 24 revision)
operator integration with
  Equatable/Comparable            -> no operator overloading in v1 (§7);
                                     deferred as P50-06-R2
Range family (exclusive/
  inclusive/unbounded) and sugar  -> full family + sugar in §8
```

**Resolved by Revision 3 (P50-08):**

```text
StringSlice versus StringView      -> StringSlice (§26); StringView not defined
Weak<T> versus ArcWeak<T>          -> Weak<T> (Rc) + ArcWeak<T> (Arc) (§§16–17)
Map/Set/Deque initial scope        -> Map/Set ship (§27); Deque and the other
                                      collections explicitly deferred
Hashable/Hasher exact protocol     -> declarations + DefaultHasher in §7
                                      (closes P50-06-R3)
interior mutability model          -> v1 non-goal (§28; P50-08-R5)
formatting interfaces              -> frozen interpolation/print surface (§28;
                                      P50-08-R6)
panic/abort runtime behavior       -> panic aborts, no unwinding (§28);
                                      lowering is P50-08-R4
```

**Resolved by Revision 4 (P50-07):**

```text
final Copyable semantics for Rc/Arc  -> not Copyable; explicit clone (§21);
                                        property override is P50-07-R4
Allocator interface shape            -> Allocator/ThreadSafeAllocator/DefaultAllocator
                                        + Layout/AllocError (§22)
default allocator capability model   -> named DefaultAllocator policy, target/runtime-
                                        supplied, overridable; provider is P50-07-R2 (§22)
allocator identity storage strategy  -> capability stored in the owning value,
                                        runtime-carried; representation freedom (§23);
                                        non-traced handle is P50-07-R1
OOM/fallible-allocation policy       -> fallible try_* + infallible abort split (§22/§28)
Rc uniqueness-based mutable access   -> Rc/Arc.get_mut(write self) -> write T?,
                                        some iff strong == 1 && weak == 0 (§§15–17)
Arc thread properties                -> transferable/shareable iff T is both;
                                        positive assertion is P50-07-R3 (§19)
```

**Resolved by Revision 5 (P50-09):**

```text
core.io / core.encoding ownership        -> core owns the allocation-free
                                            borrowed protocols + codec engines;
                                            alloc owns the owning wrappers (§§2, 38)
IoBuffer/IoBufferMut/IoWriteRegion       -> alloc.io (commit reaches an alloc
                                            backing buffer; §38)
associated error types                   -> interface type parameter
                                            (Reader<E>, DecodeCodec<E,D>);
                                            canonical IoError/DecodeError/
                                            EncodeError; associated-type
                                            spelling is P50-09-R1 (§38)
dependency graph                         -> core.io/core.encoding → core;
                                            alloc.io/alloc.encoding → core/alloc;
                                            std providers consume (§38)
```

**Still open:** none. P50-09 was the last OPEN decision; the residual sub-points
(P50-06-R1…R5, P50-07-R1…R6, P50-08-R1…R9, P50-09-R1…R6) are implementation/
spelling follow-ups, not open decisions.

---

# 37. Final design position

Phase 50 makes the standard library a normal user of TypedNative's own language mechanisms.

The compiler provides:

```text
type system
ownership/access modes
lifecycle tracking
interfaces
generics
extensions
optional values
raw pointers
atomics/intrinsics
```

The library constructs:

```text
Result
Iterator
Range
comparison protocols
UniquePtr
Rc
Arc
Array
String
collections
```

The pointer/ownership family is intentionally semantic:

```text
Ptr<T>
    raw address

NonNull<T>
    raw non-null address

UniquePtr<T>
    unique owning indirection

Rc<T>
    local shared ownership

Weak<T>
    local non-owning counted handle

Arc<T>
    atomic shared ownership

Allocator
    target/custom allocation capability (object-safe interface value)

DefaultAllocator
    the target default capability (policy, not a mandatory hidden global)
```

Each owning allocation carries its originating `Allocator` capability and
deallocates exactly through it; `Layout`'s shape is Phase 40 §3 (its aggregate is a
Phase-41 deferral supplied by `alloc.allocator`). These types may have similar
physical representations without having any subtype relation.

The central invariant is:

> Representation similarity does not imply semantic equivalence, and common library abstractions should not become privileged compiler magic.

---

# 38. `core.io`/`core.encoding` and `alloc.io`/`alloc.encoding` (P50-09, resolved)

Phase 51 proposes byte I/O and encoding modules and consumes this layer graph.
Revision 5 fixes their ownership, one shared protocol surface, associated error
types, and dependency graph (the normative detail is in the Phase 50
specification §6.3).

## 38.1 Ownership

| Module | Layer | Owns |
|---|---|---|
| `core.io` | core (allocation-free) | `Reader<E>`, `Writer<E>`, `ReadAt<E>`, `WriteAt<E>`, `Flush<E>`; `ByteLimit`; `IoError`; the allocation-free completion algorithms `read_exact`/`write_all`/`read_at_exact`/`write_at_all`/`copy_into`; default vectored methods; `ReadExactError<E>`/`WriteAllError<E>`/`ReadAtExactError<E>`/`WriteAtAllError<E>` |
| `core.encoding` | core (allocation-free) | `DecodeCodec<E,D>`, `EncodeCodec<E,D>`; `DecodeStep`/`EncodeStep`, `DecodeStatus`/`EncodeStatus`; domain markers `Bytes`/`Utf8Text`; `DecodeError`/`EncodeError`; the allocation-free codec engines |
| `alloc.io` | alloc | `IoBuffer`, `IoBufferMut`, `IoWriteRegion`; `ReadBuffer<B>`/`WriteBuffer<B>`/`ReadBufferError<E,B>`/`WriteBufferError<E,B>`; the owned-buffer completion pack; `BufReader<R>`/`BufWriter<W>`; `read_to_end`/`read_all`; `copy_to` |
| `alloc.encoding` | alloc | `Decoder<R,C>`/`Encoder<W,C>`; built-in codec adapters; fluent `.decode(.codec)`/`.encode(.codec)` extensions |

`core.io` references only `Slice<u8>`, `usize`, `bool`, and one another.
`IoBuffer`/`IoBufferMut`/`IoWriteRegion` and owned-buffer completion belong to
`alloc.io`: `IoWriteRegion::commit(written)` advances the initialized length of
an `alloc`-owned backing buffer (`Array<u8>`/`String`), so the machinery that
reaches that buffer cannot be `core`. Phase 51 §2's placement of those types
under `core.io` is superseded; the interface semantics are unchanged. The
owned-buffer methods are a named generic extension pack (static-only) over the
`core.io` protocols, so the borrowed protocols stay object-safe and dynamically
usable.

## 38.2 Shared protocols and error types

```tn
// core.io
export enum ByteLimit { Limited(u64), Unlimited }

export interface Reader<E> {
    function read(write self, buffer: write Slice<u8>) -> Result<usize, E>
    function read_vectored(write self, buffers: write Slice<Slice<u8>>) -> Result<usize, E>
}
export interface Writer<E> {
    function write(write self, data: read Slice<u8>) -> Result<usize, E>
    function write_vectored(write self, buffers: read Slice<Slice<u8>>) -> Result<usize, E>
}
export interface Flush<E> { function flush(write self) -> Result<void, E> }
export interface ReadAt<E> {
    function read_at(read self, offset: u64, buffer: write Slice<u8>) -> Result<usize, E>
}
export interface WriteAt<E> {
    function write_at(read self, offset: u64, data: read Slice<u8>) -> Result<usize, E>
}

export enum IoError { Interrupted, Unsupported, Other }

export enum ReadExactError<E>   { UnexpectedEof, Source(E) }
export enum WriteAllError<E>    { WriteZero, Source(E) }
export enum ReadAtExactError<E> { UnexpectedEof, OffsetOverflow, Source(E) }
export enum WriteAtAllError<E>  { WriteZero, OffsetOverflow, Source(E) }

// core.encoding
export struct Bytes { }      // domain marker: arbitrary bytes
export struct Utf8Text { }   // domain marker: validated UTF-8 text
export interface DecodeCodec<E, D> {   // D = output domain (Bytes | Utf8Text)
    function decode(write self, input: read Slice<u8>, output: write Slice<u8>, final: bool)
        -> Result<DecodeStep, E>
}
export interface EncodeCodec<E, D> {   // D = input domain (Bytes | Utf8Text)
    function encode(write self, input: read Slice<u8>, output: write Slice<u8>, final: bool)
        -> Result<EncodeStep, E>
}
export struct DecodeStep { consumed: usize, produced: usize, status: DecodeStatus }
export struct EncodeStep { consumed: usize, produced: usize, status: EncodeStatus }
export enum DecodeStatus { Continue, NeedInput, NeedOutput, Finished }
export enum EncodeStatus { Continue, NeedInput, NeedOutput, Finished }
export enum DecodeError { InvalidInput, IncompleteInput, OutputTooSmall, Unsupported }
export enum EncodeError { InvalidInput, OutputTooSmall, Unsupported }
```

- The codec domain `D` is a static marker type parameter (`Bytes`/`Utf8Text`),
  the declared output domain of a `DecodeCodec` and the input domain of an
  `EncodeCodec`; a `Utf8Text` decoder must never successfully expose malformed
  UTF-8, while a `Bytes` codec may emit/accept arbitrary bytes. `D` is fixed by
  the implementation clause and consumed by the `alloc.encoding` adapters
  (text surface `read_line`/`read_all -> String` vs byte surface).

- The **associated error domain** is the interface type parameter
  (`Reader<E>`, `DecodeCodec<E,D>`), not an associated `type Error`, because
  frozen Phase 24/27 keep associated types out of scope; this mirrors the
  `Deref<T>` spelling (P50-06-R1). The associated-type spelling is residual
  **P50-09-R1**.
- Every fallible operation returns the frozen library `Result<T,E>`; the error
  enums are the `Err` payload, never separately `@must_handle`. Composition is
  explicit `Result.map_error` only (no implicit conversion, exception hierarchy,
  or structural union).
- `alloc.io`'s allocating helpers compose the reader domain with `AllocError`
  and the byte limit; illustratively (non-normative — shape is P50-09-R2),
  `ReadToEndError<E> { LimitExceeded, Alloc(AllocError),
  Source(E) }`. `alloc.string`'s `Utf8Error` is distinct from
  `core.encoding.DecodeError`; `std.fs`'s `FsError` and `std.process`'s
  `ProcessError` are Phase 51 domains, composed explicitly.

## 38.3 Dependency graph

```text
core.io          core.encoding
   ↓                  ↓
alloc.io         alloc.encoding
   ↓                  ↓
std.fs / std.process / std.env / std.os   (OS-backed providers)
```

`core.io`/`core.encoding` depend only on `core`; `core.encoding` need not depend
on `core.io` (codecs operate on borrowed slices). `alloc.io` depends on
`core.io`/`core`/`alloc.allocator`; `alloc.encoding` depends on
`core.encoding`/`core.io`/`alloc.io`/`alloc`. `std` providers depend on the
protocol modules and `alloc` and must not fork the protocols. Forbidden
(50-R1/E5001): `core.io → alloc`/`std`, `core.encoding → alloc`/`std`,
`alloc.io → std`, `alloc.encoding → std`; a `core` unit requiring heap/OS/libc
is E5002; unavailable `std` I/O modules are E5005. The `core.io`/`alloc.io`
protocols are always available, and an optional unsupported operation reports
`IoError.Unsupported`, never a hidden `core` dependency.

## 38.4 Residual sub-points

P50-09-R1 (associated-type spelling; needs a Phase 24 decision), P50-09-R2
(`Decoder`/`Encoder`/`read_line`/`read_all`/`copy_to` signatures and codec
finalization typestate; Phase 51 51C / P51-11), P50-09-R3 (fluent
`.decode`/`.encode` spelling and codec inventory; Phase 51 §17.4), P50-09-R4
(concrete `IoBuffer` implementations and the `trusted` `IoWriteRegion`
lowering/`commit`; Phase 40/50 I5), P50-09-R5 (`ByteLimit` width and
extended codec error variants), and P50-09-R6 (Phase 51 Plan `P51-11`/`P51-18`
and Design §2 consumer-side revision). These are implementation/spelling
follow-ups, not open decisions.
