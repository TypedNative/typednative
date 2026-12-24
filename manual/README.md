# TypedNative manual

> **Research use only.** TypedNative is co-developed with AI. Its standard
> library has not had an independent external security audit. **Do not use
> in production.** Read the [security policy](../SECURITY.md).

English tutorials and reference for TypedNative users. Markdown is the editable
source; the same pages generate a searchable HTML site for GitHub Pages.

- **New here?** [Install v0.0.1](tutorials/installation.md#published-preview), [build from source](tutorials/installation.md#build-from-source), [contribute](../CONTRIBUTING.md) or [report a vulnerability](../SECURITY.md).
- **Start learning** with [your first project](tutorials/getting-started.md#published-preview).
- Follow the [13 lessons and six practice labs](tutorial/README.md).
- Prepare for the unpublished v0.0.2 preview with the [release notes](../RELEASE_NOTES.md), [installation guide](tutorials/installation.md#standalone-candidate), [migration guide](migration.md) and [VS Code setup](tutorials/installation.md#optional-vs-code-setup).
- [Create a project from a runnable example](projects/index.md) in the terminal or VS Code.
- [Browse the standard library API](api/index.md) in the generated manual.
- **Look up a rule:** [Syntax](01-syntax.md), [types](02-types.md),
  [declarations and attributes](03-declarations.md), [expressions](04-expressions-control.md),
  [memory](05-ownership-memory.md), [generics and compile time](06-generics-meta.md),
  [modules and tools](07-modules-packages.md), [Public ABI](08-public-abi.md),
  [standard library](09-stdlib.md), [native FFI](11-ffi.md), and
  [compiler optimizations](12-optimizations.md).
- **Check support:** [Language status](10-status.md).
- **Build or contribute:** [HTML build, example checks and GitHub Pages](BUILDING.md).

The [HTML home page source](index.md) links the course and the reference. Generated HTML goes
in `target/manual-site/`; it is not a second hand-maintained manual.

## Authority and examples

The [phase specifications](../docs/plans/README.md) and
[canonical design decisions](../docs/design/README.md) define the language.
This manual explains those rules and identifies current restrictions; a reference
example is not permission to change normative behavior.

The [lesson programs](tutorial/examples/hello.tn) live under `tutorial/examples/`.
See [course verification](BUILDING.md#verify-the-course) for the runner.

The labs and reference programs live in [examples](examples/), next to reviewed
`.expected` output. Tests compare their fenced Markdown source with the files,
build them at O0/O2, and check native exit status and exact stdout. Smaller
reference fragments illustrate a rule and are not all standalone executables.

```sh
cargo test -p driver --test manual_examples -- --nocapture
```

The DLL example is Windows-first. Explicitly marked programs are also checked
with `--no-gc`; that marker is a test instruction, not a language attribute.
