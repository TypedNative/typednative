# Owner-return stage 1 delivery

Follow-up: [controlled isolation study](../owner_isolation/RESULTS.md). This initial report and all its unfavorable observations remain unchanged below; the later study separates instrumentation/layout and preparation effects.

The candidate removes the intended 40-byte Array header allocation, but this trial
**does not establish a general performance improvement**. Every no-GC policy,
including the two caller-fill controls, regressed. The negative result is retained
in full and is relevant to the parent's default-enablement decision. Its cause is
unresolved; do not dismiss it as noise or infer that header removal caused it.

Stock timing is finished. The parent was notified after all 1,920 planned samples
and all 30 summary groups were complete (summary mtime 20:18:03). Full compiler
gates may proceed. No extra timing trial, compiler build, or native execution was
performed after that boundary; subsequent work only read saved evidence and wrote
this report. No production sources, ledger, commit or compiler pins were changed.

## Pins and provenance

- Baseline SHA256: `3a7f6206914f999cc9c730c05c7fcdbe1d2c109bf389797fab8882939e79dce0`.
- Candidate SHA256: `6b5acb60602563014cf0257d18f2170488fa2e3727335e002db8af908b66a85d`.
- Compiler origins: `reports/ecs-owner-returns/tn-{baseline,final}.exe`.
  Builds actually use protected compiler copies under each output directory.
- Baseline evidence: `target/baseline_v2`; candidate: `target/candidate_v2`.
- Exact used harness snapshots: both `target/*_v2/source/run.py`, **15,236 bytes**,
  SHA256 `1de96bf1e54f255a0bc9222cf1b06f7c6e553ae9898acbe00e54487e1a46c34e`.
  The working harness matches both byte for byte. The earlier 15,107-byte version
  predates the v2 rebuild; no post-measurement drift or manifest refresh occurred.
- All recorded source/compiler/object/IR/executable hashes were rechecked after
  timing and again during the parent's provenance question: **zero mismatches**.
- Matching workload source hash (`bench.tn` in both source snapshots):
  `b083e37c93c0e0d7ee9b569a6b200144955ee809ec9ac1bd5bd81c0c4e2d6ff8`.

The manifests snapshot the sidecar sources, generated stock/counted fixtures,
compiler, C objects, runtime objects, LLVM, named-control and other executables.
Toolchain version, build output and per-command exit codes are retained. There is
one samples.jsonl, under baseline_v2, containing BOTH arms; candidate sample logs
live in candidate_v2. Its 480 blocks were checked to contain exactly ABBA, with
960 samples per arm. No raw evidence was replaced.

## Functional, count and oracle evidence

Each compiler passed **150 functional/count/cache cases and 30 negative controls**:
300 successful matrix executions, 60 oracle rejections total. Every clock was
zero during verification. Matrix: n=0/1/17/512/4096, three policies, both modes,
stock/counted/observed plus no-emit clean and incremental binaries. Each compiler's
matrix checked 1,666,260 workload fields including owner metadata. The no-emit
incremental build logs contain real cache hits; clean/cache functional outputs
agree. No byte-identical Windows executable claim is made.

Each stock timing sample independently checked every field in every frame; all
checksums matched a separate Python closed-form oracle. The trial covered
**227,377,152 rows and 910,000,128 workload fields** (including metadata), plus
an initial check in every successful process that keeps two independent factory
results live simultaneously. No n=0 fixture dereferences an element.

The external C negative control swaps two distinct fields without changing their
sum. All 60 verification controls failed with exit 73 and `field mismatch`.
They exercise the shared oracle during the independent-results prelude, before
workload execution. This proves the field oracle rejects a sum-preserving error;
it is not a per-policy compiler sabotage experiment.

Allocation histograms are from separately linked diagnostic LLVM entry wrappers,
never stock timing. The original runtime objects remain unchanged. Allocation
entry counts reconcile with runtime counters in both modes. No-GC release-request
counts reconcile with runtime frees and all full-cycle counts balance. In GC mode
release requests are NOT free-counter events: the latter is zero here. Histograms
are requested sizes, not all libc allocations, resident bytes or GC sweep counts.

For **n=17, three frames**, both modes show:

| Policy | Baseline owner header events | Candidate owner header events | Payload events, both pins |
|---|---:|---:|---:|
| Direct aggregate factory | 3 x 40 bytes | 0 | 3 x 544 bytes |
| Fresh destination + fill | 0 | 0 | 3 x 544 bytes |
| Reused destination + fill | 0 | 0 | 1 x 544 bytes |

Factory total counted allocations fall **6 -> 3**, fresh fill remains 3, reuse
remains 1. In no-GC, corresponding frees are 6 -> 3 / 3 / 1. All five sizes and
both modes exhibit the expected factory header removal. At n=0 this baseline still
issues a zero-byte payload allocation entry each frame (the runtime may physically
allocate a minimum block); no empty-payload-allocation removal is claimed.

`named_control.tn` and both mode-specific native named-control executables are
retained separately for each pin, with hashes. They are **built, not executed or
timed by this sidecar**, because the baseline's native named-root return is known
broken. The direct-ctor results do not establish a named-root fix or its separate
56-byte record saving. Parent native/Drop tests cover that production correction.

## Stock medians: the negative result is material

Generic LLVM O2; 128 frames per process; 16 ABBA blocks per mode/policy/n;
32 samples per arm. Times below are total measured milliseconds per 128 frames,
with full audit time excluded. Ratio is baseline/candidate: **below 1 means the
candidate is slower**. No outliers were removed and no extra trial was run.

### No-GC

| Policy | n | Baseline ms | Candidate ms | B/C |
|---|---:|---:|---:|---:|
| Factory | 0 | 0.325750 | 0.537850 | 0.606 |
| Factory | 1 | 0.321050 | 0.579650 | 0.554 |
| Factory | 17 | 0.359150 | 0.571300 | 0.629 |
| Factory | 512 | 0.422000 | 0.696200 | 0.606 |
| Factory | 4096 | 1.200150 | 1.346950 | 0.891 |
| Fresh fill | 0 | 0.313950 | 0.535400 | 0.586 |
| Fresh fill | 1 | 0.319900 | 0.563250 | 0.568 |
| Fresh fill | 17 | 0.333700 | 0.584100 | 0.571 |
| Fresh fill | 512 | 0.410150 | 0.643550 | 0.637 |
| Fresh fill | 4096 | 1.183450 | 1.431050 | 0.827 |
| Reuse fill | 0 | 0.159400 | 0.276450 | 0.577 |
| Reuse fill | 1 | 0.159300 | 0.297800 | 0.535 |
| Reuse fill | 17 | 0.164800 | 0.274650 | 0.600 |
| Reuse fill | 512 | 0.227300 | 0.346250 | 0.656 |
| Reuse fill | 4096 | 0.785800 | 0.993250 | 0.791 |

### GC

| Policy | n | Baseline ms | Candidate ms | B/C |
|---|---:|---:|---:|---:|
| Factory | 0 | 0.340250 | 0.307450 | 1.107 |
| Factory | 1 | 0.317650 | 0.311800 | 1.019 |
| Factory | 17 | 0.354700 | 0.337100 | 1.052 |
| Factory | 512 | 1.213750 | 1.201700 | 1.010 |
| Factory | 4096 | 5.562700 | 5.256200 | 1.058 |
| Fresh fill | 0 | 0.321050 | 0.325950 | 0.985 |
| Fresh fill | 1 | 0.312650 | 0.306000 | 1.022 |
| Fresh fill | 17 | 0.346400 | 0.337200 | 1.027 |
| Fresh fill | 512 | 1.190550 | 1.157050 | 1.029 |
| Fresh fill | 4096 | 4.835700 | 4.932450 | 0.980 |
| Reuse fill | 0 | 0.157500 | 0.154150 | 1.022 |
| Reuse fill | 1 | 0.156400 | 0.156650 | 0.998 |
| Reuse fill | 17 | 0.167000 | 0.163800 | 1.020 |
| Reuse fill | 512 | 0.249950 | 0.261350 | 0.956 |
| Reuse fill | 4096 | 0.835950 | 0.777500 | 1.075 |

No-GC factory n=0..512 regresses by about **1.59-1.81x**; n=4096 regresses
about **1.12x**. Both no-GC controls regress too: fresh-fill B/C=0.568-0.827,
reuse-fill B/C=0.535-0.791. GC factory B/C=1.010-1.107; GC controls vary around 1.
The allocation result is clear, but a throughput benefit/default-on performance
claim is not supported by this trial. The parent should keep this unresolved
negative in its enablement decision and have Raman review it alongside correctness.

## Read-only analysis of saved IR, clocks and scoped Drop

Machine-readable evidence: `target/baseline_v2/posttiming-analysis.json`.

After stripping debug declarations and locations, generated pre-optimization LLVM
for **main, fill, audit and independent is identical across pins**, in both modes.
Factory IR differs: the local Array changes from an indirect heap header to a
40-byte stack value; its `tn_alloc(40,8)` call disappears. Two guarded static
`tn_dealloc` sites also disappear. Those two sites share the release guard and do
not imply two dynamic frees; counts show one header release per baseline call.
The caller's payload Drop path and measured control IR retain their prior shape.

Baseline and candidate support.o and mode-matched runtime objects have different
whole-file hashes, but their complete `llvm-objdump -d` disassembly after the file
banner is **identical**. Runtime cache keys and object sizes also match. Whole-file
hash equality was not assumed or silently substituted for recorded object hashes.
This analysis runs objdump only; it compiles and executes no benchmark.

There are ten static or_now call sites in main on both pins. Dynamic clock calls
are 4*rounds=512 for either fresh policy; reuse has 2*rounds+4=260 including setup
and teardown. The separately compiled support function checks an environment
setting and calls QueryPerformanceCounter and QueryPerformanceFrequency on every
enabled call. Each measured interval therefore includes clock-call work. This
cost is not calibrated or subtracted. Tiny n=0/1 runs are especially sensitive,
and audit calls between intervals can perturb caches. These are limitations,
not an established explanation for the pin-correlated no-GC difference.

Identical pre-optimization control IR does NOT prove identical optimized machine
code. Factory inlining can change the encompassing function's register/stack
layout, code placement and instruction-cache behavior, including control branches.
The saved evidence does not distinguish these possibilities from timing/system
effects. No final-executable disassembly attribution, empty-clock calibration,
reordered repeat or fresh stock trial was performed during the parent's gates.

## Preserved preparation failures and remaining limits

- Initial `target/baseline`: a stock-instrumentation assertion caught core.mem
  retaining counter calls after replacing the benchmark's reads. Stock v2 removes
  that unused import. None of this failed attempt enters timing.
- `target/baseline_v1` and `target/candidate`: first complete build pair, preserved.
  Baseline matrix executions reached an erroneous GC release/free reconciliation
  assertion. The harness correction predates the fresh v2 builds and measurements;
  TN fixture contents were unchanged. These earlier directories are not silently
  promoted to passing results.
- No production edit, runtime instrumentation edit, public ABI change, compiler
  rebuild, commit, ledger change or full-gate claim belongs to this sidecar.
- No timing beyond the one planned 1,920-sample trial. No claim of independently
  validated partial-init/error/address/loan production behavior: parent tests and
  full gates remain authoritative for those semantics.

Ready for Raman review. All requested build/functional/count/stock artifacts are
present; the no-GC performance regression remains an explicit delivery limitation.
