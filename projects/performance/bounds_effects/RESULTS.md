# Bounds checks and call effects: measured result

2026-11-27. **Effect-summary fixes are active. Check elision is experimental,
default off**, selected by `TN_EXPERIMENTAL_BOUNDS_CHECKS=1`. No ECS source,
allocator, GC, public ABI or I4 policy change. No general O2 speedup is claimed.

Measured baseline25004d88 versus enabled candidatef1c37abe. Both immutable
compilers build byte-identical TypedNative sources with the same flags/toolchain;
I4 is off. Candidatef1 is the early always-enabled version. Final delivery
compilerdcc3ea1c gates the same analysis behind the opt-in, versions its cache
mode, and restores UTF8 documentation/one unsupported-target diagnostic. All24
final default/opt-in emitted LLVM modules are byte-identical to their respective
measured baseline/enabled references;24 native complete-field audits pass.
Linked PE text may differ due to import-table relocation ordering on a relink;
this is recorded rather than mistaken for an optimization. Source/compiler
hashes and emitted IR are retained in the manifests.

## Runtime study

24 binaries,72 functional executions,24 rejected oracle perturbations,
384 stock samples (12 groups,8 balanced ABBA/BAAB blocks,16 observations/arm).
Each execution audits all1024 array values against separately compiled C logic;
stock audits run after the timing window. Each stock batch performs128 passes.
No allocator counters are enabled. Raw module guard counts4->3 for adjacent and
scalar-call families,4->4 for opaque-call controls. Inside the timed loop the
two duplicate read checks become one; its store check remains. The separate
audit-loop read check also remains. The first potentially failing read stays.

O2 .text is identical between the measured old/enabled compilers in every
family; opaque-control .text is identical at both optimization levels. Their
ratios are A/A variation. O0 changes native code, but these short batches show
mixed blocks: adjacent medians1.103–1.323x (5/8 favorable each), scalar-call
medians1.008–1.065x (4/8 and3/8). This is not a robust general speedup claim.
Especially the O2 windows are tens of microseconds; retain all block ranges and
negative observations. Do not extrapolate to ECS or a C/Rust/Zig ranking.

Ratio=baseline/enabled; times milliseconds per128-pass batch.

| case | opt | memory | baseline ms | enabled ms | ratio | block min–max | favorable /8 |
|---|---|---|---:|---:|---:|---|---:|
| adjacent | O0 | gc | 0.8692 | 0.6571 | 1.3229 | 0.7374–1.5468 | 5 |
| adjacent | O0 | no_gc | 0.6956 | 0.6307 | 1.1029 | 0.8426–1.4634 | 5 |
| adjacent | O2 | gc | 0.0410 | 0.0404 | 1.0149 | 0.7551–1.3132 | 5 |
| adjacent | O2 | no_gc | 0.0420 | 0.0404 | 1.0371 | 0.4179–1.5471 | 4 |
| scalar_calls | O0 | gc | 0.7713 | 0.7655 | 1.0076 | 0.8224–1.6597 | 4 |
| scalar_calls | O0 | no_gc | 0.9140 | 0.8580 | 1.0652 | 0.8683–1.3370 | 3 |
| scalar_calls | O2 | gc | 0.0562 | 0.0560 | 1.0036 | 0.7881–1.6610 | 5 |
| scalar_calls | O2 | no_gc | 0.0569 | 0.0565 | 1.0080 | 0.6140–1.3417 | 6 |
| opaque | O0 | gc | 0.6580 | 0.6757 | 0.9737 | 0.6299–1.2725 | 4 |
| opaque | O0 | no_gc | 0.6556 | 0.6603 | 0.9930 | 0.8765–1.1881 | 5 |
| opaque | O2 | gc | 0.1361 | 0.1444 | 0.9422 | 0.8688–1.0931 | 2 |
| opaque | O2 | no_gc | 0.1400 | 0.1379 | 1.0152 | 0.9293–1.1433 | 4 |

## Enabled emission cost and decision

64 independent CLI observations, eight balanced blocks per small/ECS source.
This measures process startup, frontend, MIR and LLVM emission plus stdout
capture, excluding clang/linking. Logs are written after each timed process.
Both arms explicitly request emit-mir/emit-llvm. This is not isolated analysis
CPU time. Ratio<1 means candidate compilation is slower.

| source | baseline ms | enabled ms | ratio | block min–max | favorable /8 |
|---|---:|---:|---:|---|---:|
| small | 29.393 | 30.550 | 0.9621 | 0.8590–0.9919 | 0 |
| ecs | 961.060 | 998.030 | 0.9630 | 0.8445–1.0250 | 2 |

Enabled small emission is3.94% slower by medians; ECS3.85% slower. This measured
cost, together with O2 code parity, rules out enabling the pass by default now.
The correctness fixes to transitive effects remain active independently. A
separate final-default cost study follows; it is not silently substituted for
the negative enabled study. Future work should demand/reuse effects and extend
only families where optimized output retains demonstrably removable checks.

## Actual ECS

The unchanged reference/audit ECS still emits37 raw bounds calls in both
compilers and identical measured .text at O2 GC/noGC. Eight final functional
executions at50000/four cycles audit21,399,648 fields with clocks disabled.
No new ECS stock speedup is claimed; rebuilding its implementation is outside
scope. Evidence: reports/bounds-effects/ecs-codegen/.

## Evidence and failure retention

Native data: target/final2/manifest.json, samples.json, summary.json and every
raw log/exit marker. Emission cost: target/compile1/results.json plus64 stdout
captures. Final IR/native audits: target/delivery-parity2/parity.json. Parent
independently reloaded56 native-study hashes,72 positives/24 negatives,384 raw
samples and all12 summary rows; also64 emission samples/stdout hashes and both
compile summaries. Input bytes are unchanged after measurement.

Initial final1 preparation exposed the array address and failed its expected
elision count before any timing; exposure is intentionally excluded. Final2
uses a scalar-value oracle. The first final-parity attempt incorrectly required
whole linked .text equality; raw LLVM was exactly equal while IAT call
displacements differed. Final verification requires exact LLVM equality and
live field correctness, recording linked .text equality as an observation.
The native-cache regression checks separate mode-specific stored IR and an
actual same-mode executable hit; it does not require deterministic IAT layout
on a relink. Earlier failure logs remain under reports/bounds-effects/.

Complete correctness/gates and limitations:
[delivery](../../../docs/status/bounds-effects-delivery.md).
No new commit, merge or push. Files are local under the repository's existing
ignored projects directory and need explicit inclusion in a future scoped commit.


## Final default and isolated-analysis cost

These are separate balanced cohorts,64 observations each. Do not compare their
absolute times with the earlier cohort: machine/startup conditions differ.
Default compares baseline25004d88 with deliverydcc3ea1c, bounds disabled.
Isolation compares deliverydcc3ea1c against itself: old=off,new=on. Both cases
use the same small/ECS source and emit frontend/MIR/LLVM, without native linking.

| cohort | source | off/baseline ms | on/delivery ms | ratio | block min–max | favorable /8 |
|---|---|---:|---:|---:|---|---:|
| final default | small | 229.759 | 221.235 | 1.0385 | 0.7878–1.4681 | 5 |
| final default | ecs | 1384.642 | 1435.760 | 0.9644 | 0.8567–1.1201 | 2 |
| same-compiler off/on | small | 200.421 | 217.800 | 0.9202 | 0.7539–1.3171 | 2 |
| same-compiler off/on | ecs | 1218.237 | 1266.733 | 0.9617 | 0.9379–1.0916 | 1 |

Same-compiler ECS analysis-on adds3.98% by medians,7/8 blocks slower. Small
analysis-on adds8.67% by medians but has wide block variation (2/8 favorable).
Thus the analysis has measurable overhead here without an O2 output benefit;
default off is retained. This isolates the analysis from the shared effect fixes.

Final-default ECS emission is3.69% slower than the earlier compiler by medians,
with wide block range; small emission3.71% faster, also variable. Do not present
those as a general compiler speedup or as proof that disabling the analysis
removes every cost. Effect corrections remain active for specification
compliance. Future throughput work should target effect fixpoint/SCC ordering,
revision-safe reuse and demand before broadening this pass. No rollback of
required effect propagation is recommended.

All128 additional observations, stdout/input hashes, block orders and four
summary rows were independently recomputed. The isolated small source emits
4 guards with mode0 and3 with mode1, confirming the selected analysis executed.
See target/compile_delivery/ and target/compile_isolated/; scripts
`delivery_compile.py` and `isolated_compile.py`. Their full-gate condition
explicitly permits only the documented invalid I4 relink-byte assertion when
the corrected entire owner test binary passes5/5; it does not reinterpret a
failing full run as a clean full pass.
