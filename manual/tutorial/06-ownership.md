# 06 — Ownership and memory

**Goal:** understand who owns a value, when it is copied or moved, how a callee
borrows it (`read`/`write`/`move`), and when its destructor runs. This is the
lesson that explains the errors `E0801` and `E1101` you will meet in larger programs.

## The program

[`examples/ownership.tn`](examples/ownership.tn):

```tn
// Lesson 6 — ownership and memory.
import core.ops;

struct Noisy { id: i32 }
Noisy implements ops.Drop {
    function drop(read self): void { print(`drop${self.id} `); }
}

struct Counter { n: i32 }

function peek(read c: Counter): i32 { return c.n; }
function bump(write c: Counter): void { c.n = c.n + 1; }
function consume(move n: Noisy): void { print(`consume${n.id} `); }

function main(): void {
    // A plain value is copied; each copy is independent.
    let a = Counter(1);
    let b = a;
    bump(write b);
    print(peek(a));
    print(peek(b));
    println("");                     // 12

    // `write` lends the place mutably; `read` lends it read-only.
    let c = Counter(10);
    bump(write c);
    bump(write c);
    print(peek(c));
    println("");                     // 12

    // A value that owns a resource moves; the owner releases it exactly once.
    let first = Noisy(1);
    let second = Noisy(2);
    consume(first);                  // moved into the callee, dropped there
    println("end");                  // `second` drops after this line
}
```

Output:

```text
12
12
consume1 drop1 end
drop2
```

## How it works

### Copy or move

Every value is either **copyable** (scalars, tuples/structs of copyable values,
`string`) or **owning** (a value with a destructor, a `class` handle, a closure,
`unknown`, a slice that owns its buffer). Assignment follows that property:

```tn
let a = Counter(1);
let b = a;              // Counter is copyable: two independent values
```

`Noisy implements ops.Drop`, so it is **not** copyable. Assigning it would move the
value, and using the source afterwards is `E0801`:

```tn
let first = Noisy(1);
let second = first;     // error E0801: `first` was moved
consume(first);         // ok: move into the call
```

A move transfers the drop obligation: the new owner releases the value, exactly
once.

### Access: `read`, `write`, `move`

A parameter's access is part of its signature:

| Parameter | Callee may | Caller's value |
|---|---|---|
| `read x: T` (or unmarked) | read | borrowed for the call |
| `write x: T` | read and write | borrowed mutably for the call |
| `move x: T` | consume and drop | transferred; the caller cannot use it again |

`peek(read c)` and `bump(write c)` above are the two borrows; `consume(move n)`
takes ownership. At the call site the mark is optional but explicit is better:
`bump(write b)` is the marked form, and an unmarked write argument triggers the
`W1101` lint. (A method's receiver is the exception: `xs.push(3)` needs no mark.)

`let read x = …` and `let write x = …` declare a read or write **alias** of another
place. `let move x = …` consumes. A plain `let` owns its value.

### Drop order

A local's destructor runs at the end of its scope, in reverse declaration order. A
`move` parameter is destroyed at the end of the callee. In the example:

1. `consume(first)` prints `consume1 `, then destroys `n` at return: `drop1 `.
2. `println("end")` prints the rest of the line.
3. `main` returns, `second` is destroyed: `drop2`.

A value stored in a collection is destroyed when the collection is destroyed; the
collection's own drop glue releases the elements and then the block.

### Partial moves

With `--partial-moves`, a field of an owned value can be moved out individually:
`let move inner = pair.a;` (the whole value is then partially moved; the remaining
fields can still be used). Without the flag this is an error. It matters when a
struct bundles several resources and you want to hand one out.

### Where values live

`--explain-memory` prints the storage decision for every local: `Stack + Local`,
`Heap + Owned`, `Heap + Traced` (a collector block). The optimizer prefers the stack;
a value that escapes an aggregate is promoted. Use it when you suspect an allocation
in a hot loop.

- The default is the tracing collector. `--no-gc` removes it and rejects
  collector-backed constructs (`E2004`/`E2005`); `--strict-memory` only forbids the
  implicit fallback.
- `region { … }` is an allocation scope; managed blocks allocated inside are
  released at the brace, and a value that owns state cannot leave the region.
- An allocator is a value you pass explicitly (`Allocator`, `with_allocator`);
  `Rc`/`Arc`/`UniquePtr` store the capability and release through it.

### The diagnostics

| Code | Meaning |
|---|---|
| `E0801` | use of a value after it was moved |
| `E1101` | a read access conflicts with a live write (or another read, for a write) |
| `E1102` | two write accesses to the same place overlap |
| `E1103` | moving a borrowed binding |
| `E2510` | moving out of a borrowed binding |
| `E4505` | reading a local before it is initialized |
| `E2001` | implicit GC use under `--strict-memory` |

## Try it

1. Add `let moved = Noisy(9); let again = moved;` and read `E0801`.
2. Remove the `write` mark from `bump(b)` and read the `W1101` warning.
3. Add `let read r = a;` and try `bump(write r)`; read the conflict.
4. Run `tn run --explain-memory ownership.tn` and find the storage of `a` and `b`.
5. Wrap `let third = Noisy(3);` in a `region { … }` and see where it drops.

## What to remember

- Copyable values copy; owning values move, and the old name is dead (`E0801`).
- `read` borrows, `write` borrows mutably, `move` transfers ownership.
- The call site marks a `write` loan (`bump(write x)`); methods and receivers are the
  exception.
- Drop runs at the end of the owner's scope, exactly once.
- `--explain-memory`, regions and allocators are the tools for where values live.

[Learning path](README.md) · [Previous lesson](05-objects.md)

**Practice** · [Predict when a ticket is dropped](../tutorials/ownership.md)

**Next:** [07 — Generics and compile time](07-generics.md).
**Reference:** [05 — Ownership and memory](../05-ownership-memory.md).
