# TypedNative manual

English tutorials and reference for TypedNative users. Markdown is the editable
source; the same pages generate a searchable HTML site for GitHub Pages.

- **New here?** [Install the SDK](tutorials/installation.md), [build from source](tutorials/installation.md#build-from-source), [contribute](../CONTRIBUTING.md) or [report a vulnerability](../SECURITY.md).
- **Start learning:** [Get started](tutorials/getting-started.md), then
  [functions](tutorials/basics.md), [types and collections](tutorials/types-and-collections.md),
  [ownership](tutorials/ownership.md), [modules](tutorials/modules.md),
  [generics](tutorials/generics.md), and [native values](tutorials/native-values.md).
- **Guided 13-lesson course:** [hello world through the public ABI](tutorial/README.md),
  with a complete program and expected output per lesson and its own
  [`verify.ps1`](tutorial/verify.ps1).
- **Look up a rule:** [Syntax](01-syntax.md), [types](02-types.md),
  [declarations and attributes](03-declarations.md), [expressions](04-expressions-control.md),
  [memory](05-ownership-memory.md), [generics and compile time](06-generics-meta.md),
  [modules and tools](07-modules-packages.md), [Public ABI](08-public-abi.md),
  [standard library](09-stdlib.md), [native FFI](11-ffi.md), and
  [compiler optimizations](12-optimizations.md).
- **Check support:** [Language status](10-status.md).
- **Build or contribute:** [HTML build, example checks and GitHub Pages](BUILDING.md).

The [HTML home page source](index.md) introduces both paths. Generated HTML goes
in `target/manual-site/`; it is not a second hand-maintained manual.

## Authority and examples

The [phase specifications](../docs/plans/README.md) and
[canonical design decisions](../docs/design/README.md) define the language.
This manual explains those rules and identifies current restrictions; a reference
example is not permission to change normative behavior.

Complete tutorial programs live in [examples](examples/), next to reviewed
`.expected` output. Tests compare their fenced Markdown source with the files,
build them at O0/O2, and check native exit status and exact stdout. Smaller
reference fragments illustrate a rule and are not all standalone executables.

```sh
cargo test -p driver --test manual_examples -- --nocapture
```

The DLL example is Windows-first. Explicitly marked programs are also checked
with `--no-gc`; that marker is a test instruction, not a language attribute.
