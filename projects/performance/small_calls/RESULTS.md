# Bounded small-call linkage results

**Recommendation:** adopt the measured bounded linkage rule for code-size reduction. Do not claim a consistent execution-throughput improvement or broaden the admission/cost limits from these results.

Offline reconciliation passed. Compiler/source changes are outside this benchmark. The independently reviewed production rule changes linkage only; no TypedNative clones, forced inline hints or FP reassociation were added.

Baseline `70a37916dde69125c976a04369bb4a1a68e7bb346d6cc564a7cc9f1fa61b981d`; candidate `97bdcae161fdbe46d82ba7032e695d1ca81312cf36ee7f0f77d15c159235e1d7`. Both are debug compiler pins. All native cohorts use the same forty frozen prepared stock binaries.

## Correctness and retained evidence

- Preparation: 40 bins (five cases × O0/O2 × GC/noGC × old/new), 160 positive executions, 40 balanced corruption controls rejected with exit 75, and 22,640 full-field comparisons.
- Twenty optimized LLVM modules retain timed work, both opaque bound dependencies and a round barrier between clocks (recorded in preparation manifests).
- Every timed execution audits all 8,198 input/output fields and both untouched tail elements after the clock; C also checks the exact round-barrier count. Final fields alone cannot prove every idempotent overwrite round.
- The original failed preparation remains in `target/first` and `reports/call-specialization/bench-prepare.log`: the harness initially failed to recognize quoted O0 readable helper names. The parser-only fix preceded the successful native and CLI freeze; no compiler workaround was made.
- `target/prepared/freeze.json` preserves manifests and logs. Frozen `README.md`, `run.py`, `cli.py`, `support.c`, generated sources, pins, executables and recorded IR were not edited for this report.

## Code size

PE `.text` values below were decoded from the binaries and reconciled against the preparation records. Virtual size captures actual section content; raw size includes file-alignment padding. Each helper was already inlined into the hot loop by O2; the removed bytes belong to residual definitions, not fewer operations in that loop.

| Case | Mode | Virtual old → new | Saved | Raw old → new | Saved | Residual helpers old → new |
|---|---|---:|---:|---:|---:|---:|
| small_f32 | gc | 168878 → 168846 | 32 | 168960 → 168960 | 0 | 1 → 0 |
| small_f32 | no_gc | 158238 → 158206 | 32 | 158720 → 158208 | 512 | 1 → 0 |
| chain_f64 | gc | 169822 → 169310 | 512 | 169984 → 169472 | 512 | 16 → 0 |
| chain_f64 | no_gc | 159182 → 158670 | 512 | 159232 → 158720 | 512 | 16 → 0 |
| bits_u64 | gc | 168942 → 168814 | 128 | 168960 → 168960 | 0 | 8 → 0 |
| bits_u64 | no_gc | 158302 → 158174 | 128 | 158720 → 158208 | 512 | 8 → 0 |
| repeated | gc | 168910 → 168910 | 0 | 168960 → 168960 | 0 | 1 → 1 |
| repeated | no_gc | 158270 → 158270 | 0 | 158720 → 158720 | 0 | 1 → 1 |
| nohelper | gc | 168846 → 168846 | 0 | 168960 → 168960 | 0 | 0 → 0 |
| nohelper | no_gc | 158206 → 158206 | 0 | 158208 → 158208 | 0 | 0 → 0 |

Both `repeated` and `nohelper` have exact old/new `.text` equality in GC and noGC. Those four comparisons are A/A controls; their timing changes are not attributed to internalization.

## Supplementary long execution cohort

The first 32-round observations were sometimes only tens of microseconds, with large movements even in identical-code controls. They are retained below. The supplementary cohort increased only the opaque runtime round input to 4096 (128× more rounds); n remains 4097. `long.py` copied the prepared manifest, added its own and origin-manifest hashes, and called the frozen runner with the very same executable paths and hashes. No binary/source rebuild or short-result replacement occurred.

Each cohort has ten case/memory groups, eight alternating ABBA/BAAB blocks, two observations per arm per block: 320 samples. Ratios are old/new pooled medians; favorable blocks compare the two per-arm medians inside each block. A ratio above one favors the candidate.

| Case | Mode | Old median ms | New median ms | Old/new | Favorable blocks |
|---|---|---:|---:|---:|---:|
| small_f32 | gc | 5.90620 | 5.56120 | 1.062037 | 5/8 |
| small_f32 | no_gc | 4.91090 | 4.89490 | 1.003269 | 3/8 |
| chain_f64 | gc | 82.69320 | 82.58635 | 1.001294 | 3/8 |
| chain_f64 | no_gc | 81.91120 | 81.47815 | 1.005315 | 6/8 |
| bits_u64 | gc | 6.64565 | 6.61410 | 1.004770 | 3/8 |
| bits_u64 | no_gc | 6.31645 | 6.25055 | 1.010543 | 4/8 |
| repeated | gc | 7.70905 | 7.65105 | 1.007581 | 5/8 |
| repeated | no_gc | 7.56535 | 7.52375 | 1.005529 | 5/8 |
| nohelper | gc | 5.05415 | 4.90005 | 1.031449 | 4/8 |
| nohelper | no_gc | 4.99340 | 4.95930 | 1.006876 | 4/8 |

Directions remain mixed across blocks. For example, f32 GC has a 1.062× pooled ratio but only 5/8 favorable blocks, while the identical nohelper GC control has a 1.031× ratio and 4/8 favorable blocks. The long cohort does not establish a consistent throughput win; no material optimization-specific execution regression was isolated.

## Original short cohort — retained

| Case | Mode | Old median µs | New median µs | Old/new | Favorable blocks |
|---|---|---:|---:|---:|---:|
| small_f32 | gc | 44.70 | 49.35 | 0.905775 | 3/8 |
| small_f32 | no_gc | 40.35 | 60.30 | 0.669154 | 2/8 |
| chain_f64 | gc | 664.20 | 686.55 | 0.967446 | 4/8 |
| chain_f64 | no_gc | 674.85 | 661.90 | 1.019565 | 5/8 |
| bits_u64 | gc | 70.00 | 63.10 | 1.109350 | 6/8 |
| bits_u64 | no_gc | 44.10 | 44.20 | 0.997738 | 5/8 |
| repeated | gc | 61.25 | 79.45 | 0.770925 | 3/8 |
| repeated | no_gc | 67.65 | 82.75 | 0.817523 | 4/8 |
| nohelper | gc | 49.60 | 55.30 | 0.896926 | 3/8 |
| nohelper | no_gc | 33.65 | 43.85 | 0.767389 | 2/8 |

The nohelper A/A GC/noGC ratios are 0.896926/0.767389; repeated A/A ratios are 0.770925/0.817523. These apparent losses are retained as evidence of the short-cohort noise, not a causal regression claim.

## Compiler CLI cost

Separate debug-compiler `check -O2 --emit-mir --emit-llvm` cohort: five same-source cases, 160 observations plus ten warmups. Times include process startup and emission. Positive cost means slower candidate compilation. The repeated/nohelper LLVM control modules match exactly after CRLF normalization.

| Case | Old median ms | New median ms | New cost | Favorable blocks |
|---|---:|---:|---:|---:|
| small_f32 | 28.90795 | 28.46215 | -1.54% | 2/8 |
| chain_f64 | 41.10965 | 42.01960 | +2.21% | 3/8 |
| bits_u64 | 34.23380 | 33.38900 | -2.47% | 2/8 |
| repeated | 28.54005 | 29.16830 | +2.20% | 2/8 |
| nohelper | 25.73050 | 25.65285 | -0.30% | 4/8 |

All costs and mixed block directions are retained. The f64 sequence costs +2.21%; the unchanged repeated-call control also costs +2.20%. Negative pooled costs in other cases are not evidence of a general compiler speedup. No release-compiler cost claim is made.

## Replay and reporting

The recorded long-cohort invocation was:

```powershell
python -B projects/performance/small_calls/long.py
```

The wrapper refuses to overwrite `target/long`. Any future replay requires a separate output directory in a copied wrapper, leaving this wrapper, frozen inputs and retained observations intact. Run measurements serially only after gates/preparation/audits are complete and the coordinator releases timing. No additional measurements are required for this report.

Recompute tables from the existing artifacts without importing a runner, compiling or executing a binary:

```powershell
python -B projects/performance/small_calls/report.py
```

The data-only script checks input/binary/IR/log hashes and logs, matrix completeness, ABBA/BAAB order, exact field and round counts, PE controls, CLI stream hashes, pooled medians and all eight block ratios. It writes `target/report.json` (full numeric values and artifact hashes) and this file. An independent reviewer reconciles separately.
