# 10 — Language status

**Research use only.** TypedNative is co-developed with AI. No independent
external audit has validated the security or correctness of its standard
library. **Do not use it in production.** See the [security policy](../SECURITY.md).

| Build | Scope |
| --- | --- |
| [Legacy v0.0.1](tutorials/installation.md#legacy-v001) | Windows x64 and Linux x86-64 with glibc. Requires native build tools and explicit source paths. See [release qualification](../docs/status/phase-65.md). |
| [Published v0.0.2](tutorials/installation.md#standalone-sdk) | Bundled toolchain, managed SDK, signature verification and optional VSIX. See [distribution checks](../docs/plans/phase-68-distribution.md) and [first-use checks](../docs/plans/phase-69-first-use.md). |

The [v0.0.2 release notes](../RELEASE_NOTES.md) cover platform limits.
See [migration and rollback](migration.md) if you already have v0.0.1.

Revision `acc2c14` passed [all 24 CI jobs](https://github.com/TypedNative/typednative/actions/runs/51630710962).
Two clean builds on one host produced eight identical unsigned files.
The installation rehearsal used disposable test keys. It covered a fresh
Windows profile on a developer machine and a clean Ubuntu guest. VS Code
1.151.1 ran the installed VSIX on both systems, including a native breakpoint
and inspection of scalar, struct and array values. Linux also used a simulated
CLI to check rejected installations. A clean Windows Server Core VM
passed two complete installation, migration and rollback runs with the
signed SDK. The [public verification record](../docs/status/phase-70-i6.md)
covers the 17 downloads, signatures, GitHub attestations and online
installation on Windows and Ubuntu.

The source of truth for each phase is its implementation-status banner, indexed
in [the phase registry](../docs/plans/README.md). Reproducible implementation gaps
are tracked in the [probe inventory](../docs/ledger/probes.tsv) and
[gap ledger](../docs/ledger/closed.tsv). These sources take precedence over old
survey labels in this manual.

## 10.1 Checked compiler cases

The following checks used the pre-export Windows x86-64 compiler.
They cover the specific examples linked below. The full probe suite has its
own [inventory](../docs/ledger/probes.tsv) and review cycle.

| Example | Observed behavior |
| --- | --- |
| [A41-15](../docs/ledger/probes/A41-15.tn) | `tn check` rejects moving the source of a borrowed view stored in a collection with `E1103`. Keep the source alive until the last use of the view. |
| [A54-19](../docs/ledger/probes/A54-19.tn) | The checker accepts `[7; N]` in a function with a const length parameter. |
| [PERF-OWNER-COPY-INDEX](../docs/ledger/probes/PERF-OWNER-COPY-INDEX.tn) | LLVM compiled the indexed fixed-array address inside a borrowed aggregate at `-O2`. |

Use identifier-shaped filenames for local copies of these probes.
Only check A41-15. It intentionally attempts an invalid access.

## 10.2 Fixed since the first survey

The original manual predates several implemented features. Current reference
chapters cover value-ending blocks, fixed-array iteration, executable `unknown`,
implicit exact numeric widening, structural reflection, Public ABI borrowing,
and explicit experimental/grouped attributes. Old survey IDs are historical;
use the current specifications and linked tests to assess a particular case.

A previously stated absence of hosted filesystem/process providers is obsolete.
See the [standard library reference](09-stdlib.md) for the actual provider surface
and target restrictions. Committed main adds project/named scope opening on
Windows/Linux and build-only executable/resource installation ([Phase 44 rev 37](../docs/plans/phase-44-build-packages.md#P44.26.1),
[Phase 51 rev 35](../docs/plans/phase-51-os-filesystem-process-library.md#P51.2.21.u1)).
Annotated `let` conversion from builtin `string` to owned `String` and exact
`String.with_capacity` are also implemented; [9.4](09-stdlib.md#94-alloc-the-heap)
records the conversion-site and no-GC temporary limits. `build generator` is retired; see
[modules and packages](07-modules-packages.md) for supported mechanisms.

## 10.3 Area matrix

A phase marked Partial can contain substantial supported functionality. It does
not mean every declaration in that phase is experimental, nor that the whole
phase is complete.

| Area | User-facing entry point | Boundary to keep in mind |
|---|---|---|
| Syntax, values and control flow | [Syntax](01-syntax.md), [types](02-types.md), [expressions](04-expressions-control.md) | Exact type, conversion and pattern rules still apply |
| Ownership and storage | [Memory](05-ownership-memory.md) | Copying handles, owned payloads and borrowed views have different contracts |
| Generic and compile-time code | [Generics](06-generics-meta.md) | Structural operations have concrete domain and side-effect restrictions |
| Native vectors, matrices and SIMD | [Native-values tutorial](tutorials/native-values.md) | Logical shape, physical layout and target feature requirements differ |
| Modules and hosted libraries | [Modules](07-modules-packages.md), [stdlib](09-stdlib.md) | Platform providers and freestanding availability are explicit |
| C/native interoperation | [FFI](11-ffi.md), [Public ABI](08-public-abi.md) | `extern(C)`, `extern(native)` and Public ABI are separate contracts |
| Optimization | [Optimization reference](12-optimizations.md), [Phase 57](../docs/plans/phase-57-compiler-optimizations.md) | Some bounded families are active; experimental transforms remain opt-in |
| Backend | [Backend strategy](../docs/design/backend-strategy.md) | LLVM is the development backend; C is frozen |

## 10.4 Deferrals

Consult the owning specification before treating a proposed feature as available.
In particular, the optimization work does not promise universal owner-return
slots, alias-free owner reclamation, arbitrary slice vectorization, or a complete
MLIR pipeline. Research prototypes are not compiler features.

The [optimization work queue](../docs/status/phase-57.md) separates shipped,
experimental, rejected and proposed work. Public-library unloading/hot reload and
unwinding also require their own contracts; do not infer support from an adjacent
feature or a reserved ABI field.

## 10.5 Manual coverage

The manual contains seven short site tutorials, the longer 13-lesson guided
course, and twelve numbered reference/status chapters, including dedicated FFI
and optimization pages. Markdown remains the source for both GitHub reading and
generated HTML.

The [13-lesson course](tutorial/README.md) pairs each lesson with a complete
program and its expected output; its [`verify.ps1`](tutorial/verify.ps1) builds
and runs the examples, the native tests and a package. The shorter site
tutorials above remain the reference tour for the rewritten chapters.

Complete tutorial programs are bound to compiled fixtures. Reference fragments
can be partial declarations, diagnostics or deliberately invalid examples; they
are not advertised as independently executed programs.

```sh
cargo test --locked --release -p driver --test manual_examples -- --nocapture
```

See [Building and contributing](BUILDING.md) for site/link checks and the
Windows-specific DLL example limit. There is no new compiler throughput claim
from this documentation rewrite.
