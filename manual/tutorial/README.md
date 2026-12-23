# TypedNative tutorial

A hands-on, lesson-by-lesson path through the language. Each lesson has a goal, one
complete program, a walkthrough of the code, the exact output, and exercises. The
programs are real: every one is compiled and run by [`verify.ps1`](verify.ps1).

The tutorial teaches; the numbered manual chapters are the reference. Every lesson
ends with links into the chapter that specifies the same feature in depth.

---

## Before you start

| Need | Detail |
|---|---|
| Compiler | [Installed SDK](../tutorials/installation.md) with `tn` on PATH |
| Native builds | `clang` on `PATH` |
| Shell | PowerShell (the examples are shell-neutral; only the verify script is PowerShell) |
| Supported targets | Windows x86-64 and Linux x86-64 with glibc. The commands below use Windows PowerShell. |

The two rules that cost newcomers the most time:

1. **A file is a module, and its stem must be a valid module name.** `hello.tn` is
   valid; `01-hello.tn` and `my-app.tn` are `E4312`.
2. **`if`, `while` and `match` take a parenthesized condition/scrutinee.**
   `if (x > 0) { … }` is right; `if x > 0 { … }` is `E0014`.

---

## Run a lesson

Start in the repository root with the SDK on PATH.

```powershell
cd manual\tutorial\examples
tn run hello.tn
```

## Check every example

From the repository root, select the release compiler for the verification
script. Without this setting, the script uses the debug build.

```powershell
$env:TN_MANUAL_TN = (Get-Command tn -CommandType Application).Source
powershell -File manual\tutorial\verify.ps1
# rewrite the .expected files after an intentional change (review the diff!)
powershell -File manual\tutorial\verify.ps1 -Update
```

The script runs each single-file example, the package, and the native-test file in a
scratch copy, so lessons never write into the repository.

---

## Lessons

| # | Lesson | You will learn | Example |
|---|---|---|---|
| 01 | [Hello, world](01-hello.md) | files and modules, `main`, `print`/`println`, `let`, `const`, templates, `tn run`/`check`/`fmt` | [`hello.tn`](examples/hello.tn) |
| 02 | [Values and types](02-values.md) | integer widths, implicit widening, the cast family, floats, arrays, tuples, optionals, `bool` | [`values.tn`](examples/values.tn) |
| 03 | [Control flow](03-control.md) | `if`/`else`, `while`, ranges, `for`, `for write`, `if let`, `??`, `try … else` | [`control.tn`](examples/control.tn) |
| 04 | [Patterns and error flow](04-patterns.md) | enums with payloads, `match`, guards, `_`, `Option`/`Result` patterns, `is` | [`patterns.tn`](examples/patterns.tn) |
| 05 | [Declarations and objects](05-objects.md) | `struct`, `class`, inheritance, `interface` defaults, `extension`, `enum`, `distinct`, `type` aliases | [`objects.tn`](examples/objects.tn) |
| 06 | [Ownership and memory](06-ownership.md) | copy vs move, `read`/`write`/`move`, the call-site mark, drop order, partial moves, regions, `--explain-memory` | [`ownership.tn`](examples/ownership.tn) |
| 07 | [Generics and compile time](07-generics.md) | type parameters, bounds, const generics, packs, `when`, `for type`/`for field`, `TypeMeta`, `meta` | [`generics.tn`](examples/generics.tn) |
| 08 | [Modules and packages](08-modules.md) | files as modules, import forms, visibility, package layout, `build.tn`, native tests | [package manifest](examples/package/package.tn.json) and [`tests.tn`](examples/tests.tn) |
| 09 | [Errors and diagnostics](09-errors.md) | `Result`/`Option` flow, custom error enums, `@must_handle`, reading diagnostics, `tn explain` | [`errors.tn`](examples/errors.tn) |
| 10 | [The standard library](10-stdlib.md) | `core`/`alloc`/`std`, `Array`, `Map`, `Rc`, iterators and lazy adapters | [`stdlib.tn`](examples/stdlib.tn) |
| 11 | [Concurrency and parallelism](11-concurrency.md) | `parallel for`, reducers, `Atomic`, `async`/`await`, `parallel`, `concurrent`, `spawn` | [`concurrency.tn`](examples/concurrency.tn) |
| 12 | [The outside world](12-os.md) | `ProcessContext`, confined `std.fs`, `std.env`, `std.process`, `std.stdio`, `TestEnv` | [`os.tn`](examples/os.tn) |
| 13 | [Vectors, layouts and boundaries](13-lowlevel.md) | `vec`/`simd`, layout queries, `distinct`, `Ptr`/`trusted`, C interop, the Public ABI | [`lowlevel.tn`](examples/lowlevel.tn) |

### Suggested paths

- **Newcomer**: 01 → 02 → 03 → 04 → 05 → 06 → 07 → 08 → 09 → 10.
- **Systems programmer**: 02 → 05 → 06 → 07 → 11 → 12 → 13.
- **Library or tooling author**: 05 → 06 → 07 → 08 → 09 → 10 → 13.
- **Just the OS layer**: 01 → 02 → 04 → 08 → 12.

---

## What the tutorial does not replace

The reference chapters cover the full rule set and the diagnostic tables:

| Lesson | Reference chapter |
|---|---|
| 01 | [01 — Syntax](../01-syntax.md), [03 — Declarations](../03-declarations.md) |
| 02 | [02 — Types](../02-types.md) |
| 03, 04 | [04 — Expressions and control flow](../04-expressions-control.md) |
| 05 | [03 — Declarations](../03-declarations.md) |
| 06 | [05 — Ownership and memory](../05-ownership-memory.md) |
| 07 | [06 — Generics and compile time](../06-generics-meta.md) |
| 08, 09 | [07 — Modules, packages and tooling](../07-modules-packages.md), [10 — Status](../10-status.md) |
| 10 | [09 — The standard library](../09-stdlib.md) |
| 11 | [04 §4.14](../04-expressions-control.md) and Phase 47 |
| 12 | [09 §9.5](../09-stdlib.md) and Phase 51 |
| 13 | [02 §2.9–2.10](../02-types.md), [08 — Public ABI](../08-public-abi.md) |

Beyond the tutorial, the reference documents the remaining corners: attributes,
`@repr`/`@align`, public-ABI manifests, C header translation, build graphs, the
diagnostic reference (`tn explain --list`), and the recorded status of every area.
