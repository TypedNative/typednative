# Your first project

Using the public SDK? Jump to the [v0.0.1 walkthrough](#published-preview).
Use a local test folder and synthetic data. TypedNative is a research
project and [unsuitable for production](../../SECURITY.md#research-use-only).

## Standalone first run

For the [unpublished v0.0.2 candidate](installation.md#standalone-candidate),
start in a writable folder without an existing `hello` directory.

```sh
tn doctor
tn init hello
cd hello
tn check
tn run
tn test
tn build -O2
```

Expect `Hello, TypedNative` and one passing starter test. The compiler
locates the project using `package.tn.json`. The optimized program is
`target/release/main.exe` on both platforms. On Linux it is a native ELF
executable. Run it with `./target/release/main.exe`.

Try a [runnable template](../projects/index.md) next. For an existing
project, [check which SDK it selects](../migration.md#check-the-upgrade).

Prefer VS Code? Follow the [candidate extension setup](installation.md#optional-vs-code-setup).
Open the Command Palette, choose **TypedNative: New Project...**, then
**Application**. Use a fresh folder name, select its parent and choose
**Open in New Window**. Run `tn run` and `tn test` in the integrated terminal.

## Published preview

Use the [installed SDK](installation.md#published-preview) in PowerShell or a Linux shell.
These commands work with **v0.0.1**. They use explicit filenames so you can
follow along without building the compiler or cloning the repository.

## Create a project

Start in a writable workspace outside the SDK, with no existing `hello` directory.
Only build and run projects you trust.

```sh
tn --version
tn init hello
cd hello
tn check src/main.tn
tn run src/main.tn
```

The SDK prints `tn 0.0.1`. `tn init` creates `package.tn.json` and the program
in `src/main.tn`. `tn check` analyzes the program. `tn run` compiles and
executes it. Look for this line:

```text
Hello, TypedNative
```

## Write and run a program

Replace the contents of `src/main.tn` with [this program](../examples/hello.tn).
Notice the exclamation mark.

<!-- example: examples/hello.tn -->
```tn
// manual:no-gc
function main(): void {
    println("Hello, TypedNative!");
}
```

```sh
tn run src/main.tn
```

```text
Hello, TypedNative!
```

Execution starts at `main`. Its `void` return type means it returns no value.
`println` writes a line of text. The comment tells the manual tests that
this example can also run without garbage collection. You can omit it.

## Build an executable

Stay in `hello`. Use `-o` to choose an output file. The name `hello.exe`
works on both supported systems.

```sh
tn build -O2 --no-gc src/main.tn -o hello.exe
./hello.exe
```

The executable prints the same edited greeting. `-O2` enables optimization.
`--no-gc` selects a separate [memory policy](../05-ownership-memory.md).
Omit it for programs that need the collector.

## Run a test

Save the following as `tests.tn` next to `package.tn.json`. This file is
separate from the application entry point.

```tn
import core.testing.assert;

@test
function addition(): void {
    assert(1 + 1 == 2);
}
```

```sh
tn test tests.tn
```

Expect `1 passed, 0 failed`. Try changing `2` to `3` and running the test
again. Restore `2` to make it pass.

## Diagnose the first error

| Symptom | Check |
| --- | --- |
| `tn` is missing or native linking fails | Follow [installation troubleshooting](installation.md#troubleshooting). |
| `tn init` reports an existing project | Choose a new directory or enter the existing one. |
| `tn run` reports no input | On v0.0.1, pass `src/main.tn`. Run from the directory containing `package.tn.json`. |
| `E4312` on a filename | Use an identifier such as `hello_world.tn`. |
| Output has no line break | Use `println` instead of `print`. |

## Continue learning

Start [lesson 01](../tutorial/01-hello.md) to build a message from variables,
or use the [learning path](../tutorial/README.md) to choose a topic and practice lab.
