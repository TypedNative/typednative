# Learn TypedNative

[Install the SDK](../tutorials/installation.md) and [build your first project](../tutorials/getting-started.md).
Once your test passes, start with the first lesson below. Each lesson has
a complete program, its output and a change to try. The six optional labs
let you check a prediction in a different program. Skip them if you already
know the topic.

## Run a lesson

Copy the linked `.tn` file into a writable folder outside the SDK.
Open a terminal there and run `tn run` with the filename, for example
`tn run hello.tn`. Keep the original filename because it is also the
module name. [The package lesson](08-modules.md) shows how to keep a package together
and run tests. No checkout is required to follow the lessons.

## Lessons

### Language basics

| Lesson | What you will do | Practice |
| --- | --- | --- |
| [01 — Hello, world](01-hello.md) | Print a message from variables and constants | — |
| [02 — Values and types](02-values.md) | Choose numeric types and handle missing values | — |
| [03 — Control flow](03-control.md) | Loop over a range and choose a branch | [Trace a running total](../tutorials/basics.md) · [Sum two kinds of arrays](../tutorials/types-and-collections.md) |
| [04 — Patterns and error flow](04-patterns.md) | Match variants and handle errors | — |
| [05 — Declarations and objects](05-objects.md) | Define records and share behavior | — |

### Building programs

| Lesson | What you will do | Practice |
| --- | --- | --- |
| [06 — Ownership and memory](06-ownership.md) | Trace a move and the order of cleanup | [Predict when a ticket is dropped](../tutorials/ownership.md) |
| [07 — Generics and compile time](07-generics.md) | Parameterize a function and inspect fields | [Change an array length at compile time](../tutorials/generics.md) |
| [08 — Modules and packages](08-modules.md) | Split a package into files and run tests | [Call one function through two imports](../tutorials/modules.md) |
| [09 — Errors and diagnostics](09-errors.md) | Follow a diagnostic to its cause | — |
| [10 — The standard library](10-stdlib.md) | Store and transform a sequence | — |

### Systems programming

| Lesson | What you will do | Practice |
| --- | --- | --- |
| [11 — Concurrency and parallelism](11-concurrency.md) | Run independent work in parallel | — |
| [12 — The outside world](12-os.md) | Write a file and start a child process | — |
| [13 — Vectors, layouts and boundaries](13-lowlevel.md) | Inspect vector lanes and cross a native boundary | [Update a position by component](../tutorials/native-values.md) |

## Suggested paths

Try an [example project](../projects/index.md) with a separate module and a native test.

- For a library, start with [ownership](06-ownership.md) and work through [the standard library](10-stdlib.md).
- For systems work, review [types](02-values.md) and [ownership](06-ownership.md), then start [concurrency](11-concurrency.md).
- For exact rules, follow the reference links at the end of each lesson.
  See [language status](../10-status.md) for limitations and [the contributor guide](../BUILDING.md) for example checks.
