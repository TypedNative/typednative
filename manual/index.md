# TypedNative documentation

Learn the language through runnable programs, then look up the rules you need.
TypedNative combines typed native code, explicit ownership and borrowed access,
with a hosted standard library and an LLVM backend.

[Start learning](tutorials/getting-started.md){ .md-button .md-button--primary }
[Browse the reference](01-syntax.md){ .md-button }

## Your first program

<!-- example: examples/hello.tn -->
```tn
// manual:no-gc
function main(): void {
    println("Hello, TypedNative!");
}
```

From the repository root, follow the [setup instructions](tutorials/getting-started.md)
and run this [complete example](examples/hello.tn).

```sh
cargo build --locked --release -p driver --bin tn
./target/release/tn run manual/examples/hello.tn
```

The [getting started tutorial](tutorials/getting-started.md) explains prerequisites,
the executable, compilation, and common first errors.

## Choose a path

| I want to… | Read |
|---|---|
| Learn by writing programs | [Tutorials](tutorials/getting-started.md) |
| Find syntax, types or control flow | [Syntax](01-syntax.md), [types](02-types.md), [expressions](04-expressions-control.md) |
| Understand ownership and memory | [Ownership tutorial](tutorials/ownership.md), [memory reference](05-ownership-memory.md) |
| Organize a project or use libraries | [Modules and tools](07-modules-packages.md), [standard library](09-stdlib.md) |
| Call C or load a TypedNative library | [Native FFI](11-ffi.md), [Public ABI](08-public-abi.md) |
| Understand optimization choices | [Compiler optimizations](12-optimizations.md) |
| Check support and limitations | [Language status](10-status.md) |

## How to read this manual

**Tutorials** teach a concept using complete programs and reviewed output.
**Reference chapters** describe rules, interactions, diagnostics and limits;
short fragments illustrate a rule and may require surrounding declarations.

The editable source is Markdown, including every code fence. HTML is generated
from it. Complete programs marked in the source are checked against their
compiled fixtures; the [contributor guide](BUILDING.md) explains validation.

This manual is derived documentation. The [phase specifications](../docs/plans/README.md)
and [canonical design decisions](../docs/design/README.md) define the language.
A proposal or experimental optimization is not a default language guarantee.
