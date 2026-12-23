# Lab — Predict when a ticket is dropped

After [06 — Ownership and memory](../tutorial/06-ownership.md) · [Learning path](../tutorial/README.md)

Draw two counters. Mark the one that changes. Then decide whether cleanup happens before or after the caller prints `back in main`.

## [tutorial_ownership.tn](../examples/tutorial_ownership.tn)

<!-- example: examples/tutorial_ownership.tn -->
```tn
import core.ops;

struct Counter { value: i32, }
struct Ticket { number: i32, }

Ticket implements ops.Drop {
    function drop(read self): void {
        print(`drop ticket=${self.number}\n`);
    }
}

function inspect(read counter: Counter): i32 {
    return counter.value;
}

function increment(write counter: Counter): void {
    counter.value = counter.value + 1;
}

function finish(move ticket: Ticket): void {
    print(`finish ticket=${ticket.number}\n`);
}

function main(): void {
    let original = Counter(4);
    let copy = original;
    increment(write copy);
    print(`original=${inspect(original)} copy=${inspect(copy)}\n`);
    let ticket = Ticket(7);
    finish(move ticket);
    print("back in main\n");
}
```

## Run and check

Save the program as `tutorial_ownership.tn`. From its directory, run:

```sh
tn run tutorial_ownership.tn
```

Expected standard output:

```text
original=4 copy=5
finish ticket=7
drop ticket=7
back in main
```

## Check your prediction

The assignment copies the counter. Only `copy` is lent for writing.
The ticket takes a different path. Its owner changes at `finish(move ticket)`,
so `finish` prints its number and drops it before returning. Count the drop
lines to check the prediction.

## Try it yourself

In your own copy, call `increment(write copy)` a second time. The first line
should become `original=4 copy=6`. Then, as a separate compiler experiment,
try printing `ticket.number` after `finish(move ticket)`. Expect a use-after-move
diagnostic, not a second valid ticket. Remove that invalid line before running
again.

## Continue

Next lesson · [07 — Generics and compile time](../tutorial/07-generics.md)

See [Ownership and memory](../05-ownership-memory.md) and
[Declarations](../03-declarations.md).

Sources include [Whole-local moves](../../docs/plans/phase-09-whole-local-move.md),
[Read/write access](../../docs/plans/phase-11-read-write.md), and
[Owned values and drop elaboration](../../docs/plans/phase-16-owned-heap.md).
