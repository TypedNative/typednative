# TypedNative

[![Manual CI](https://github.com/TypedNative/typednative/actions/workflows/manual.yml/badge.svg?branch=main)](https://github.com/TypedNative/typednative/actions/workflows/manual.yml)
[![SDK v0.0.1 preview](.github/badges/preview.svg)](RELEASE_NOTES.md)
[![MIT OR Apache-2.0](.github/badges/license.svg)](#license)

TypedNative is a statically typed language that compiles to native executables
through LLVM. It combines TypeScript-inspired syntax with explicit ownership,
borrowed views and an optional garbage collector.

[Install the SDK](scripts/phase66/README.md) · [Build from source](manual/tutorials/getting-started.md) · [Language manual](manual/README.md) · [Examples](manual/examples/) · [Status and limitations](manual/10-status.md)

**v0.0.1 Developer Preview** targets Windows x64 and Linux x86-64 with
glibc. Follow the [SDK installation and release notes](RELEASE_NOTES.md)
to verify a signed download, create a project and run a test. The
[per-user installers](scripts/phase66/README.md) also support updates and
removal. APIs and ABI may change.

## Run your first program

The repository includes [hello.tn](manual/examples/hello.tn).

```tn
// manual:no-gc
function main(): void {
    println("Hello, TypedNative!");
}
```

The first line marks an example that also runs without GC. The compiler treats
it as a comment.

Install Git, Rust with Cargo, and LLVM with Clang. On Windows, use an x64
Visual Studio developer shell with the C++ build tools and Windows SDK.
On Linux, install the native linker and glibc development headers. Check the
[setup guide](manual/tutorials/getting-started.md) if a tool is missing.

From the repository root, run these commands in PowerShell or a Unix shell.

```sh
cargo build --locked --release -p driver --bin tn
./target/release/tn run manual/examples/hello.tn
```

Expected output

```text
Hello, TypedNative!
```

The executable is `target/release/tn.exe` on Windows and `target/release/tn`
on Linux. Add that directory to your shell's `PATH` to use the shorter commands
below. Keep Clang and your native linker available.

```sh
tn check manual/examples/hello.tn
tn build -O2 --no-gc manual/examples/hello.tn -o target/hello.exe
```

Run `./target/hello.exe` on Windows. On Linux, use `-o target/hello` and
run `./target/hello`. Omit `--no-gc` to use the default memory policy.
Some programs require the collector.

## Explore the language

| Goal | Start here |
| --- | --- |
| Understand moves, borrowing and cleanup | [Ownership tutorial](manual/tutorials/ownership.md) and [memory modes](manual/05-ownership-memory.md) |
| Work with arrays, structs and generics | [Types](manual/02-types.md) and [generics](manual/06-generics-meta.md) |
| Use vectors, matrices and SIMD | [Native values](manual/tutorials/native-values.md) |
| Explore async tasks, files, networking and data formats | [Standard library](manual/09-stdlib.md) |
| Organize a project and build packages | [Modules and tools](manual/07-modules-packages.md) |
| Call C or export a native library | [FFI](manual/11-ffi.md) and [public ABI](manual/08-public-abi.md) |
| Set up the language server and debugger | [VS Code extension](editors/vscode/README.md) |

## Contribute

Ask questions in [Discussions](https://github.com/TypedNative/typednative/discussions)
or [file an issue](https://github.com/TypedNative/typednative/issues/new/choose)
for a reproducible bug, a proposal or a documentation correction.

Start with the [contribution guide](CONTRIBUTING.md) for bug reports, tests
and pull requests. Use the [security policy](SECURITY.md) for suspected
vulnerabilities. The [workspace map](docs/PROJECT_STRUCTURE.md) and
[phase registry](docs/plans/README.md) explain the implementation.

## Preview versions

Release tags use `vMAJOR.MINOR.PATCH`. During the 0.x preview series, pin
the exact SDK version for reproducible builds. Even a patch can change
source compatibility, diagnostics, the ABI or the package format. The
manual on `main` follows development. Use the signed release assets and
their matching notes when reproducing an older build.

Read the [upgrade checklist](RELEASE_NOTES.md#update-or-remove) and
[known limitations](manual/10-status.md) before switching a project.

## Upgrading from TypeNative

The command `tn`, file extension `.tn` and environment variables `TN_*` are
unchanged. [SDK upgrades](scripts/phase64/README.md) support older installations.
New packages use `share/typednative`. For VS Code, install the renamed extension,
migrate `typenative.*` settings to `typednative.*` and update custom server paths
to `typednative-lsp`.

## License

Original TypedNative code is available under either the [MIT License](LICENSE-MIT)
or the [Apache License, Version 2.0](LICENSE-APACHE), at your option.
Third-party code and data retain their [own terms](THIRD_PARTY_NOTICES.md).
The SDK includes these documents under `share/typednative/licenses/`.
