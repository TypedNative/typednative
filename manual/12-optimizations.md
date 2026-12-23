# 12 — Compiler optimizations

Choose an optimization level, inspect the work the compiler actually emits, and enable bounded experiments only where their tradeoffs fit your program. Optimization preserves the language's defined behavior; it is not a speed guarantee and does not relax ownership, bounds, floating-point or ABI rules.

Authority: [Phase 57](../docs/plans/phase-57-compiler-optimizations.md) is a **revision 1 draft inventory**, implementation Partial. It registers six existing work areas and future work; it does not add a compiler pass, source syntax or new semantic permissions. The frozen owners remain [Phase 15](../docs/plans/phase-15-storage-analysis.md), [23](../docs/plans/phase-23-advanced-alias-analysis.md), [29](../docs/plans/phase-29-tooling-optimization-mlir.md), [32](../docs/plans/phase-32-alignment-repr-attributes.md) and [34](../docs/plans/phase-34-autovec-advanced-simd.md). [Phase 57 status](../docs/status/phase-57.md) distinguishes adopted, experimental, rejected and proposed approaches.

## 12.1 Build levels and target selection

```powershell
tn build app.tn -O0 -o app-debug.exe
tn build app.tn -O2 -o app-optimized.exe
tn build app.tn -O2 --target-cpu native -o app-native.exe
```

LLVM is the default development backend; `-O0` is the CLI default. `-O1` is also accepted. `-O2` enables the backend's optimized path, including ordinary LLVM optimization. An O0 build is not a promise of a literal source-to-instruction translation. O0 and O2 must retain the same defined observable behavior.

`--target-triple`, `--target-cpu` and repeatable `--target-feature` control the selected machine. `native` targets the build machine's CPU and can reduce portability; choose an explicit deployment baseline when distributing binaries. Target selection does not itself grant fast-math or authorize changing reduction order. Follow [Phase 33](../docs/plans/phase-33-target-features-fp.md) for explicit FP/feature permissions.

LLVM is the only backend for new optimization development. The C backend is frozen and may diverge; matching its output is not the definition of optimization correctness. Compiler implementation profiling and your program's native execution time are separate measurements.

### Choosing the native compiler (development builds)

`tn build`, `tn run` and `tn doctor` accept `--toolchain clang|zig|llvm-mingw`.
The flag overrides `TN_TOOLCHAIN`. The default is Clang on PATH.
Use the same selection when diagnosing a build.

```sh
tn doctor --toolchain zig --json
tn build app.tn --toolchain zig -O2
tn run app.tn --toolchain zig
```

For Zig cc, put `zig` on PATH or set `TN_ZIG` to its absolute executable
path. For LLVM-MinGW, use `x86_64-w64-mingw32-clang` on PATH or set
`TN_LLVM_MINGW` to that executable's absolute path. A missing selection fails
without retrying with another compiler. These tools are separate downloads.

On Windows, after an explicit `TN_LLVM_MINGW` override, the development
compiler checks `native/windows-gnu` beside its own executable before PATH.
Use the [local companion package](../docs/status/phase-67.md#i4-windows-gnu-companion)
only in a separate test SDK. The default remains Clang. The local archive
is unsigned and is not part of the published SDK.

The experimental drivers target x86-64 Windows GNU, and Zig also targets
x86-64 Linux GNU and musl. Zig defaults to the host platform. For example,
to build for Linux from Windows use

```sh
tn build app.tn --toolchain zig --target-triple x86_64-unknown-linux-gnu -o app-gnu
tn build app.tn --toolchain zig --target-triple x86_64-unknown-linux-musl -o app-musl
```

The GNU build targets glibc 2.28 or newer. The musl build needs the
x86-64 musl loader at /lib/ld-musl-x86_64.so.1. Keep native libraries
for these ABIs separate. On Linux, specify
`--target-triple x86_64-w64-windows-gnu` to cross-build with LLVM-MinGW.
Use `build` for a foreign OS. Keep `--toolchain clang` for MSVC, shared
libraries, package C libraries and the TLS, crypto and c-ares providers.
Windows GNU and MSVC libraries are not interchangeable by default.

## 12.2 Six implemented families, with bounded eligibility

The `O1`…`O6` names below identify Phase 57 work areas, **not** command-line optimization levels or attributes.

| Family | What a user can observe | Current boundary |
|---|---|---|
| O1 — Bounds | Fewer redundant checks when the same sequence/index remains proven valid | Canonical signed/unsigned addressing fixes are ordinary behavior; additional cross-statement/call check reuse is experimental |
| O2 — Effects | Known read/write/storage effects let consumers preserve facts across eligible calls | Canonical conservative analysis is active; unknown/indirect/opaque calls and mutations still invalidate facts as required |
| O3 — Vectorization | Proven independent static loops may use vectors; selected dynamic loops may get a guarded fast path | Strict order/trap rules, narrow float helpers, bounds and alias proofs; dynamic path is opt-in with checked fallback |
| O4 — Aggregate construction/copies | Some fixed/native Copy and bounded Array/POD returns avoid temporary storage/copies | Private owner destination construction is opt-in; arbitrary nested owners, custom Drop, escapes and partial construction are not covered |
| O5 — Native vec/mat/SIMD values | Bounded broadcasts and named value returns avoid demonstrated materialization costs | Ordinary bounded lowering/storage decisions; exposed addresses or ineligible helpers retain original storage |
| O6 — Small calls | Some residual single-use scalar helper bodies can disappear from the linked executable | Bounded internalization under LLVM's existing cost model; measured adoption is **code size**, with no consistent throughput gain |

Every family has implementations; none is a promise to optimize every legal program. The Phase 29 banner remains Deferred for its broader work despite the implemented narrow O6 rule. MLIR is not a production dependency introduced by this inventory.

For O6, selection requires an exact scalar helper instance with one static direct call and no other module references. O0, shared, readable-debug and ineligible helpers retain their original path. The rule changes linkage; it does not clone functions or force inlining. Code-size evidence cannot establish throughput improvement. See [small-call delivery](../docs/status/small-call-specialization-delivery.md) and [tests](../crates/driver/tests/small_calls.rs).

## 12.3 Select experimental optimizations

Two names are supported on functions and methods:

```tn
@experimental_opt(dynamic_loop)
function update(write dst: Slice<f32>, read src: Slice<f32>, read n: usize): void {
    let i: usize = 0;
    while (i < n) {
        dst[i] = src[i] * 2.0 + 1.0;
        i = i + 1;
    }
}
```

`dynamic_loop` selects loops **inside the annotated definition and its instances**. It does not force a loop to vectorize. `owner_return_slots` selects **callers** for private destination construction; annotating a factory does not opt in unmarked callers.

```tn
@experimental_opt(owner_return_slots)
function main(): void {
    // Eligible owner-return calls in this body may use a private destination.
}
```

Options can be combined as `@experimental_opt(dynamic_loop, owner_return_slots)`. `@group_attr(@experimental_opt(dynamic_loop))` is supported attribute composition, not another optimizer. Unknown options, repeats and invalid placement give `E3211`; malformed/empty groups give `E3212`. [Phase 32 §5.9](../docs/plans/phase-32-alignment-repr-attributes.md) owns this syntax.

| Mode | Selection |
|---|---|
| No override, unannotated source | Dynamic-loop and private owner-slot experiments off |
| No override, supported annotation | Only selected definitions/callers considered |
| `TN_EXPERIMENTAL_DYNAMIC_LOOPS=1` | Globally consider dynamic-loop candidates |
| `TN_EXPERIMENTAL_OWNER_SLOTS=1` | Globally consider owner-slot callers |
| Either corresponding variable `=0` | Disable that feature, including annotations |
| `TN_EXPERIMENTAL_BOUNDS_CHECKS=1` | Enable additional repeated-check reuse; no source selector is defined for it |

Unset overrides restore annotation-based selection. These are implementation experiment controls, not a stable promise of long-term defaults. Eligibility checks still apply: the dynamic and private owner-slot emitters are bounded LLVM x86-64 executable experiments; shared/debug/unsupported profiles retain the original path. The build cache distinguishes effective modes.

```powershell
$env:TN_EXPERIMENTAL_BOUNDS_CHECKS = "1"
tn build app.tn -O2 -o app-bounds.exe
Remove-Item Env:TN_EXPERIMENTAL_BOUNDS_CHECKS
```

This shell example assumes the variable was initially unset; restore a prior value if your environment already configured it. Tests: [dynamic annotation](../tests/attributes/experimental_dynamic.tn), [owner caller annotation](../tests/attributes/experimental_owner_slots.tn), [invalid options](../tests/attributes/experimental_unknown_e3211.tn).

## 12.4 Dynamic loops and owner returns: what remains checked

The dynamic loop experiment targets bounded pointwise f32/f64 Slice families with stable lengths/counts, independent iterations and supported nontrapping float helpers. Runtime guards establish length, overflow and relevant payload/header non-overlap conditions. Only a successful guard reaches the fast copy; failure or uncertainty executes the original checked scalar loop, preserving order, partial writes and traps. Zero/one-count routing is also bounded; it is not a general constant-specialization facility.

A failed profitability/proof test is a normal optimization outcome, not a new source error. There is no general bounds-disable switch here, and no automatic reduction reassociation/FMA permission. Small inputs and overlap/fallback workloads can lose time because of guard overhead; this is one reason the dynamic experiment remains off by default.

Private owner slots preserve original public/native value-return ABIs and use an internal destination clone only after lifetime/layout/construction proofs succeed. Current scope includes bounded scalar/Array/POD owners and exactly two concrete positive scalar-array dimensions under the existing 64 KiB size limit and layout proofs; it does not encompass arbitrary nested aggregates. GC roots, move flags, initialization, overwrite and Drop stay intact. Destination placement does not imply a new allocator, early free or ownership policy.

Details and native regression evidence: [Phase 34 §5.4](../docs/plans/phase-34-autovec-advanced-simd.md), [Phase 15 §5.1d](../docs/plans/phase-15-storage-analysis.md), [dynamic tests](../crates/driver/tests/dynamic_loops.rs), [owner destination tests](../crates/driver/tests/owner_destination_codegen.rs), [general optimization tests](../crates/driver/tests/general_optimizations.rs).

## 12.5 Write useful contracts without inventing attributes

`read`, `write` and `move` are access modifiers in code. Use them to express actual borrowing/mutation/transfer, not as optimizer hints. A `read` pointer or handle does not prove its backing storage cannot change, that it is unaliased, or that a foreign callee will not retain it. Effects are inferred and propagated conservatively under [Phase 23](../docs/plans/phase-23-advanced-alias-analysis.md).

“Readonly”, “pure”, “nontrapping” and “non-exposing” in optimization reports describe distinct proofs. They are not new `@pure`, `@readonly` or `@noalias` declarations offered by this chapter. An effect summary alone does not prove exclusivity or authorize removing all checks. Foreign calls retain conservative effects; `trusted` localizes raw proof obligations and is not a performance bypass.

Use documented FP permissions only when your numerical contract allows them. `-O2` alone does not permit changing strict reduction order, dropping integer/bounds traps, moving Drop earlier, or hiding an invalid borrow behind GC fallback. Safe source remains subject to the same semantic diagnostics at every optimization level.

## 12.6 Inspect a missed optimization

```powershell
tn check app.tn --emit-loops
tn check app.tn --emit-alias
tn check app.tn --explain-memory
tn check app.tn --emit-mir
tn build app.tn -O2 --emit-llvm
```

Use the loop verdict to locate a candidate, effect output to understand calls, and storage explanation to see placement. Generated IR contains compiler names, guard branches, private helpers and stack slots that are implementation details; their mere presence is not evidence that the timed path executes them. Inspect optimized/native code before concluding a copy, call or allocation remains. IR spelling and private helper names are not a source compatibility contract.

Record the source, compiler revision, target, optimization level, GC/no-GC mode and experiment selection when reporting a missed optimization. Include the expected value/trap/cleanup behavior and an isolated reproducer. No new Phase 57 diagnostic/remark surface is promised. [CLI source](../crates/driver/src/cli.rs) defines inspection arguments.

## 12.7 Measure the benefit you need

Use the same source and target settings for paired builds. Check outputs, counts, FP bits and cleanup where relevant before timing; keep warmup, input construction, measurement and result validation distinct. `core.mem.black_box` and the implemented `std.time.bench` can help keep work observable, but do not validate the workload for you ([9](09-stdlib.md)).

Measure native runtime, linked code size and compiler build time separately. Retain unfavorable small-input/fallback results. A smaller helper body is not proof of a faster hot loop; a debug-built compiler's timing is not a release compiler throughput claim; allocation counters cover their documented runtime domain rather than every OS allocation. Do not transfer a historical benchmark ratio to a new workload or multiply ratios across unrelated studies.

The current [Phase 57 evidence inventory](../docs/status/phase-57.md) records bounded benefits and retained costs. Rejected outlined short-loop prototypes, broader guard pruning and general owner deallocation remain separate research/proposals. Default promotion of bounds, dynamic loops or private owner slots requires its own decision. No experiment here promises an ECS speedup, universal vectorization, a new GC policy or unrestricted specialization.
