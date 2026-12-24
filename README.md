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
[![SDK v0.0.1 preview](.github/badges/preview.svg)](RELEASE_NOTES.md#typednative-v001-developer-preview)
[![MIT OR Apache-2.0](.github/badges/license.svg)](#license)

TypedNative is a statically typed language that compiles to native executables
through LLVM. It combines TypeScript-inspired syntax with explicit ownership,
borrowed views and an optional garbage collector.

[Install v0.0.1](manual/tutorials/installation.md#published-preview) · [First project](manual/tutorials/getting-started.md#published-preview) · [Learning path](manual/tutorial/README.md) · [Online manual](https://typednative.github.io/typednative/) · [Example projects](manual/projects/index.md) · [Code samples](manual/examples/) · [Known limitations](manual/10-status.md)

## Choose your SDK

[GitHub Releases](https://github.com/TypedNative/typednative/releases) is
the only distribution channel. The public preview is **v0.0.1**. The
**v0.0.2 research preview is unpublished**. Read the [draft release notes](RELEASE_NOTES.md)
and [migration guide](manual/migration.md) before switching an existing project.

| Version | How to get started |
| --- | --- |
| [v0.0.1 Developer Preview](#install-the-sdk) | Verify and extract the signed SDK archive. Use Clang, a native linker and explicit source paths. |
| [v0.0.2 candidate](manual/tutorials/installation.md#standalone-candidate) | The standalone SDK bundles the native toolchain, OpenSSL and DNS support. Windows setup offers the optional VS Code extension. On either platform, the new manager can verify and install it with [`tn sdk vscode`](manual/tutorials/installation.md#optional-vs-code-setup). |

The candidate targets Windows x64 and Linux x86-64 with glibc 2.28+.
Its installer and matching VSIX are separate release assets. The
[offline verifier](manual/tutorials/installation.md#verify-the-download)
checks their signatures. A valid signature confirms the origin and integrity
of the signed files. It cannot establish that the code is safe.

## Install the SDK

[**v0.0.1 Developer Preview**](https://github.com/TypedNative/typednative/releases/tag/v0.0.1)
ships prebuilt compilers for Windows x64 and Linux x86-64 with glibc.
For this older preview you need Clang and a native linker to run programs. Rust is only needed
to [build the compiler from source](manual/tutorials/installation.md#build-from-source).

| Platform | Native build tools | Signed SDK |
| --- | --- | --- |
| Windows x64 | LLVM with Clang, MSVC C++ tools and Windows SDK | [Windows archive](https://github.com/TypedNative/typednative/releases/download/v0.0.1/tn-0.0.1-x86_64-pc-windows-msvc.tar) |
| Linux x86-64 | Clang, system linker and glibc headers | [Linux archive](https://github.com/TypedNative/typednative/releases/download/v0.0.1/tn-0.0.1-x86_64-unknown-linux-gnu.tar) |

**Have an archive?** Follow the [signature and extraction instructions](RELEASE_NOTES.md#verify-before-extracting)
before running the compiler. Keep `bin` and `share` together.

**Want managed updates?** The native `tn-sdk` installer verifies the SDK
and signed Git tag itself. The v0.0.1 release predates this installer.
From a trusted current checkout, [build the manager once](manual/tutorials/installation.md#per-user-installer)
or place a trusted manager binary beside the scripts. Then run

- Windows, x64 Developer PowerShell — `.\install.ps1 install --version v0.0.1`
- Linux — `sh install.sh install --version v0.0.1`

Open a new developer terminal on Windows or run `. ~/.profile` on Linux.
See [installation and troubleshooting](manual/tutorials/installation.md)
for PATH settings, offline use and removal.

## Run your first program

In a writable workspace with no existing `hello` directory, run these
commands in PowerShell or a Linux shell.

```sh
tn --version
tn init hello
cd hello
tn check src/main.tn
tn run src/main.tn
```

Expect `tn 0.0.1` and `Hello, TypedNative`. Now replace `src/main.tn` with
[this example](manual/examples/hello.tn) and run `tn run src/main.tn` again.
The new output ends in an exclamation mark.

```tn
// manual:no-gc
function main(): void {
    println("Hello, TypedNative!");
}
```

The first line is a comment used by the manual tests. Continue with
[building an executable and writing a test](manual/tutorials/getting-started.md#build-an-executable).

**Version note.** Use explicit source paths with v0.0.1. The v0.0.2
standalone SDK adds `tn doctor`, package shortcuts such as `tn run`
and an initial test. Installing v0.0.1 from this checkout still installs
the released compiler.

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
