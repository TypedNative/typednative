# Caller-proven scalar routing — final measurements

2026-11-28. **Implemented in the compiler, limited to proven usize0..=1 calls.**
Baseline: immutable compiler e8708a516241106cf79ddbd6a6f28624248537c25867b26ba40dc3d60c4074cc.
Candidate: immutable compiler33a61363ba322ce960f86fde93402f0db65d69044b1a7d99090effef47c21a84,
`reports/dynamic-call-context/tn-delivery.exe`. No commit/merge.

## What changed

When the existing experimental gate selects a bounded single-loop kernel, exact
final-MIR direct calls proven zero/one use a private copy of its original checked
scalar MIR. Constants, copy assignments and appropriate n<=1/n<2 true edges or
n>1/n>=2 false edges are supported. Joins intersect facts, backedges participate,
calls/mutation invalidate facts, and indirect/address/place/access/capture/write
origins reject the refinement. Calls2/17/etc, unknown counts and function values
continue using the original guarded symbol. The scalar copy never adds vector
permission or removes checks. Normal argument evaluation, ABI, FP/target settings,
zero-trip behavior, header aliases and traps are retained. Cache revisiondlv3.
The initial clone family is bounded to32 locals/16 blocks/128 MIR statements and
one loop, unit return, direct numeric/view state; resources and other bodies fall
back. These are compiler-work bounds, not a universal runtime element cutoff.

No runtime/application/ECS/allocator implementation changed. Selection remains
experimental/default off. This does not implement the rejected guard-pruning,
forced-inline or outlined-vector-helper prototypes. Private scalar copies are
ordinary checked functions, with no alwaysinline/noalias/raw-provenance promise.

## Final native comparison

Same source per pair, -O2 generic x86_64, separate GC/noGC builds. Existing C support
owns live malloc buffers and independently checks both full buffers and tails,
outside timing. Allocation/configuration/oracle work is outside the measured
kernel rounds; identical opaque barriers remain inside. These are loop-code
measurements, not allocation/collection throughput. Each table cell comes from
eight ABBA/BAAB blocks,16 baseline and16 candidate observations.

**1280 final timed field-checked executions,40 comparisons.** Preparation contains
32 native builds,216 untimed positives and32 compensating-mutation rejections.
The earlier6a421 pilot320 samples is separate and retained, not pooled into final.

Ratios are **median old / median new elapsed time**: above1 favors the candidate.
No percentage is inferred by subtracting a speedup ratio from1.

| Case | n | Overlap | f32 GC | f32 noGC | f64 GC | f64 noGC |
|---|---:|---|---:|---:|---:|---:|
| literal0 | 0 | none | 1.011 | 1.050 | 1.000 | 0.982 |
| literal1 | 1 | none | 5.706 | 5.577 | 6.106 | 5.984 |
| range | 0 | none | 2.911 | 2.832 | 2.642 | 2.875 |
| range | 1 | none | 6.272 | 5.652 | 5.699 | 5.913 |
| range | 17 | none | 1.032 | 0.958 | 1.053 | 0.999 |
| range | 4097 | none | 1.010 | 1.049 | 0.953 | 0.969 |
| range | 262145 | none | 1.005 | 0.986 | 1.026 | 1.029 |
| range | 65 | forward shift | 1.062 | 1.056 | 1.007 | 0.993 |
| unknown | 1 | none | 1.032 | 1.044 | 1.018 | 0.974 |
| unknown | 4097 | none | 1.044 | 1.003 | 1.065 | 1.016 |

All12 literal-one/range-zero/range-one comparisons favor the candidate8/8 blocks.
One-element cases improve5.577–6.272x; guarded-range zero improves2.642–2.911x.
Literal zero already optimizes away in the baseline: its linked .text is identical,
so the small timing difference is not attributed to this change.

Mixed range callers have median ratios0.953–1.062 outside the short family. The
lowest is f64 GC n4097, about4.98% more time; it has4/8 favorable blocks and a
0.945–1.292 block range. All losses are retained; there is no blanket improvement
claim for mixed-size callers. All16 original guarded kernel bodies are byte-for-
byte identical. Four pure-unknown controls have identical raw IR and linked .text;
observed ratios0.974–1.065 still vary. This supports limiting attribution to the
large, consistent short-path changes rather than every small timing difference.
Actual vector code remains in the original guarded functions; scalar copies have
no dynamic guard/copy and retain the original checked indexing. Static optimized
IR/call evidence is not branch-execution profiling.

## Unmodified real ECS

The existing ecs_churn stock source/support are unchanged. Both global feature0
and1 were built with both compilers and both memory modes. All four old/new pairs
have identical linked .text and bijectively alpha-equivalent LLVM IR; private type
instance names/declaration order can differ. No equal-layout instances are merged
by the verifier. No scalar copies are selected in this ECS input.

Preparation:8 builds,128 untimed positive cases,8 mutation rejections. Timing:
256 samples,8 comparisons, eight balanced blocks each, N50000/four rounds.
Values sum the existing instrumented phase timers, not process wall time: policy1
is reserved-world work; policy3 measures cached-query movement, with setup outside
those movement timers. No allocation-balance claim comes from these stock builds.

| Global feature | Policy | GC ratio | noGC ratio |
|---|---:|---:|---:|
| 0 | 1 | 1.014 | 0.996 |
| 0 | 3 | 1.028 | 0.958 |
| 1 | 1 | 1.080 | 0.997 |
| 1 | 3 | 1.026 | 0.981 |

The0.958–1.080 range is recorded control variation with identical machine code;
**no ECS speedup is attributed to this optimization**.

## Compiler cost

128 balanced process observations, eight blocks per case, timing
`check -O2 --emit-llvm --emit-mir` including frontend/MIR/LLVM text generation.
This is not a full clang/object/link build. Synthetic callers contain128 scalar
copies and64/256 separate conditional calls, exercising the indexed must analysis.

| Input | Old median ms | New median ms | Old/new | Favorable blocks |
|---|---:|---:|---:|---:|
| ecs0 | 834.74 | 854.02 | 0.977 | 3/8 |
| ecs1 | 840.13 | 832.72 | 1.009 | 6/8 |
| caller64 | 399.03 | 409.36 | 0.975 | 1/8 |
| caller256 | 2884.34 | 2840.89 | 1.015 | 6/8 |

The64-branch case takes about2.59% more median time, with7/8 unfavorable blocks;
feature-disabled ECS about2.31% more, with5/8 unfavorable. These costs are retained,
not described as zero overhead. The256-branch and enabled-ECS medians favor the
candidate, so no universal compile-time regression or improvement is claimed.
The analysis indexes callees, definitions, CFG predecessors and emission routes;
its fixed point remains iterative. Final emitter selection borrows the original
name on default paths instead of allocating a String for every value call.

## Validation and provenance

Final33a nextest2391/2391,0skipped,316.191s; direct corpus2310/2310; workspace build,
check-all-targets, clippy-all-targets/all-features, doctests, fmt and frozen-C build
exit0. Full current ledger OPEN3/DRIFT0/REGRESSION0/ok209; audit61/755/155/187.
Status/self-test1042 asserted/74check-only/0pending. Three new Rust regressions
cover exact routing/hostile facts/generic instances/import symbol collisions.
Native O0/O2 × GC/noGC × feature0/1 covers624 execution cases, including literal
one zero-length source/destination traps and caller-header aliasing. First6a421
also passed2391/2391 before the default-emitter allocation refinement; do not
confuse that pilot/compiler with final33a measurements.

The old header-route diagnostic originally failed because a literal one now
correctly bypasses the guard via the scalar copy. Only that diagnostic input was
made opaque to keep observing the original guard. Its header/trap/route assertions
are unchanged; the native literal-one test still exercises scalar-copy aliases.
Initial compile/preparation failures remain in reports: field/type mismatches
corrected before GREEN, invalid hyphenated TN filename, and an overly strict raw
ECS equality check corrected to a verified bijection. No failed timing was omitted.

`verify.py` checks frozen inputs/modules/binaries, exact native logs/exit codes,
mutation controls, balanced completeness, recomputed medians/block ranges and PE
.text hashes. Separate case-grid audit confirms216/128 distinct expected inputs.
Raw files/manifests/verified summaries: `target/delivery_*`; command exits:
`reports/dynamic-call-context/`. The repository ignores local projects/reports;
versionable decision/evidence: `docs/status/dynamic-call-context-delivery.md`.

No C/Rust language ranking, new allocator/GC claim, universal cutoff, blanket
vectorization permission, whole-application speedup, commit or merge is claimed.
Broader constant/range counts and cross-iteration families need separate evidence.
