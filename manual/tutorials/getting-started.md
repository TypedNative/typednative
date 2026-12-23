# Get started

For the prebuilt compiler, follow the [SDK guide](../../RELEASE_NOTES.md).
The source build below assumes a trusted checkout at the repository root.

## Prerequisites

Use a recent stable Rust toolchain with Cargo and install LLVM with Clang.
The compiler is built from source. The release targets are x86-64 Windows
and x86-64 Linux with glibc. See [language status](../10-status.md) for limits.

- **Windows** — Install the Visual Studio C++ build tools and Windows SDK.
  Open an x64 developer PowerShell and make sure Clang is on your `PATH`.
- **Linux** — Install Clang, the system linker and development headers.
  On Ubuntu, the `clang` and `build-essential` packages provide these tools.

The following commands assume a trusted checkout. Building or running a
project can execute native code. Python is needed for documentation checks.

```sh
rustc --version
cargo --version
clang --version
cargo build --locked --release -p driver --bin tn
```

The driver executable is `target/release/tn.exe` on Windows and `target/release/tn`
on Linux. To use `tn` in the current shell, choose the matching command.

- PowerShell — `$env:Path = "$PWD/target/release;$env:Path"`
- Bash — `export PATH="$PWD/target/release:$PATH"`

The remaining tutorials use the shorter `tn` spelling once it is available.

## Check the native environment

In development builds after v0.0.1, run `tn doctor --verbose` to locate
Clang and test the native headers and linker. The program is never run.
A missing `lldb-dap` only affects debugging. For scripts use `tn doctor --json`.
If the probe fails, follow the platform instructions above and retry from
the same terminal. Native tool failures now use E0702. E0803 describes a
possible use after move.

## Write and run a program

Open [hello.tn](../examples/hello.tn). Use a filename such as `hello.tn`:
module names must be valid identifiers, so `my-app.tn` is not suitable.

<!-- example: examples/hello.tn -->
```tn
// manual:no-gc
function main(): void {
    println("Hello, TypedNative!");
}
```

```sh
./target/release/tn run manual/examples/hello.tn
```

Expected output:

```text
Hello, TypedNative!
```

`function` declares a function, `main` is the entry point, and `void` means it
returns no value. `println` writes its argument followed by a newline. The comment
is a documentation-test marker; it does not change compiler behavior.

## Build an executable

```sh
./target/release/tn build -O2 manual/examples/hello.tn -o target/hello.exe
```

On Windows, run `./target/hello.exe`. On another supported host, choose an output
name such as `target/hello` and execute that file. `-O0` and `-O2` select optimization
levels; optimization never changes the program's ownership rules.

This program also supports the explicit no-GC mode:

```sh
./target/release/tn build --no-gc manual/examples/hello.tn -o target/hello_no_gc.exe
```

No-GC is a separate memory policy with restrictions. It is not a general-purpose
speed switch; read [memory modes](../05-ownership-memory.md) before using it for
larger programs.

## Diagnose the first error

| Symptom | Check |
|---|---|
| `tn` is not found | Use `./target/release/tn`, or add the driver directory to `PATH` |
| Clang or native linking fails | Confirm the native toolchain is installed and visible to the driver |
| `E4312` on a filename | Use an identifier-shaped stem such as `hello_world` |
| An `if` or `while` condition does not parse | Write parentheses: `if (ready) { ... }` |
| Output has no line break | `print` does not append one; `println` does |

## Continue learning

Continue with [functions and control flow](basics.md), then
[types and collections](types-and-collections.md), [ownership](ownership.md),
[modules](modules.md), [generics](generics.md), and [native values](native-values.md).
Keep the [language reference](../01-syntax.md) open for exact rules.
