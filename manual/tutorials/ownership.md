# 3. Observe, change, and transfer a value

You will copy a small record, lend it to functions, and transfer a value with
cleanup to another function. The printed messages let you see which value
changes and when cleanup happens. This builds on the `read` slice parameter
from [Types and collections](types-and-collections.md).

## The complete program

The fixture is [tutorial_ownership.tn](../examples/tutorial_ownership.tn).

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

## Copy a plain value

A `struct` groups named fields into a value. `Counter(4)` constructs a `Counter`
whose `value` field is 4. This struct contains just an integer and has no custom
cleanup, so it is copyable. `let copy = original;` creates an independent value.
Changing `copy.value` does not change `original.value`.

The name `copy` is just a local variable name here. Copy behavior comes from the
type's properties, not from that name. A struct that owns a resource or declares
cleanup can have different ownership behavior, as `Ticket` demonstrates below.

## Declare what a function may do

`inspect(read counter: Counter)` observes the caller's value. It can read
`counter.value` and return the integer, but cannot mutate the counter or take
ownership of it. An unmarked parameter also defaults to `read`; this lesson
spells it out where access is the topic.

`increment(write counter: Counter)` receives access to the caller's storage
and changes its field. The call `increment(write copy)` explicitly marks the
write access. After the call, `copy` contains 5 and the caller still owns it.
A `write` parameter needs exclusive access while that access is active; it is
not a request to make a separate copy for the function.

Ordinary owner locals declared with `let` are already mutable. You do not need
`let write` merely to update your own variable. A write view is an alias to
storage, which is a separate concept from owning a mutable value.

## Transfer cleanup responsibility

`import core.ops;` makes the `ops.Drop` protocol available. The block
`Ticket implements ops.Drop` supplies the `drop` method that runs when an owned
ticket is destroyed. Here it prints a number, making cleanup easy to observe;
a real resource wrapper might release something it owns.

`finish(move ticket: Ticket)` declares that it takes ownership. At the call,
`finish(move ticket)` transfers the local ticket to the function. The caller
must not read that moved value afterwards. The function prints its message,
then its owned ticket is dropped as the function exits. Only after that does
execution resume in `main` and print `back in main`.

This cleanup is tied to ownership, rather than waiting for a garbage collection.
The example needs no raw pointers or manual memory operations.

## Run and check

Run these PowerShell commands from the repository root, with the compiler built
as described in the [manual introduction](../index.md). Native builds need the
repository's supported Clang toolchain. The output goes under `target/`.

```powershell
New-Item -ItemType Directory -Force target/manual-author-ownership | Out-Null
./target/debug/tn.exe run manual/examples/tutorial_ownership.tn -o target/manual-author-ownership/tutorial_ownership.exe
```

Expected standard output:

```text
original=4 copy=5
finish ticket=7
drop ticket=7
back in main
```

Notice that the drop message appears exactly once and before the final message.
The caller does not retain a second ticket that needs a second cleanup.

## Try it yourself

In your own copy, call `increment(write copy)` a second time. The first line
should become `original=4 copy=6`. Then, as a separate compiler experiment,
try printing `ticket.number` after `finish(move ticket)`. Expect a use-after-move
diagnostic, not a second valid ticket. Remove that invalid line before running
again.

## Continue

Next: [Modules and imports](modules.md).
Reference: [Ownership and memory](../05-ownership-memory.md) and
[Declarations](../03-declarations.md).
Sources: [Whole-local moves](../../docs/plans/phase-09-whole-local-move.md),
[Read/write access](../../docs/plans/phase-11-read-write.md), and
[Owned values and drop elaboration](../../docs/plans/phase-16-owned-heap.md).
