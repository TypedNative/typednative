# TypedNative

> [!WARNING]
> **TypedNative is a research project co-developed with AI. Do not use it in production.**
>
> No independent external auditor has assessed the security or correctness of
> TypedNative’s standard library or its integration with third-party libraries.
> This includes cryptography, TLS and networking. Use the project for learning
> and experimentation with synthetic data. Keep real credentials, private keys
> and sensitive data out of experiments.
>
> See the [security policy](SECURITY.md) for the scope of testing and how to report a vulnerability privately.

[![Manual CI](https://github.com/TypedNative/typednative/actions/workflows/manual.yml/badge.svg?branch=main)](https://github.com/TypedNative/typednative/actions/workflows/manual.yml)
[![SDK v0.0.2 preview](.github/badges/preview.svg)](https://github.com/TypedNative/typednative/releases/tag/v0.0.2)
[![MIT OR Apache-2.0](.github/badges/license.svg)](#license)

TypedNative is a statically typed language that compiles to native executables
through LLVM. It combines TypeScript-inspired syntax with explicit ownership,
borrowed views and an optional garbage collector.

[Install v0.0.2](#install-the-sdk) · [First project](manual/tutorials/getting-started.md#standalone-first-run) · [Learning path](manual/tutorial/README.md) · [Online manual](https://typednative.github.io/typednative/) · [Example projects](manual/projects/index.md) · [Code samples](manual/examples/) · [Known limitations](manual/10-status.md)

## Install the SDK

[**TypedNative v0.0.2 Developer Preview**](https://github.com/TypedNative/typednative/releases/tag/v0.0.2)
bundles a native toolchain for ordinary executables. You can start without
installing Rust, Python, Visual Studio or a system C compiler.
GitHub Releases is the only distribution channel.

| Platform | Installer | Signature |
| --- | --- | --- |
| Windows x64 | [Download EXE](https://github.com/TypedNative/typednative/releases/download/v0.0.2/tn-sdk-0.0.2-windows-x64.exe) | [Windows .minisig](https://github.com/TypedNative/typednative/releases/download/v0.0.2/tn-sdk-0.0.2-windows-x64.exe.minisig) |
| Linux x86-64, glibc 2.28+ | [Download installer](https://github.com/TypedNative/typednative/releases/download/v0.0.2/tn-sdk-0.0.2-linux-x64) | [Linux .minisig](https://github.com/TypedNative/typednative/releases/download/v0.0.2/tn-sdk-0.0.2-linux-x64.minisig) |

1. Download both files for your platform. Keep their original names.
2. [Verify the installer](https://typednative.github.io/typednative/verify.html)
   by selecting both files, or [use Minisign](manual/tutorials/installation.md#verify-the-download).
   Stop if verification fails.
3. On Windows, double-click the verified installer and open a new terminal.
   On Linux, run the following commands in the download directory.

```sh
chmod +x tn-sdk-0.0.2-linux-x64
./tn-sdk-0.0.2-linux-x64 install --version v0.0.2
. ~/.profile
```

For VS Code, run `tn sdk vscode` after installation or
[use the signed VSIX](manual/tutorials/installation.md#optional-vs-code-setup).
For offline use, follow the [offline setup guide](manual/tutorials/installation.md#offline-setup).

Already on v0.0.1? Read the [release notes](RELEASE_NOTES.md) and
[migration guide](manual/migration.md) before switching projects.

## Run your first program

In a writable workspace with no existing `hello` directory, run these
commands in PowerShell or a Linux shell.

```sh
tn --version
tn doctor
tn init hello
cd hello
tn check
tn run
tn test
tn build -O2
```

Expect `tn 0.0.2`, `Hello, TypedNative` and one passing test. Now replace `src/main.tn` with
[this example](manual/examples/hello.tn) and run `tn run` again.
The new output ends in an exclamation mark.

```tn
// manual:no-gc
function main(): void {
    println("Hello, TypedNative!");
}
```

The first line is a comment used by the manual tests. Continue with
[building an executable and writing a test](manual/tutorials/getting-started.md#build-an-executable).

For the older compiler, use the [v0.0.1 walkthrough](manual/tutorials/getting-started.md#legacy-v001).

## Explore the language

| Goal | Start here |
| --- | --- |
| Understand moves, borrowing and cleanup | [Ownership lesson](manual/tutorial/06-ownership.md) and [memory modes](manual/05-ownership-memory.md) |
| Work with arrays, structs and generics | [Types](manual/02-types.md) and [generics](manual/06-generics-meta.md) |
| Use vectors, matrices and SIMD | [Native values](manual/tutorials/native-values.md) |
| Explore async tasks, files, networking and data formats | [Standard library](manual/09-stdlib.md) |
| Organize a project and build packages | [Modules and tools](manual/07-modules-packages.md) |
| Call C or export a native library | [FFI](manual/11-ffi.md) and [public ABI](manual/08-public-abi.md) |
| Set up the language server and debugger | [Install the VSIX with its bundled language server](editors/vscode/README.md#install-a-vsix) |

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

Read the [upgrade and rollback guide](manual/migration.md) and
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
