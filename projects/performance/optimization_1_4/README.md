# Production optimization 1â€“4 validation

This focused suite pairs `reports/optimization-1-4/tn-baseline.exe` with the final
`reports/optimization-1-4/tn-final.exe`. It does not invoke Cargo or edit production
code, the runtime, specifications, or shared status/ledger files. Generated
sources, scripts, and this report live here; all raw artifacts are in ignored
`target/` directories.

Final measurement is complete for `52085…`; no timed processes remain. Native O2
median ratios (baseline/candidate; GC / no-GC) are:

| Stage | Measured result |
|---|---|
| 1 — vec4 factory | 258.583× / 53.989×; allocations 262144 → 0 in all four O2 modes |
| 2 — SIMD guards | SIMD4 2.834× / 3.462×; SIMD8 2.803× / 2.979× |
| 3 — fresh owning slices | Known length 4.608× / 4.570×; dominated runtime length 4.547× / 5.252× |
| 4 — numeric/bound support | f64 2.029× / 2.248×; nonzero start 1.878× / 1.990×; dominated capacity 4.827× / 6.132× |

**Retained regressions:** generic O2 `library_unknown` is **0.955× GC / 0.931×
no-GC**, with its loops still Skip. The generic no-GC inline control is **1.356×**
on a short interval; controls are not confidently performance-neutral. These
fixture ratios do not establish application-wide gains. Integer copy remains
functional/IR-only, with no throughput headline. Full control ratios, measured
times and interpretation are in [RESULTS.md](RESULTS.md).

Exact counts: 24 stock configurations, 16 separate counted configurations,
2424 functional executions, 192 counter executions, two rejected wrong-field
controls, and 1536 samples (1408 reportable plus 128 integer-copy diagnostics).
There are 192 warmup executions and 16 samples/compiler/case in balanced ABBA
blocks. Parent independently verified all 159 retained preparation artifact
hashes, source/compiler identities, sample oracles, ordering and medians.
Baseline manifests remain unchanged; superseded `5905…` evidence stays separate.

The current final-pin paired run is `target/final_52085/`, using compiler SHA256
`52085ee6de1a09d441d863cf1cd730fd8c6a11dd5a8d773da8d61506646904b0`.
Its baseline manifest/evidence is reused byte for byte from the original run;
the original baseline files are unchanged. Candidate preparation is split into
three independent profile directories under `target/candidate_52085_parts/`
using the parent-authorized raw wrapper `target/prepare_part_52085.py`. The
measured source generator, fixture, support, and `run.py` remain unchanged.
Assembly export is retained for native-data kernels; new kernels retain actual
TN executables and optimized IR without duplicating the large assembly compile.
The generic O2 part runs the one shared wrong-field control. O2 parts each run
their own separate counter binaries before results are merged.

`target/preliminary/` retains the superseded `5905â€¦` candidate and original
baseline evidence. Its old compiler SHA is intentionally preserved, and its
binary is archived in `target/pins/tn-59053492.exe`; it is not a final-performance
candidate. Pass `--out projects/performance/optimization_1_4/target/final_52085`
to continue or render the new run. The examples below describe a fresh complete
run; the current run does not repeat its unchanged baseline preparation.

The four stages are:

1. **Vec4 factory placement:** reuse the actual `native_data/bench.tn` factory
   and inline control. Separate counted binaries must show 4096 Ã— 64 = 262144
   baseline allocations and zero candidate allocations in GC/no-GC O2, generic
   and native profiles. No-GC allocations and frees must balance.
2. **Internal SIMD range guards:** reuse production SIMD4/8 plus scalar slice
   kernels from `native_data`. Retain raw calls, optimized IR, and assembly.
   Require six baseline external range calls, six candidate internal guard calls,
   and no surviving internal calls after optimization. Parent-owned driver tests
   cover aborts and signed-overflow boundaries; this harness preserves all source
   bounds checks and performs full-field functional verification.
3. **Fresh owning slice proof:** generated `let a:[f32]=[...]` literals use
   builtin dynamic representation with 4096 literal elements (ArrayCtor).
   One kernel uses the known length; another uses a runtime `n` dominated by
   `if(n>a.len()){...return;}`. Library `Array.slice_mut()` passed to an
   unknown-origin function is a required Skip control.
4. **Broader numeric/bound support:** fixed f64 pointwise kernels, i32 copy,
   a constant nonzero start at 3, and runtime `n` dominated by a capacity check.
   Copy input[0] changes from an opaque seed every outer repetition. Pointwise
   kernels accumulate between outer repetitions, with a single opaque scalar
   seed before each inner loop. Inner kernels contain no initialization calls.

`generate.py` creates `bench.tn`; do not hand-edit the generated fixture.
Every output/source field is checked after the interval (including untouched
prefix/suffix fields), with independent Python integer checksum oracles.
Lengths are 0, 1, 3, 4, 7, 8, 9, 17, 257, and 4096 for dynamic bounds; constant
length kernels always process their stated constant length. New kernels also
exercise zero rounds. A sum-preserving pair of wrong output fields must abort.

Prepare the baseline while the parent runs gates:

```powershell
python projects/performance/optimization_1_4/generate.py
python projects/performance/optimization_1_4/run.py self-test
python projects/performance/optimization_1_4/run.py prepare --label baseline --out projects/performance/optimization_1_4/target/final_52085
python projects/performance/optimization_1_4/run.py counters --label baseline --out projects/performance/optimization_1_4/target/final_52085
```

Preliminary candidate checks use a separate output directory and do not time:

```powershell
python projects/performance/optimization_1_4/run.py prepare --label candidate --compiler reports/optimization-1-4/tn-targeted.exe --out projects/performance/optimization_1_4/target/targeted_only
python projects/performance/optimization_1_4/run.py counters --label candidate --compiler reports/optimization-1-4/tn-targeted.exe --out projects/performance/optimization_1_4/target/targeted_only
```

After the parent provides the final pin, prepare/count it in the final directory:

```powershell
python projects/performance/optimization_1_4/run.py prepare --label candidate --out projects/performance/optimization_1_4/target/final_52085
python projects/performance/optimization_1_4/run.py counters --label candidate --out projects/performance/optimization_1_4/target/final_52085
```

Only after the parent completes full gates and explicitly clears serial timing:

```powershell
python projects/performance/optimization_1_4/run.py timings --parent-cleared-timings --repeat 16 --out projects/performance/optimization_1_4/target/final_52085
python projects/performance/optimization_1_4/report.py --out projects/performance/optimization_1_4/target/final_52085
```

Timing requires the exact final pin path, unchanged compiler/source/artifact
hashes, counter evidence, and actual optimized IR evidence. Each case runs two
warmups per compiler, then at least 16 samples per compiler in alternating AB/BA
order (consecutive ABBA blocks). All processes run serially. The report includes
medians, minima/maxima in JSON, and speedup. Stock intervals include opaque seed
overhead on both compilers; source setup and audits are outside the interval.
Allocation construction costs before the interval are deliberately excluded.
Counter runs are separate and their elapsed fields are never performance samples.

This suite measures TN production changes. It reuses existing validated C support
and TN fixtures; it does not rerun the larger C/Rust comparison matrix. Optimized
copy IR may be `llvm.memcpy`; the report distinguishes that from explicit vector
loads and retains assembly. No speedup or vector-path claim is made merely from
an enabled-loop metadata bit.

`integer_copy` is functional/IR-only for this delivery. Its constant bulk source
can allow LLVM to hoist invariant work and retain only the changing first field.
The retained summary JSON may include diagnostic paired rows, but `report.py`
excludes this kernel from performance headlines. Copy-throughput claims require
bulk-copy/vector operations proven inside the outer loop and separate R-scaling
evidence; neither a function-level memcpy count nor a single elapsed value is
sufficient. The fixture and preparation identity checks remain unchanged.


## Final observations (corrected compiler 52085ee6)

The final run contains 1536 stock samples (128 integer-copy diagnostic samples
excluded from throughput claims), 1212 functional executions and 96 independent
counter executions per compiler. Every compiler passes 4199244 field comparisons.
Generic O2 SIMD improves about 2.2-2.4x; new numeric pointwise families improve
1.4-3.6x. The factory removes 262144 temporary allocations and reaches the inline
control range; its very large isolated speedup is not a whole-ECS result.

Controls must be read alongside gains. The uncertified unknown-library view is
4.5-6.9% slower in generic O2 (0.955x GC, 0.931x no-GC), also slower in native O2
(0.935x GC, 0.961x no-GC). Its cause is not isolated. Generic no-GC inline control
changes 1.356x, illustrating variability in these short intervals. There is no
universal application or language ranking. Full production gates and the compact
measured comparison are in [the delivery report](../../../docs/status/optimization-1-4-delivery.md).
