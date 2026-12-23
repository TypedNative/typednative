# 08 — Modules and packages

**Goal:** split a program across files, control what each file exposes, declare a
package, and run native tests.

## The program

The example lives under `examples/package/`. Start with its [manifest](examples/package/package.tn.json).

```text
package/
  package.tn.json
  src/
    main.tn
    greeting.tn
```

[`src/greeting.tn`](examples/package/src/greeting.tn)

```tn
// A module of the package. `export` is visible to importers; `internal` only
// inside this package; no modifier would be private to this file.
export function greet(read name: string): string {
    return `hello, ${name}`;
}

export function shout(read name: string): string {
    return `HEY ${name}`;
}

internal function helper(): i32 {
    return 1;
}
```

[`src/main.tn`](examples/package/src/main.tn)

```tn
// The package entry point. Modules under `src` are imported by their path.
import greeting;
import greeting.greet as welcome;

function main(): void {
    println(welcome("package"));
    println(greeting.shout("package"));
}
```

`package.tn.json`:

```json
{
  "name": "tutorial_package",
  "version": "0.1.0"
}
```

Run it from the package directory:

```sh
tn run src/main.tn
```

Output:

```text
hello, package
HEY package
```

## How it works

### A file is a module

The module path is the file path below the module root. In a package, the root is
`src/`, so `src/greeting.tn` is the module `greeting` and `src/main.tn` is `main`.
A directory groups modules: `src/util/text.tn` would be `util.text`.

The file stem must be a valid module name (`E4312` otherwise): no leading digit, no
hyphen.

### Imports

```tn
import greeting;                 // module binding: greeting.greet(…)
import greeting.greet;           // the name greet in scope
import greeting.greet as welcome; // an alias
import greeting.{greet, shout};  // a group import (one entry per name)
import c "header.h" as ns;       // a C header as a namespace (lesson 13)
```

Imports are not transitive: importing `greeting` does not re-export what `greeting`
imports. `export import` re-exports one name explicitly; wildcards and relative
paths are rejected (`E4315`, `E4316`).

### Visibility

| Modifier | Who can use it |
|---|---|
| *(none)* | this file only |
| `internal` | every module of this package |
| `export` | every importer, in any package |

An importer that reaches a private name gets `E4305`; an `internal` name from another
package gets `E4416`. A public signature may not expose a less-visible type
(`E4307`/`E4417`).

### Extension activation

An extension declared beside its receiver type (the same module) is active wherever
the type is imported. An extension for a foreign type must be imported by name:

```tn
import core.iter_adapters.IteratorMethods;   // activates map/filter/take
```

Two active extensions offering one method on one type is `E4805`; there is no
implicit precedence.

### Packages and dependencies

`package.tn.json` gives the package a name and version and lists dependencies by
path (there is no registry):

```json
{
  "name": "app",
  "version": "0.2.0",
  "dependencies": {
    "lib": { "path": "../lib", "version": "^0.1.0" }
  }
}
```

Resolution writes `tn.lock`; `--locked` fails when the graph would change and
`--write-lock` refreshes it. `devDependencies` are for tests and `buildDependencies`
for `build.tn`; using a build dependency as a target dependency is `E4427`.

### Native tests

A `@test` function is a free function that returns `void` and has no generic
parameters. The runner discovers it, generates a `main`, runs one process per test,
and compares the outcome (`Pass`, or `Abort` when the first statement is
`expect_abort("…")`).

[`examples/tests.tn`](examples/tests.tn):

```tn
// Native tests. Run with: tn test tests.tn
import core.testing.assert;
import core.testing.assert_eq;
import core.testing.expect_abort;

@test
function addition(): void {
    assert(1 + 1 == 2);
}

@test(name = "arithmetic still works")
function multiplication(): void {
    assert_eq(6 * 7, 42);
}

@test
function out_of_bounds(): void {
    expect_abort("index out of bounds");
    let xs: [i32; 1] = [0];
    let i = 2;
    print(xs[i]);
}
```

From the directory containing `tests.tn`, run the following command.

```sh
tn test tests.tn
# ok tests::addition
# ok arithmetic still works
# ok tests::out_of_bounds
# 3 passed, 0 failed
```

A test may also declare `std.context.ProcessContext` and/or `std.testing.TestEnv`
(lesson 12). The display name defaults to `module::function`; `name = "…"` overrides
it. `expect_abort("…")` as the first statement changes the expectation from `Pass`
to `Abort` with that message; the test must then really abort (here, an index out of
bounds) for the runner to pass it.

### `build.tn`

An optional `build.tn` runs at build time and declares actions and inputs (for
example generated sources under `.tn-generated/`). It is isolated from target
sources: it sees only `buildDependencies`. `--emit-build-graph` prints the graph,
and `--require-hermetic` rejects a host-dependent action.

## Try it

1. Add `src/math.tn` with an `export function double`, import it in `main.tn`, and
   run from the package directory.
2. Move `greet` to `internal` and call it from `main.tn`: inside the package it is
   accepted. Add a second package that imports it and read `E4416`.
3. Add a `@test` that fails (`assert(false)`) and watch the report; then fix it.
4. Add `@test(name = "same")` twice and read the duplicate-name diagnostic.
5. Run `tn build src/main.tn` and find the executable under
   `package/target/debug/main.exe`.

## What to remember

- A file is a module; a package adds a manifest and a `src/` root.
- `export` is public, `internal` is package-wide, nothing is file-private.
- A type's own extension pack travels with it; a foreign pack is opt-in.
- `tn test` runs `@test` functions; `tn build` produces a package executable.
- Dependencies are path-based and recorded in `tn.lock`.

[Learning path](README.md) · [Previous lesson](07-generics.md)

**Practice** · [Call one function through two imports](../tutorials/modules.md)

**Next:** [09 — Errors and diagnostics](09-errors.md).
**Reference:** [07 — Modules, packages and tooling](../07-modules-packages.md).
