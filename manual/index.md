# TypedNative documentation

> **Research project co-developed with AI. Do not use in production.**
> TypedNative’s standard library has not undergone an independent external
> security audit. Use synthetic data for experiments. Read the
> [security policy](../SECURITY.md) and [known limitations](10-status.md).

Learn the language through runnable programs, then look up the rules you need.
TypedNative combines typed native code, explicit ownership and borrowed access,
with a hosted standard library and an LLVM backend.

[Install v0.0.1](tutorials/installation.md#published-preview){ .md-button .md-button--primary }
[First project](tutorials/getting-started.md#published-preview){ .md-button }
[Browse the reference](01-syntax.md){ .md-button }

## From installation to a working program

Use the [v0.0.1 SDK](tutorials/installation.md#published-preview) on Windows x64 or Linux x86-64
with glibc. In [your first project](tutorials/getting-started.md#published-preview) you will
edit a greeting, build an executable and run a test. Then follow the
[13 lessons and six practice labs](tutorial/README.md) at your own pace.

**Preparing for v0.0.2?** The [standalone SDK](tutorials/installation.md#standalone-candidate)
is still unpublished. Review the [draft release notes](../RELEASE_NOTES.md),
[upgrade and rollback steps](migration.md) and
[optional VS Code setup](tutorials/installation.md#optional-vs-code-setup).

## Choose a path

| I want to… | Read |
|---|---|
| Start from an existing project | [Examples and project templates](projects/index.md) |
| Learn by writing programs | [Learning path](tutorial/README.md) |
| Look up a library signature | [API reference](api/index.md) |
| Find syntax, types or control flow | [Syntax](01-syntax.md), [types](02-types.md), [expressions](04-expressions-control.md) |
| Understand ownership and memory | [Ownership lesson](tutorial/06-ownership.md), [memory reference](05-ownership-memory.md) |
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
