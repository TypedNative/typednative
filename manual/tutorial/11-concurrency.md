# 11 — Concurrency and parallelism

**Goal:** express parallel work and structured tasks without sharing mutable state
by accident: `parallel for`, reducers, atomics, `parallel`, `concurrent`, `spawn` and
`async`/`await`.

## The program

[`examples/concurrency.tn`](examples/concurrency.tn):

```tn
// Lesson 11 — concurrency and parallelism.
import core.atomic.{Atomic, AtomicOrdering};

async function twice(x: i32): i32 {
    return x * 2;
}

function note(read mark: i32): void {
    println(mark);
}

function main(): void {
    // A data-parallel loop with a declared reducer.
    let items: [i32; 4] = [1, 2, 3, 4];
    let reduce total: i32 = 0 with saturating_add;
    parallel for i in 0..4 {
        total += items[i];
    }
    println(total);                       // 10

    // The call constructs a cold Task; await drives it and consumes the result.
    println(await twice(21));             // 42

    // An atomic is updated by whole operations without a cross-iteration error.
    let processed = Atomic<u64>(0);
    parallel for i in 0..4 {
        processed.fetch_add(1, AtomicOrdering.Relaxed);
    }
    println(processed.load());            // 4

    // A structured `parallel` region joins at its closing brace.
    let owner: [i32] = [0];
    let write slot: Slice<i32> = owner;
    parallel {
        spawn { slot[0] = 7; };
    }
    println(slot[0]);                     // 7

    // `concurrent` is the async lifetime; it also joins at its brace.
    concurrent {
        spawn note(9);
        spawn { note(10); };
    }
    println(11);
}
```

Output:

```text
10
42
4
7
9
10
11
```

## How it works

### CPU work and cooperative tasks

CPU execution defaults to one worker; `TN_PARALLEL_WORKERS` enables the CPU worker pool. Async tasks use one cooperative executor independently of that pool. A `concurrent` scope enqueues its children and joins them at its closing brace, including early exits. The example prints only outside CPU work or inside async children; a transitive suspending or application-I/O call inside CPU work is rejected.

### `parallel for` and reducers

```tn
let reduce total: i32 = 0 with saturating_add;
parallel for i in 0..4 { total += items[i]; }
```

- A plain write to an outer variable from two iterations is `E4701` (a potential
  race).
- `let reduce` is the declared exception: an accumulator combined with an explicit
  associative operator (`saturating_add`, `wrapping_*`, `min`, `max`, a bitwise
  operator, or your own combine). The update inside the loop is that combine.
- `let local x: T = …` inside the loop gives each worker slot a private instance.

A trapping `+` is rejected as a reducer; write `saturating_add` (or the policy you
mean).

### Atomics

```tn
let processed = Atomic<u64>(0);
parallel for i in 0..4 { processed.fetch_add(1, AtomicOrdering.Relaxed); }
processed.load();                         // 4
```

`Atomic<T>` operations are whole and take an explicit `AtomicOrdering` when you need
one (`Relaxed`, `Acquire`, `Release`, `AcqRel`, `SeqCst`). An atomic update is legal
inside a region where a plain `counter += 1` would be `E4701`.

### `async` and `await`

```tn
async function twice(x: i32): i32 { return x * 2; }
println(await twice(21));
```

Calling `twice(21)` constructs a cold, owned `core.task.Task<i32>`; its body starts when `await` or `spawn` drives it. Await consumes the task and produces42 once. Moving a task preserves its stable frame; awaiting an immediate value remains identity, including after generic specialization.

```tn
import core.task.yield_now;
async function note_later(mark: i32): void {
    await yield_now();
    println(mark);
}
concurrent { spawn note_later(9); spawn note_later(10); }
```

`yield_now()` is itself a cold Task<void>. Awaiting it suspends an async parent and lets ready siblings progress. An ordinary synchronous function may await by driving the same executor until completion. This supplies no timer or async network reactor.

Task argument loans remain active while the task may use them. A borrowed owner cannot be moved, dropped or incompatibly accessed during that time. Task<read T> and Task<write T> preserve borrowed-result access through generic forwarding; owned outputs transfer their Drop obligation once. Dropping a cold task releases its captures without executing its body.

### `parallel`, `concurrent`, `spawn`, `join`

- `parallel { … }` is a structured CPU region; it joins at `}`. `parallel (workers:
  4) { … }` requests a width; `parallel for` is the data-parallel loop.
- `concurrent { … }` is the structured async lifetime; it also joins at `}`.
- `spawn { … }` / `spawn f(args)` adds a work item to the nearest scope: inside
  `parallel` it is a CPU DAG item, inside `concurrent` a suspensible child task.
  `spawn` outside a scope is `E4704`.
- `join;` is a lexical phase boundary inside a `parallel` region (the earlier phase
  finishes before the later one starts).
- `region { … }` is an allocation scope; the memory is released at the brace.

### What the compiler rejects

| Situation | Code |
|---|---|
| a conflicting cross-iteration write | `E4701` |
| `spawn` outside `parallel`/`concurrent` | `E4704` |
| `concurrent` inside `parallel` | `E4705` |
| `await` inside `parallel` | `E4706` |
| an unknown/duplicate option | `E4713` |
| transitive suspension/application I/O in CPU work | `E4720` |
| dynamic slot without an effect ceiling | `E4721` |
| malformed/exceeded effect ceiling | `E4722` |
| a trapping reducer | `E4713` |

`--explain-parallel` prints each region's static DAG, and `--parallel=deterministic`
forces one slot.

## Try it

1. Change `saturating_add` to `+` in the reducer and read the rejection.
2. Replace the atomic with a plain `processed += 1` and read `E4701`.
3. Sum only the even elements with a `for` guard inside the `parallel for`.
4. Add `join;` between two phases of a `parallel` region and print a phase marker.
5. Run the example with `TN_PARALLEL_WORKERS=4` and observe that the reducer result
   is stable.

## What to remember

- The default schedule is sequential; threads are opt-in.
- A shared accumulator is a `let reduce` with an associative operator.
- An atomic is the other legal cross-iteration update.
- `parallel` is CPU work, `concurrent` is async work; each joins at its brace.
- `spawn` needs a scope; `await` is only for async work.

[Learning path](README.md) · [Previous lesson](10-stdlib.md)

**Next:** [12 — The outside world](12-os.md).
**Reference:** [04 §4.14](../04-expressions-control.md), Phase 47.
