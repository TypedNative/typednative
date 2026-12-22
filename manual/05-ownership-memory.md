# Ownership and memory

[Manual](index.md) · [Previous: Expressions and control flow](04-expressions-control.md) · [Next: Generics and compile time](06-generics-meta.md)

This chapter answers four separate questions: whether a use copies or consumes,
which accesses may coexist, when cleanup runs, and how storage is selected.
Read the model first, then use the access and storage tables independently.
A writable loan does not transfer ownership; heap allocation does not by itself
require garbage collection.

Use `read` to inspect, `write` to mutate in place, and `move` to accept ownership.
For collection types, keep the dynamic owner `[T]` separate from its non-owning
`Slice<T>` view. Both are currently move-only, but only the owner has drop glue.

**Source authorities:** [Moves](../docs/plans/phase-09-whole-local-move.md) · [Access analysis](../docs/plans/phase-12-access-analysis.md) · [Storage selection](../docs/plans/phase-15-storage-analysis.md) · [Owned destruction](../docs/plans/phase-16-owned-heap.md) · [Managed and no-GC modes](../docs/plans/phase-20-managed-strict-memory.md) · [Partial moves](../docs/plans/phase-28-partial-consuming-moves.md) · [Owned arrays and borrowed views](../docs/plans/phase-54-fixed-arrays-const-generics.md). The [phase index](../docs/plans/README.md)
records implementation status and precedence; frozen phase rules take priority
over this explanatory reference.

**Examples:** fenced snippets illustrate the surrounding rule and may omit
imports, declarations or an enclosing function. They are not all standalone
programs or execution claims. The complete [ownership example](examples/ownership.tn)
is validated separately from these fragments.

**On this page:** [5.1 The model](#51-the-model) · [5.2 Copy and move](#52-copy-and-move) ·
[5.3 Access intents](#53-access-intents-read-write-move) · [5.4 Drop](#54-drop-and-its-order) ·
[5.5 Partial moves](#55-partial-moves) · [5.6 Where values live](#56-where-values-live) ·
[5.7 Managed storage and the GC](#57-managed-storage-and-the-gc) · [5.8 Regions](#58-regions) ·
[5.9 Diagnostics](#59-diagnostic-map)

---

## 5.1 The model

There is no `&T`/`&mut T` surface or lifetime-annotation syntax. Ownership and
borrowing are expressed through values and access intents instead. An owning
non-`Copyable` value has one cleanup obligation; moving transfers that obligation.
Copyable handles, including classes and `string`, can share backing state, so
"one owner" must not be read as "every object has exactly one reference".

Storage analysis is a separate decision. A local handle can occupy the stack
while the buffer or object it denotes occupies owned or traced heap storage.
The compiler uses lifetime and escape proofs to select a supported placement;
not every non-escaping value is guaranteed to avoid allocation.

The program below contrasts independent struct copies with transfer of a
resource-owning value:

```tn
import core.ops;

struct Noisy { id: i32, }
Noisy implements ops.Drop {
    function drop(read self): void { print(` drop${self.id}`); }
}
struct Counter { n: i32, }
function peek(read c: Counter): i32 { return c.n; }
function bump(write c: Counter): void { c.n = c.n + 1; }
function consume(move n: Noisy): void { print(`consume${n.id}`); }

function main(): void {
    let a = Counter(1);
    let b = a;                     // independent struct copy
    bump(write b);
    print(peek(a)); print(peek(b)); print(" ");
    let c = Counter(10);
    bump(write c); bump(write c);
    print(peek(c)); print(" ");
    {
        let first = Noisy(1);
        let second = Noisy(2);
        consume(first);             // first drops inside consume
        print(" end");
    }                              // second drops before the newline
    println("");
}
```

The intended line is `12 12 consume1 drop1 end drop2`, followed by a newline.
The nested scope makes the second owner's cleanup visible before line termination.
See the complete [ownership example](examples/ownership.tn).

---

## 5.2 Copy and move

Whether a use **copies** or **moves** depends on the type's `Copyable` predicate
([`02-types.md`](02-types.md) §2.16): a `Copyable` value is duplicated bit for bit
and both copies stay usable; anything else is *moved* and the source is dead.

| Type | Copyable? | A by-value use |
|---|---|---|
| integers, floats, `bool`, `char`, `Ptr` | yes | copies |
| `struct` whose fields are all copyable, with no destructor or address restriction | yes | copies |
| `string` | yes | copies the immutable handle; `clone()` is explicit buffer duplication |
| `[T]`, library `Array<T>`, `String`, a struct with `Drop` | no | **moves** the owner |
| `Slice<T>` | no in the current implementation | **moves** the non-owning view; its source loan remains active |
| class handle | yes | **copies** the handle: `let b = a;` leaves `a` usable and `b.v = 5` is visible through `a` - the object is shared, the collector owns it (the class reference model) |
| interface value, closure | no | **moves**: `let b = a;` leaves `a` dead (`E0801`); `let read b = a;` borrows |

A by-value use is a binding, an argument to a `move` parameter, a
`return`, or a field store. A later use of a moved value is **`E0801`**; a move on
only one path, or inside a loop, makes the value *possibly moved*, **`E0803`**:

```tn
function take(move xs: [i32]): void { print(xs.len()); }
function main(): void {
    let xs: [i32] = [1, 2];
    take(xs);           // ownership goes to take; its parameter cleans up
    print(xs.len());    // rejected: E0801, xs has been moved
}
```

The same rule applies across control-flow edges. If one branch consumes `xs`,
a later use without reinitialization can be rejected as possibly moved (`E0803`).
A loop that consumes an owner must establish a fresh value before the next
iteration; an ordinary copyable `string` is not an example of this error.

Re-assigning a moved local makes it live again, with each value dropped once.

A value you do not want can be dropped on purpose with `let _ = f();`: the expression is
evaluated and nothing is bound (the value lives to the end of the scope, like any `let`). An
expression statement whose value is a `Result` is the warning `W0302`, because an ignored
error is almost always a bug.

---

## 5.3 Access intents: `read`, `write`, `move`

Every parameter, receiver and `for` variable has an **access intent** (full syntax in
[`03-declarations.md`](03-declarations.md) §3.15).

| Intent | The callee may | The caller afterwards |
|---|---|---|
| `read` | inspect without consuming or gaining write permission; an escaping loan requires a proven valid source lifetime | still owns it |
| *(no word)* | the parameter **borrows** (a `read` access): the caller keeps the value and may use it again; a `Copyable` argument is copied. Consumption of an owner is declared on the parameter (`move xs: [i32]`). Inside, it is a `read` binding (`E0305` on assignment) | still owns it |
| `write` | read and change it in place | still owns it, sees the change |
| `move` | own the received value, including its cleanup | a non-copyable argument is moved; a copyable argument can remain usable |

`write` on a scalar mutates the caller's variable; it is a loan, not a copy:

```tn
function bump(write x: i32): void { x = x + 1; }
function main(): void { let n = 1; bump(write n); print(n); } // 2
```

The `write` at the call site is the **access mark**. It changes nothing about the
call - the parameter's declared access decides what happens - it just says so. Writing
`bump(n)` still compiles and still changes `n`, but it is the lint `W1101`, because an
unmarked argument normally reads and a reader expects the call not to change it.
A mark on a parameter that does not write is `E1004`. Receivers are never marked: the
access comes from the method declaration (`xs.push(3)`).

The following rules keep loans valid:

| Rule | Diagnostic |
|---|---|
| A `read` binding cannot be reassigned (a parameter, `let read`, a `for` variable, a pattern binding). Copy it into a `let` first | `E0305` |
| A `let read` / `for read` binding cannot be lent as a `write` argument or receiver (`bump(write r)`, `r.push(1)`), nor a field of it | `E1001` |
| The same place cannot be lent as `write` and `read` (or `write` twice) in one call | `E1101` — "copy one argument into a local before the call and pass the copy" |
| A `read` view cannot be written through (an assignment through it, or through a downcast of it) | `E1001` |

```tn
struct C { n: i32, }
function both(write a: C, read b: C): void { a.n = b.n; }
function main(): void { let c = C(1); both(c, c); }          // E1101
```

A `for` loop chooses its intent too: `for v of xs` copies each element,
`for read v of xs` borrows, `for write v of xs` writes through
([`04-expressions-control.md`](04-expressions-control.md) §4.5).

---

## 5.4 Drop and its order

A type that owns something implements `core.ops.Drop`:

```tn
import core.ops;
struct N { id: i32, }
N implements ops.Drop { function drop(read self): void { print(self.id); } }

function main(): void {
    let a = N(1); let b = N(2); let c = N(3);
    print("x");
}                                      // prints x321
```

| Rule | Detail |
|---|---|
| When | at the end of the scope of the **owner**, or at the end of the callee for a `move` parameter |
| Order | reverse declaration order within a scope (`x321` above); fields in declaration order; array elements in reverse index order |
| Exactly once | a moved value is not dropped by the source; a value moved on one branch is dropped through a drop flag on the other |
| Early exit | `return`, `break` and `continue` drop what they leave |
| Panics | there is no unwinding (see [`10-status.md`](10-status.md)); a trap aborts without running drops |
| Classes | a class (a GC object) **never** runs `drop`; hold the resource in a `struct` when its release must be deterministic |
| Globals | a value moved into a global is not dropped at program exit |

---

## 5.5 Partial moves

Moving a non-copyable field out of a local aggregate transfers that field's
cleanup obligation while leaving other initialized fields usable. The whole
aggregate cannot be used as a complete value until the field is reinitialized.
This is a gated feature:

```tn
struct P { values: [i32], age: i32, }
function main(): void {
    let p = P([1, 2], 3);
    let values = p.values; // needs --partial-moves: this field owns a buffer
    print(values.len());
    print(p.age);         // the untouched field remains usable
}
```

Without `--partial-moves`, a consuming field projection is `E0012`. A `string`
field copies and is therefore not a demonstration of this gate. A user destructor
on the enclosing aggregate can require its fields to remain intact, so partial
extraction is not universally permitted. Unsupported nested/non-local projections
remain `E2509`.

Indexing has its own current limit: a consuming indexed element use requires the
Phase 54 copy/drop-free conditions; do not use `--partial-moves` as permission to
remove an arbitrary resource from an array. A bare `for move` remains `E0010`.
See [partial consuming moves](../docs/plans/phase-28-partial-consuming-moves.md)
and [array element rules](../docs/plans/phase-54-fixed-arrays-const-generics.md#P54.2.7.2).

---

## 5.6 Where values live

The compiler selects storage using access, escape and ownership information.
Use a memory report to understand a particular binding:

```powershell
tn check prog.tn --explain-memory
```

| Storage category | Meaning | What to check |
|---|---|---|
| `Stack + Local` | frame-bounded value storage | backing allocations may still exist |
| `Heap + Owned` | storage with a single deterministic owner | the drop path releases it |
| `Heap + Traced` | collector-managed storage | implicit fallback is affected by strict-memory/no-GC mode |
| region storage | allocation bounded by an arena scope | escape from that region is forbidden |

A fixed array describes inline layout, not an unconditional stack guarantee.
Native value returns and eligible aggregates can use bounded stack placement
when the [storage proof](../docs/plans/phase-15-storage-analysis.md) succeeds.
Dynamic owners retain their ownership/drop contract regardless of optimization.
An optimization annotation never authorizes an invalid loan or removes a drop.

When ordinary mode needs traced storage, the compiler may select it implicitly
and report `P1900`. Read the reported lifetime as well as the location: "heap"
alone does not tell you whether cleanup is deterministic or collector-controlled.

---

## 5.7 Managed storage and the GC

The collector is non-moving and conservative on stacks. Collection reclaims
managed blocks; it does not replace a resource owner's deterministic element or
user-destructor cleanup. Class handles share a traced object, while an owned
`[T]` keeps its drop obligation in both GC and no-GC modes.

| Tool | Effect |
|---|---|
| `let managed x = ...` | request traced storage explicitly |
| `--strict-memory` | reject implicit traced fallback with `E2001`; an explicit supported `managed` request remains available |
| `--no-gc` | disable the collector and reject collector-dependent constructs (`E2004`) and unproved allocation/retention cases (`E2005`) |
| `--explain-memory` | report storage decisions |

`--strict-memory` and `--no-gc` are different policies. No-GC still permits
heap allocation through supported owners and allocators: owned `[T]`, `String`
and library containers can bind, move, appear in aggregates and return by value.
Their release paths must remain valid without a collector. Classes and explicit
managed storage depend on the collector and are outside that mode.

Fresh formatted/cloned `string` buffers have a narrower no-GC rule because
`string` is a copyable non-owning handle: consumed temporaries can be released at
the enclosing statement, but binding or returning such a fresh handle can be
`E2005`. Use an owning `String` when the text must survive. A literal's static
bytes are not the same case as a fresh formatted allocation.

```tn
class Node { v: i32, }
function main(): void { let n = Node(1); print(n.v); }
```

`tn check --strict-memory` rejects it (`E2001` on `n`); without the flag it compiles
and notes `P1900`. Compare class handles by identity with `address_of(a) ==
address_of(b)`; `==` is not defined on classes.

---

## 5.8 Regions

A `region { … }` block allocates what it creates in an arena that is freed in one
step when the block ends — including on `return`, `break` and `continue`. Nothing
allocated in a region may escape it:

```tn
function main(): void {
    region {
        let a = [1, 2, 3];
        print(a.len());          // 3
    }                            // the arena is freed here
}
```

```tn
function make(): [i32] { region { let a = [1, 2]; return a; } return [0]; }
// E2101 region value escapes its region
```

Owned values inside a region keep their own drops. Regions nest; see
[region tests](../tests/regions/) for early exit, nesting and many-object cases.
The [region rules](../docs/plans/phase-21-regions-arenas.md) govern escape; a
local scratch allocator below is a library capability with a separate lifetime contract.

---

## 5.9 Diagnostic map

| Situation | Code |
|---|---|
| use of a moved value | `E0801` |
| use of a possibly-moved value (branch or loop) | `E0803` |
| consuming pattern / partial move without `--partial-moves` | `E0011`, `E0012` |
| `for move` | `E0010` |
| assign to a `read` binding or a `const` | `E0305` |
| conflicting `read`/`write` accesses in one call | `E1101` |
| write through a `read` view | `E1001` |
| `write` mark on an argument whose parameter takes `read`/`move` | `E1004` |
| a `write` argument without the mark (warning) | `W1101` - the callee changes the value; write `bump(write n)` |
| move out of an index or nested projection | `E2509` |
| implicit GC fallback under `--strict-memory` | `E2001` |
| region value escapes | `E2101` |
| view of `[T]` outlives its owner / literal temporary | `E5410` |
| collector-dependent construct under `--no-gc` | `E2004` |
| unproved no-GC retention or temporary escape | `E2005` |
| managed storage selected (note) | `P1900` |
| a `Result` ignored by an expression statement (warning) | `W0302` — handle it, or discard it deliberately with `let _ = f();` |

## Owner-backed views without GC

Under `--no-gc`, a named owner can be passed to a `read`/`write Slice<T>` parameter when the compiler proves that the callee does not retain it beyond the call except through its returned loan. Results nested in structs, tuples, enums, optionals and `Result` keep that loan: moving, replacing or destroying the owner while the result is live is rejected. Unknown/retaining calls remain `E2005`. Views stay move-only; this does not change class sharing or destructor timing.

This permits useful functions such as `sum(read xs: Slice<i32>)` and in-place
operations through `write Slice<T>`. It does not permit an owner to die while a
returned loan, including one wrapped in an aggregate, is still live. A read
source cannot acquire write permission by returning a view. See
[the no-GC call rule](../docs/plans/phase-20-managed-strict-memory.md) and
[the named-owner example](../tests/no_gc/named_owner_view_call.tn).

## Local scratch allocators

`alloc.scratch` provides two local, move-only allocator owners. Both work with
GC and `--no-gc` and expose `used()`, `reserved()` and `live_allocations()`.
They are thread-bound; neither implements `ThreadSafeAllocator`.

`FixedBufferAllocator.from_raw_parts(ptr, length)` is a trusted constructor over
caller-provided writable storage. The storage must stay at the same address and
outlive the allocator, every container and every raw view. Allocation never
falls back to the system. Zero-size requests consume no buffer/live slot.

```tn
import alloc.scratch;
import alloc.array;
trusted function main(): void {
    let bytes: [u8; 128] = [0; 128];
    let arena = scratch.FixedBufferAllocator.from_raw_parts(
        Ptr<u8>.from_address(address_of(bytes)), 128);
    {
        let xs = array.Array<u32>.with_allocator(write arena);
        xs.push(42);
        // arena.reset() returns false while xs holds a live block.
    }
    let ready = arena.reset(); // true: the container returned its buffer
    println(ready);
}
```

`ArenaAllocator.new(chunk_size)` obtains reusable system-backed chunks. Zero
chunk_size selects 4096 bytes. After all containers drop, `reset(retain_bytes)`
keeps at most that many bytes of chunk payload capacity; `reset(0)` releases all
chunks. `used()` includes alignment padding and walks the chunk list; `reserved()`
excludes chunk headers and system metadata. A failed reset leaves state unchanged.

Individual deallocation reduces the logical live count but does not promise to
recycle its bytes before reset. Growing containers should reserve capacity where
possible. Typed containers still run their elements' Drop; raw allocation/free
never runs an element destructor. Dropping an allocator with live allocations
aborts before releasing storage. Raw dangling aliases, the erased capability's
lifetime and cross-thread misuse remain trusted obligations; the live counter
is not a static borrow proof. Compiler-created allocator-owner temporaries can
still allocate independently of the supplied backing storage. `region {}` and
`@global_allocator` routing are unchanged.

Containers using these local capabilities must also remain on the owner thread:
the erased allocator handle does not propagate the allocator's thread-bound
property into `Array<T>`. GC-mode tests cover pointer-free payloads. Arena chunks
are untraced system memory, and the fixed allocator adds no tracing to its
backing; neither may be relied on to keep managed objects alive as their sole
root. These allocators provide no external-root registration.

Once a container has erased a capability, keep the allocator owner at the same
address until every capability user has finished. A move-only owner is not an
automatic pin: moving it while issued handles still refer to its old address
violates the existing allocator-capability contract.
