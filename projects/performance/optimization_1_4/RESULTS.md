# Optimization 1–4 production evidence

Raw evidence: `projects\performance\optimization_1_4\target\final_52085`.

The retained runs use actual TypedNative compiler output. Setup and every-field verification are outside each kernel interval. Stock binaries remove allocation counter calls; separate counted binaries retain them. No C/Rust comparison is claimed by this focused TN baseline/candidate suite.

## Measured stages 1–4

Completed corrected candidate `52085…`; the `5905…` preparation is archived separately and contributes no candidate timing samples. The unchanged baseline is reused byte for byte. Ratios below are baseline/candidate median time; values greater than one mean a shorter candidate interval.

| Stage | Native O2 kernel | GC ratio | No-GC ratio |
|---|---|---:|---:|
| 1 | vec4_factory | 258.583× | 53.989× |
| 2 | simd4 | 2.834× | 3.462× |
| 2 | simd8 | 2.803× | 2.979× |
| 3 | fresh_f32 | 4.608× | 4.570× |
| 3 | bounded_length | 4.547× | 5.252× |
| 4 | fixed_f64 | 2.029× | 2.248× |
| 4 | nonzero_f64 | 1.878× | 1.990× |
| 4 | bounded_capacity | 4.826× | 6.132× |

**Stage 1 allocation result: 262144 → 0** for 4096 × 64 factory calls in all four O2 profile/memory combinations. Baseline no-GC frees 262144; candidate allocates/frees zero in the interval. Setup construction is excluded. Stage 2 retains actual production guards and explicit SIMD instructions. Stages 3–4 have vector arithmetic in optimized TN IR; `integer_copy` is functional/IR-only and has no throughput headline.

**Control regressions are retained prominently.** Generic O2 `library_unknown` is 0.955× GC / 0.931× no-GC. Its loops remain Skip; these samples show a slowdown, not a neutral control. Controls move in both directions:

| Control | Generic GC | Generic no-GC | Native GC | Native no-GC |
|---|---:|---:|---:|---:|
| library_unknown | 0.955× | 0.931× | 0.935× | 0.961× |
| inline_control | 1.042× | 1.356× | 1.040× | 0.989× |
| scalar_slice | 1.006× | 1.020× | 1.109× | 1.117× |

The generic no-GC inline control is 1.356× on an approximately 0.14–0.20 ms median interval. Short-interval variation is visible; there is **no confident performance-neutrality claim** and no additional trial or causal diagnosis. The large kernel gains are specific to these fixtures, not an application-wide speedup. Complete per-case medians and min/max are retained in `summary.json`; the full table below includes regressions.

## Exact validation and measurement counts

- 24 stock configurations and 16 separate counted configurations.
- 2424 preparation executions, 192 counted executions, 2 rejected wrong-field controls.
- 1536 stock samples: 1408 reportable plus 128 integer-copy diagnostics; 192 warmup executions.
- 16 samples per compiler/case in eight consecutive balanced ABBA blocks.
- Compiler/source/artifact hashes validated before and after timing; parent independently verified all 159 retained preparation artifact hashes, sample oracles, ABBA ordering and recomputed medians.
- Parent final gates: nextest 2301/2301, directive corpus 2294/2294; build/check/clippy/fmt/doctest/frozen-C/status/gaps passed.

## baseline

Compiler: `reports\optimization-1-4\tn-baseline.exe`; SHA256 `8d0c046774ce6c97864b165501b33bd06d9f76e23ca0ce22d449c5f7e073ddce`.

**1212 functional executions**, **4199244 field comparisons**; generic O0/O2/native O2, GC/no-GC. Fresh slices have 4096 explicit literal elements; fixed arrays use `[T;4096]`. Constant-length kernels ignore `n`; the runtime-bound kernels and library control exercise all requested lengths.

Wrong-field negative control: exit `3221226505`; `native field mismatch: 2 != 1`.

| Build | TN function | Enabled loops | Vector f32 add/mul | Vector f64 add/mul | i32 vector load/store | memcpy | Scalar barriers | Raw external/internal range calls |
|---|---|---|---|---|---|---:|---:|---|
| native_generic_O2_gc | factory | [] | 1/1 | 0/0 | 0/0 | 0 | 0 | 0/0 |
| native_generic_O2_gc | vector4 | [False, False, False, False, False, False, False, False, False] | 11/11 | 0/0 | 0/0 | 0 | 0 | 0/0 |
| native_generic_O2_gc | scalars | [False, False, False, False, False, False] | 2/2 | 0/0 | 0/0 | 0 | 0 | 6/0 |
| native_generic_O2_nogc | factory | [] | 1/1 | 0/0 | 0/0 | 0 | 0 | 0/0 |
| native_generic_O2_nogc | vector4 | [False, False, False, False, False, False, False, False, False] | 11/11 | 0/0 | 0/0 | 0 | 0 | 0/0 |
| native_generic_O2_nogc | scalars | [False, False, False, False, False, False] | 2/2 | 0/0 | 0/0 | 0 | 0 | 6/0 |
| native_native_O2_gc | factory | [] | 1/1 | 0/0 | 0/0 | 0 | 0 | 0/0 |
| native_native_O2_gc | vector4 | [False, False, False, False, False, False, False, False, False] | 11/11 | 0/0 | 0/0 | 0 | 0 | 0/0 |
| native_native_O2_gc | scalars | [False, False, False, False, False, False] | 2/2 | 0/0 | 0/0 | 0 | 0 | 6/0 |
| native_native_O2_nogc | factory | [] | 1/1 | 0/0 | 0/0 | 0 | 0 | 0/0 |
| native_native_O2_nogc | vector4 | [False, False, False, False, False, False, False, False, False] | 11/11 | 0/0 | 0/0 | 0 | 0 | 0/0 |
| native_native_O2_nogc | scalars | [False, False, False, False, False, False] | 2/2 | 0/0 | 0/0 | 0 | 0 | 6/0 |
| loops_generic_O2_gc | fixed_f64 | [False, False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_generic_O2_gc | integer_copy | [False, False, False, False] | 0/0 | 0/0 | 0/0 | 1 | 2 | 0/0 |
| loops_generic_O2_gc | nonzero_f64 | [False, False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_generic_O2_gc | fresh_f32 | [False, False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_generic_O2_gc | bounded_capacity | [False, False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_generic_O2_gc | bounded_length | [False, False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_generic_O2_gc | unknown_view | [False] | 0/0 | 0/0 | 0/0 | 0 | 0 | 0/0 |
| loops_generic_O2_gc | library_unknown | [False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_generic_O2_nogc | fixed_f64 | [False, False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_generic_O2_nogc | integer_copy | [False, False, False, False] | 0/0 | 0/0 | 0/0 | 1 | 2 | 0/0 |
| loops_generic_O2_nogc | nonzero_f64 | [False, False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_generic_O2_nogc | fresh_f32 | [False, False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_generic_O2_nogc | bounded_capacity | [False, False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_generic_O2_nogc | bounded_length | [False, False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_generic_O2_nogc | unknown_view | [False] | 0/0 | 0/0 | 0/0 | 0 | 0 | 0/0 |
| loops_generic_O2_nogc | library_unknown | [False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_native_O2_gc | fixed_f64 | [False, False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_native_O2_gc | integer_copy | [False, False, False, False] | 0/0 | 0/0 | 0/0 | 1 | 2 | 0/0 |
| loops_native_O2_gc | nonzero_f64 | [False, False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_native_O2_gc | fresh_f32 | [False, False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_native_O2_gc | bounded_capacity | [False, False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_native_O2_gc | bounded_length | [False, False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_native_O2_gc | unknown_view | [False] | 0/0 | 0/0 | 0/0 | 0 | 0 | 0/0 |
| loops_native_O2_gc | library_unknown | [False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_native_O2_nogc | fixed_f64 | [False, False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_native_O2_nogc | integer_copy | [False, False, False, False] | 0/0 | 0/0 | 0/0 | 1 | 2 | 0/0 |
| loops_native_O2_nogc | nonzero_f64 | [False, False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_native_O2_nogc | fresh_f32 | [False, False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_native_O2_nogc | bounded_capacity | [False, False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_native_O2_nogc | bounded_length | [False, False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_native_O2_nogc | unknown_view | [False] | 0/0 | 0/0 | 0/0 | 0 | 0 | 0/0 |
| loops_native_O2_nogc | library_unknown | [False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |

Vector counts describe the optimized function; copy loops may become `llvm.memcpy` instead of explicit vector loads. Raw/optimized IR and actual TN executables are retained; native-data assembly is retained separately. Duplicate generated-kernel assembly was omitted for the corrected candidate per parent instruction. Initialization and audit loops also appear in metadata, so the complete per-function gate list is shown.

**96 separate allocation-counter executions**.

| Build | Factory n × rounds | Allocations | Frees |
|---|---:|---:|---:|
| native_generic_O2_gc | 4096 × 64 | 262144 | 0 |
| native_generic_O2_nogc | 4096 × 64 | 262144 | 262144 |
| native_native_O2_gc | 4096 × 64 | 262144 | 0 |
| native_native_O2_nogc | 4096 × 64 | 262144 | 262144 |

## candidate

Compiler: `reports\optimization-1-4\tn-final.exe`; SHA256 `52085ee6de1a09d441d863cf1cd730fd8c6a11dd5a8d773da8d61506646904b0`.

**1212 functional executions**, **4199244 field comparisons**; generic O0/O2/native O2, GC/no-GC. Fresh slices have 4096 explicit literal elements; fixed arrays use `[T;4096]`. Constant-length kernels ignore `n`; the runtime-bound kernels and library control exercise all requested lengths.

Wrong-field negative control: exit `3221226505`; `native field mismatch: 2 != 1`.

| Build | TN function | Enabled loops | Vector f32 add/mul | Vector f64 add/mul | i32 vector load/store | memcpy | Scalar barriers | Raw external/internal range calls |
|---|---|---|---|---|---|---:|---:|---|
| native_generic_O2_gc | factory | [] | 1/1 | 0/0 | 0/0 | 0 | 0 | 0/0 |
| native_generic_O2_gc | vector4 | [False, False, False, False, False, False, False, False, False] | 11/11 | 0/0 | 0/0 | 0 | 0 | 0/0 |
| native_generic_O2_gc | scalars | [False, False, False, False, False, False] | 2/2 | 0/0 | 0/0 | 0 | 0 | 0/6 |
| native_generic_O2_nogc | factory | [] | 1/1 | 0/0 | 0/0 | 0 | 0 | 0/0 |
| native_generic_O2_nogc | vector4 | [False, False, False, False, False, False, False, False, False] | 11/11 | 0/0 | 0/0 | 0 | 0 | 0/0 |
| native_generic_O2_nogc | scalars | [False, False, False, False, False, False] | 2/2 | 0/0 | 0/0 | 0 | 0 | 0/6 |
| loops_generic_O2_gc | fixed_f64 | [False, False, True, False] | 0/0 | 4/4 | 0/0 | 0 | 2 | 0/0 |
| loops_generic_O2_gc | integer_copy | [False, False, True, False] | 0/0 | 0/0 | 0/0 | 1 | 2 | 0/0 |
| loops_generic_O2_gc | nonzero_f64 | [False, False, True, False] | 0/0 | 4/4 | 0/0 | 0 | 2 | 0/0 |
| loops_generic_O2_gc | fresh_f32 | [False, False, True, False] | 4/4 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_generic_O2_gc | bounded_capacity | [False, False, True, False] | 2/2 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_generic_O2_gc | bounded_length | [False, False, True, False] | 2/2 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_generic_O2_gc | unknown_view | [False] | 0/0 | 0/0 | 0/0 | 0 | 0 | 0/0 |
| loops_generic_O2_gc | library_unknown | [False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_generic_O2_nogc | fixed_f64 | [False, False, True, False] | 0/0 | 4/4 | 0/0 | 0 | 2 | 0/0 |
| loops_generic_O2_nogc | integer_copy | [False, False, True, False] | 0/0 | 0/0 | 0/0 | 1 | 2 | 0/0 |
| loops_generic_O2_nogc | nonzero_f64 | [False, False, True, False] | 0/0 | 4/4 | 0/0 | 0 | 2 | 0/0 |
| loops_generic_O2_nogc | fresh_f32 | [False, False, True, False] | 4/4 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_generic_O2_nogc | bounded_capacity | [False, False, True, False] | 2/2 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_generic_O2_nogc | bounded_length | [False, False, True, False] | 2/2 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_generic_O2_nogc | unknown_view | [False] | 0/0 | 0/0 | 0/0 | 0 | 0 | 0/0 |
| loops_generic_O2_nogc | library_unknown | [False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| native_native_O2_gc | factory | [] | 1/1 | 0/0 | 0/0 | 0 | 0 | 0/0 |
| native_native_O2_gc | vector4 | [False, False, False, False, False, False, False, False, False] | 11/11 | 0/0 | 0/0 | 0 | 0 | 0/0 |
| native_native_O2_gc | scalars | [False, False, False, False, False, False] | 2/2 | 0/0 | 0/0 | 0 | 0 | 0/6 |
| native_native_O2_nogc | factory | [] | 1/1 | 0/0 | 0/0 | 0 | 0 | 0/0 |
| native_native_O2_nogc | vector4 | [False, False, False, False, False, False, False, False, False] | 11/11 | 0/0 | 0/0 | 0 | 0 | 0/0 |
| native_native_O2_nogc | scalars | [False, False, False, False, False, False] | 2/2 | 0/0 | 0/0 | 0 | 0 | 0/6 |
| loops_native_O2_gc | fixed_f64 | [False, False, True, False] | 0/0 | 16/16 | 0/0 | 0 | 2 | 0/0 |
| loops_native_O2_gc | integer_copy | [False, False, True, False] | 0/0 | 0/0 | 0/0 | 1 | 2 | 0/0 |
| loops_native_O2_gc | nonzero_f64 | [False, False, True, False] | 0/0 | 23/23 | 0/0 | 0 | 2 | 0/0 |
| loops_native_O2_gc | fresh_f32 | [False, False, True, False] | 16/16 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_native_O2_gc | bounded_capacity | [False, False, True, False] | 5/5 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_native_O2_gc | bounded_length | [False, False, True, False] | 5/5 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_native_O2_gc | unknown_view | [False] | 0/0 | 0/0 | 0/0 | 0 | 0 | 0/0 |
| loops_native_O2_gc | library_unknown | [False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_native_O2_nogc | fixed_f64 | [False, False, True, False] | 0/0 | 16/16 | 0/0 | 0 | 2 | 0/0 |
| loops_native_O2_nogc | integer_copy | [False, False, True, False] | 0/0 | 0/0 | 0/0 | 1 | 2 | 0/0 |
| loops_native_O2_nogc | nonzero_f64 | [False, False, True, False] | 0/0 | 23/23 | 0/0 | 0 | 2 | 0/0 |
| loops_native_O2_nogc | fresh_f32 | [False, False, True, False] | 16/16 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_native_O2_nogc | bounded_capacity | [False, False, True, False] | 5/5 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_native_O2_nogc | bounded_length | [False, False, True, False] | 5/5 | 0/0 | 0/0 | 0 | 2 | 0/0 |
| loops_native_O2_nogc | unknown_view | [False] | 0/0 | 0/0 | 0/0 | 0 | 0 | 0/0 |
| loops_native_O2_nogc | library_unknown | [False, False, False] | 0/0 | 0/0 | 0/0 | 0 | 2 | 0/0 |

Vector counts describe the optimized function; copy loops may become `llvm.memcpy` instead of explicit vector loads. Raw/optimized IR and actual TN executables are retained; native-data assembly is retained separately. Duplicate generated-kernel assembly was omitted for the corrected candidate per parent instruction. Initialization and audit loops also appear in metadata, so the complete per-function gate list is shown.

**96 separate allocation-counter executions**.

| Build | Factory n × rounds | Allocations | Frees |
|---|---:|---:|---:|
| native_generic_O2_gc | 4096 × 64 | 0 | 0 |
| native_generic_O2_nogc | 4096 × 64 | 0 | 0 |
| native_native_O2_gc | 4096 × 64 | 0 | 0 |
| native_native_O2_nogc | 4096 × 64 | 0 | 0 |

## Paired performance

**1536 stock samples**; 16 samples per compiler per case, serial alternating AB/BA (consecutive ABBA blocks), two warmups each. Timing starts only after parent clearance and requires the final candidate pin plus successful production vector/guard/count checks.

**Integer copy is functional/IR-only.** Its retained paired samples are excluded from this performance table: overwriting an invariant bulk copy can allow hoisting, and outer-R scaling has not been established. A memcpy in the function alone does not establish copy throughput.

| Suite | Profile | Memory | Kernel | Baseline ms | Candidate ms | Speedup |
|---|---|---|---|---:|---:|---:|
| native | generic | gc | simd4 | 1.5379 | 0.6586 | 2.335× |
| native | generic | gc | simd8 | 0.8942 | 0.4022 | 2.224× |
| native | generic | gc | scalar_slice | 0.9579 | 0.9522 | 1.006× |
| native | generic | gc | vec4_factory | 33.1573 | 0.1390 | 238.542× |
| native | generic | gc | inline_control | 0.1494 | 0.1434 | 1.042× |
| native | generic | nogc | simd4 | 1.6278 | 0.6982 | 2.332× |
| native | generic | nogc | simd8 | 0.8136 | 0.3455 | 2.355× |
| native | generic | nogc | scalar_slice | 0.9080 | 0.8898 | 1.020× |
| native | generic | nogc | vec4_factory | 7.5149 | 0.1561 | 48.157× |
| native | generic | nogc | inline_control | 0.1946 | 0.1435 | 1.356× |
| native | native | gc | simd4 | 1.6971 | 0.5988 | 2.834× |
| native | native | gc | simd8 | 0.8443 | 0.3012 | 2.803× |
| native | native | gc | scalar_slice | 1.0083 | 0.9092 | 1.109× |
| native | native | gc | vec4_factory | 33.3571 | 0.1290 | 258.583× |
| native | native | gc | inline_control | 0.1402 | 0.1349 | 1.040× |
| native | native | nogc | simd4 | 1.9272 | 0.5567 | 3.462× |
| native | native | nogc | simd8 | 1.0375 | 0.3483 | 2.979× |
| native | native | nogc | scalar_slice | 1.0611 | 0.9497 | 1.117× |
| native | native | nogc | vec4_factory | 6.7783 | 0.1255 | 53.989× |
| native | native | nogc | inline_control | 0.1232 | 0.1246 | 0.989× |
| loops | generic | gc | fixed_f64 | 1.1313 | 0.6379 | 1.773× |
| loops | generic | gc | nonzero_f64 | 1.1308 | 0.8149 | 1.388× |
| loops | generic | gc | fresh_f32 | 0.9365 | 0.3142 | 2.981× |
| loops | generic | gc | bounded_capacity | 0.8828 | 0.2469 | 3.576× |
| loops | generic | gc | bounded_length | 0.9416 | 0.2996 | 3.143× |
| loops | generic | gc | library_unknown | 0.8666 | 0.9072 | 0.955× |
| loops | generic | nogc | fixed_f64 | 1.2732 | 0.6189 | 2.057× |
| loops | generic | nogc | nonzero_f64 | 1.1735 | 0.8145 | 1.441× |
| loops | generic | nogc | fresh_f32 | 0.9810 | 0.3020 | 3.248× |
| loops | generic | nogc | bounded_capacity | 0.9064 | 0.2535 | 3.576× |
| loops | generic | nogc | bounded_length | 0.9158 | 0.3107 | 2.947× |
| loops | generic | nogc | library_unknown | 0.9098 | 0.9776 | 0.931× |
| loops | native | gc | fixed_f64 | 1.0868 | 0.5356 | 2.029× |
| loops | native | gc | nonzero_f64 | 1.1048 | 0.5883 | 1.878× |
| loops | native | gc | fresh_f32 | 0.9305 | 0.2020 | 4.608× |
| loops | native | gc | bounded_capacity | 0.8830 | 0.1830 | 4.826× |
| loops | native | gc | bounded_length | 0.9350 | 0.2056 | 4.547× |
| loops | native | gc | library_unknown | 0.9685 | 1.0353 | 0.935× |
| loops | native | nogc | fixed_f64 | 1.1298 | 0.5025 | 2.248× |
| loops | native | nogc | nonzero_f64 | 1.0953 | 0.5504 | 1.990× |
| loops | native | nogc | fresh_f32 | 0.9220 | 0.2017 | 4.570× |
| loops | native | nogc | bounded_capacity | 0.9317 | 0.1520 | 6.132× |
| loops | native | nogc | bounded_length | 1.0324 | 0.1966 | 5.252× |
| loops | native | nogc | library_unknown | 0.8642 | 0.8996 | 0.961× |
