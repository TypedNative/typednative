# 10 — The standard library

**Goal:** use the three library layers without fighting them: `core` for
allocation-free protocols, `alloc` for owning collections and smart pointers, and
`std` for the hosted OS layer.

## The program

[`examples/stdlib.tn`](examples/stdlib.tn):

```tn
// Lesson 10 — the standard library.
import alloc.array;
import alloc.collections;
import alloc.rc;
import core.iter.Iterator;
import core.iter_adapters.IteratorMethods;
import core.ops;

struct Handle { id: i32 }
Handle implements ops.Drop {
    function drop(read self): void { println(`drop${self.id}`); }
}

function sum(write it: Iterator<i32>): i32 {
    let total = 0;
    while (let v = it.next()) { total = total + v; }
    return total;
}

function main(): void {
    // alloc.array + lazy iterator adapters (activated by the import above).
    let nums = alloc.array.Array<i32>.new();
    nums.push(1);
    nums.push(2);
    nums.push(3);
    nums.push(4);
    println(nums.len());                                      // 4
    let first_two = nums.iter().map((v: i32) => v * 2).take(2);
    println(sum(write first_two));                            // 2 + 4 = 6

    // alloc.collections: a map keeps insertion order. Its key must be `Hashable`
    // (`String` is; the built-in `string` is not).
    let counts = alloc.collections.Map<i32, i32>.new();
    let scores: [i32; 4] = [10, 20, 10, 30];
    for v of scores {
        match (counts.get(v)) {
            some(n) => { counts.insert(v, n + 1); },
            none => { counts.insert(v, 1); },
        }
    }
    for e of counts.iter() {
        print(`${e.key}=${e.value} `);                        // 10=2 20=1 30=1
    }
    println("");

    // alloc.rc: the value drops when the last owner goes (the trailing `drop7`).
    let owner = alloc.rc.Rc<Handle>.new(Handle(7));
    println(owner.strong_count());                            // 1
}
```

Output:

```text
4
6
10=2 20=1 30=1 
1
drop7
```

## How it works

### The layers

| Layer | Needs | Contains |
|---|---|---|
| `core.*` | nothing | protocols (`Equatable`, `Hashable`, `Iterator`, `Drop`, `Reader`/`Writer`), atomics, `swap`, metadata |
| `alloc.*` | an allocator | `Array`, `String`, `Map`, `Set`, `Rc`, `Arc`, `UniquePtr`, buffers, codecs |
| `std.*` | a hosted target | threads, sync, time, environment, files, processes, `dynlib` |

A layer imports only the layers below it; `std` on a freestanding target is
diagnosed. The roots `core`, `alloc` and `std` are reserved names.

### Import the module, not just the type

`Array`'s methods (`push`, `iter`, …) belong to the pack declared beside the type.
A **module import** activates them:

```tn
import alloc.array;                 // right: alloc.array.Array<i32>.new()
import alloc.array.Array;           // the type only: methods are not active
```

The same applies to `alloc.collections`, `alloc.rc`, and a foreign pack such as
`core.iter_adapters.IteratorMethods` (import it explicitly to get `map`/`take`).

### `Array`, iterators and lazy adapters

```tn
let nums = alloc.array.Array<i32>.new();
nums.push(1);
for v of nums { … }                 // iterates the collection
nums.iter()                         // an Iterator<i32>
nums.iter().map(f).take(2)          // a lazy chain: no allocation per step
```

`sum` takes the iterator behind a `write` parameter because `next` advances it; the
call site marks the loan (`sum(write first_two)`) when the value is a named local.

### `Map`, keys and order

`Map<K, V>` requires `K: Hashable` (`E2406` otherwise). The primitive scalars and
`alloc.string.String` qualify; the built-in `string` does **not**, which is why the
example counts by integer. Insertion order is kept; `get` returns `V?`, `insert`
replaces, and `iter` yields `MapEntry<K, V>` with `.key`/`.value`.

The same `Hashable` rule applies to `Set<T>`.

### Ownership: `Rc` and `Drop`

`Rc<Handle>.new(Handle(7))` shares one value; the last owner runs `Drop` (here the
`drop7` line after `main` returns). `Arc` is the thread-shareable form. A type joins
the drop protocol with `implements ops.Drop`; it then cannot be `Copyable` and every
owner releases it exactly once.

### Naming conventions

| Convention | Meaning |
|---|---|
| `Type.new()` / `Type.with_capacity(n)` | the infallible constructors (an allocation failure aborts) |
| `try_*` | the fallible form returning `Result<_, AllocError>` |
| `*Methods` / `*Access` | an extension pack; a type's own pack comes with the type, a foreign one is imported |
| `get` vs `at` | `get` is bounds-checked (`T?`); use it in safe code |

The full module table is [09 — The standard library](../09-stdlib.md).

## Try it

1. Sum `nums` with `fold(0, (a: i32, b: i32) => a + b)`.
2. Build a `Set<i32>` from `[1, 2, 2, 3]` and print its length.
3. Change `Map<i32, i32>` to `Map<string, i32>` and read `E2406`.
4. Make `Handle` `Copyable` by adding `clone` and removing `Drop`; observe that the
   drop line disappears.
5. Use `Rc.strong_count()` after a `clone()` and after the clone goes out of scope.

## What to remember

- `core` is allocation-free, `alloc` owns memory, `std` needs an OS.
- Import the **module** to activate a type's methods; import a **pack** for foreign
  extensions.
- Iterators are lazy and composable; `map`/`take`/`fold` come from
  `core.iter_adapters`.
- `Map`/`Set` keys must be `Hashable`; the built-in `string` is not.
- `Rc`/`Arc` share; `Drop` releases exactly once.

[Learning path](README.md) · [Previous lesson](09-errors.md)

**Next:** [11 — Concurrency and parallelism](11-concurrency.md).
**Reference:** [09 — The standard library](../09-stdlib.md).
