# Local no-GC allocator performance comparison

## Final accepted policy: completed

2026-11-26. The single authorized final run on accepted32-KiB threshold pin
`3a7f6206914f999cc9c730c05c7fcdbe1d2c109bf389797fab8882939e79dce0`
completed in `target/threshold-final/`. Baseline remains
`52085ee6de1a09d441d863cf1cd730fd8c6a11dd5a8d773da8d61506646904b0`.
The two older studies below remain historical evidence, not final results.
No measured harness or generated-source bytes were edited, including whitespace.

Generic LLVM O2, no-GC,128 frames/sample,32-byte pointer-free rows. Each pair/size
has16 serial ABBA blocks,32 samples per arm. A/B above one favors B. Medians
are accumulated construction/Drop/reset milliseconds; field auditing and owner
constructor timing are separate. No sample pruning or additional final trial.

| N | A → B | A ms | B ms | A/B |
|---:|---|---:|---:|---:|
| 32 | Baseline → candidate System growth | 0.48515 | 0.49935 | 0.972 |
| 512 | Baseline → candidate System growth | 0.70745 | 0.63585 | 1.113 |
| 4096 | Baseline → candidate System growth | 13.75310 | 8.52620 | **1.613** |
| 32 | Baseline → candidate System exact control | 0.38495 | 0.45325 | 0.849 |
| 512 | Baseline → candidate System exact control | 0.46220 | 0.48355 | 0.956 |
| 4096 | Baseline → candidate System exact control | 1.18560 | 1.18800 | 0.998 |
| 32 | Candidate System exact → fixed exact | 0.35655 | 0.43885 | 0.812 |
| 512 | Candidate System exact → fixed exact | 0.50110 | 0.50290 | 0.996 |
| 4096 | Candidate System exact → fixed exact | 1.25060 | 1.11435 | 1.122 |
| 32 | Candidate System exact → cold arena | 0.42590 | 0.42055 | 1.013 |
| 512 | Candidate System exact → cold arena | 0.53635 | 0.48565 | 1.104 |
| 4096 | Candidate System exact → cold arena | 1.34430 | 1.27525 | 1.054 |
| 32 | Candidate System exact → warm arena | 0.37635 | 0.35865 | 1.049 |
| 512 | Candidate System exact → warm arena | 0.48920 | 0.52160 | 0.938 |
| 4096 | Candidate System exact → warm arena | 1.23295 | 0.98160 | 1.256 |

**Interpretation.** Large System growth improved in all16 final blocks,
A/B1.409–1.902, with a1.613 arm-median ratio (38.0% less measured time).
This agrees directionally with the preliminary threshold evidence. N32/N512
never reach native remap; no small-size remap gain is claimed. Their growth
block ranges0.491–2.048 and0.697–1.588 cross one. N32's candidate median remains
2.9% slower by elapsed time. The small branch/code-layout tradeoff is retained.

The no-growth control is an important limit: N32 candidate took17.7% longer,
N5124.6% longer, and N40960.2% longer by median. Its block ranges0.737–1.416,
0.424–1.468 and0.759–1.278 cross one. These controls and variation in repeated
candidate System-exact arms preclude a universal causal speedup claim. Ratios
from separate pairs or historical trials must not be combined as a matched pair.

Fixed/warm arena's N4096 medians favor locals by1.122/1.256, but their block
ranges0.876–1.494 and0.826–1.477 still cross one (11/16 and15/16 favor locals).
Small locals do not consistently win: fixed N32 is0.812 and warm N5120.938.
Cold arena is **not an established speedup**: although final medians are slightly
favorable, its block ranges0.628–1.469,0.618–1.690 and0.744–1.246 include losses
at every size; the initial-policy cold-arena medians were slower at all sizes.
Reduced allocation counts do not guarantee reduced elapsed time.

**Host conditions.** Parent cleared timing after the accepted pin's full gates:
nextest2305/2305,0 skipped,702.727s; corpus2297/0; build/check/clippy/fmt/docs/C
exit0; ledgerOPEN2,DRIFT0,REGRESSION0,ok208. Those are parent-reported gates,
not tests rerun by this benchmark worker. Parent reported no heavy jobs left;
browser/system or other-checkout formatting activity might remain. The host was
not asserted fully idle or continuously monitored. Background variability is
retained in all samples and controls, with no compensating extra trial.

**Final validation.**14 binaries,70 positive boundary executions,14 rejected
sum-preserving field mutations,21 pre-timing counters,960 stock observations,
and21 post-timing counters. All counted no-GC lifecycles balance, and pre/post
counter records are identical. This is1072 positive executions and794,262,184
full-field comparisons, of which760,217,600 are outside stock timing intervals.
All41 build-manifest hashes, exact pins, raw sample logs/checksums,15 ABBA groups
and arm medians/ratios were independently rechecked. Earlier manifests still
validate39/29 hashes; their artifacts are unchanged. GC was not benchmarked.

At N4096/128 frames, both System pins record1536 logical alloc/free pairs for
growth and256 for exact. Fixed records0 frame/lifecycle TN events; cold arena128;
warm arena0 frame events and1 lifecycle pair. External fixed malloc/free is
excluded. Warm retains131079 payload bytes under131136 budget; cold retains0;
fixed retains its131136 backing. Local live snapshots are1 and reset checks
require0 live/used afterwards. These are TN event/payload domains, not OS calls
or whole-process resident bytes. Constructor count0 here is not a compiler
return-placement guarantee. Owner-constructor timing stays in raw sample fields
and is excluded from the table; no isolated constructor speed claim is made.

Final artifact SHA256 values:

| Artifact in target/threshold-final/ | SHA256 |
|---|---|
| manifest.json | `80277f481cb732863f0e09d338756c2563063402c56c191e28b333bc927eb9f9` |
| samples.jsonl | `a1194b6e153bb6d61f79a639f37871388382fa258a89caf8ecd05e380b7185c3` |
| summary.json | `ebd8fe60ffc806900889ae473c11c2fb507d1e4a6bc67c13318222eb5ecd1271` |
| counters.json | `51f4121853df1f2f4756c51144ca328d6951709dc86b3e0df97ae478ca625f61` |

## Historical initial-policy diagnostic

**Not final delivery.** The single cleared run of the initial remap policy exposed
blocking small-growth regressions under ENG-5.2. Parent is revising the remap
threshold. `target/final3/` retains its original identity and all initial-policy
evidence; its historical directory name does not mean the revised policy passed.
The separately authorized preliminary threshold study is recorded below. The
eventual final matrix still requires its own pin, completed gates and clearance.

2026-11-26, Windows, generic LLVM O2, no-GC, 32-byte pointer-free rows, 128 frames
per observation. Baseline `52085ee6de1a09d441d863cf1cd730fd8c6a11dd5a8d773da8d61506646904b0`;
initial-policy candidate `e0f66ff4ed8c3e1a6972e98efc2a569f72f89b27c1c246153ffa901b8297e530`.
System source bytes match across compiler pins for both policies and both
stock/counted builds. Allocator constructor cost is separate from frame timing.

## Observed medians

A/B is median A divided by median B; above one favors B. Units are milliseconds
accumulated over 128 construction/Drop/reset intervals, excluding field audits.
Each row has 16 serial ABBA blocks, 32 observations per arm. All samples remain.

| N | Pair: A → B | A ms | B ms | A/B |
|---:|---|---:|---:|---:|
| 32 | Baseline → candidate System growth | 0.37550 | 0.58960 | **0.637** |
| 512 | Baseline → candidate System growth | 0.64300 | 0.83700 | **0.768** |
| 4096 | Baseline → candidate System growth | 13.03035 | 4.98120 | **2.616** |
| 32 | Baseline → candidate System exact control | 0.36085 | 0.36430 | 0.991 |
| 512 | Baseline → candidate System exact control | 0.49160 | 0.43675 | 1.126 |
| 4096 | Baseline → candidate System exact control | 1.33910 | 1.25360 | 1.068 |
| 32 | Candidate System exact → fixed exact | 0.39285 | 0.34850 | 1.127 |
| 512 | Candidate System exact → fixed exact | 0.42845 | 0.40700 | 1.053 |
| 4096 | Candidate System exact → fixed exact | 1.15495 | 1.00205 | 1.153 |
| 32 | Candidate System exact → cold arena | 0.36005 | 0.36920 | 0.975 |
| 512 | Candidate System exact → cold arena | 0.46930 | 0.50195 | 0.935 |
| 4096 | Candidate System exact → cold arena | 1.05950 | 1.07970 | 0.981 |
| 32 | Candidate System exact → warm arena | 0.40805 | 0.35320 | 1.155 |
| 512 | Candidate System exact → warm arena | 0.47995 | 0.41715 | 1.151 |
| 4096 | Candidate System exact → warm arena | 1.12745 | 1.09595 | 1.029 |

Initial candidate System growth took **57.0% more time at N32** and **30.2% more at
N512**, despite the large-N gain. Each small-growth ABBA block favored baseline:
block ratios ranged 0.485–0.879 and 0.594–0.967 respectively. At N4096 each growth
block favored candidate, range 2.073–3.116. These observations motivate the
parent's threshold correction; they do not justify accepting the regressions.

The exact-reserve no-growth control is not stable enough to infer universal
small gains: its block ratio ranges were 0.709–1.573, 0.836–1.557 and 0.771–1.421.
The repeated candidate System-exact arm also varied between neighboring pairs.
Fixed/warm-arena median ratios are workload observations, not established causal
speedups; every local-policy pair's block range crossed one. Cold arena had no
median improvement at these sizes. No second trial or outlier deletion was used.

## Host conditions and scope

Parent explicitly cleared this single timing run after full initial-pin gates.
Parent reported no cargo-nextest/clang jobs in its pre-run snapshot and promised
no heavy work during measurement. The host was **not established fully idle**:
browser/system activity remained, reported CIM CPU snapshots were 42/69 and the
largest one-second process delta was Firefox at about 0.23 CPU-seconds. These are
parent-reported observations, not continuous instrumentation of this run. ABBA
ordering reduces some drift but does not eliminate background variability.

This is local no-GC, pointer-free payload validation. System chunks are untraced
and cannot be the sole root for GC-managed objects. Erased Array allocator handles
do not establish thread-bound propagation; local-capability confinement remains
a trusted caller obligation. No pool/mimalloc experiment, allocator source change,
compiler change, commit or merge is part of this benchmark work.

## Correctness, counters and provenance

- 960 stock timing executions; 21 subsequent clock-disabled counter executions.
- 70 positive boundary executions and 14 rejected checksum-preserving field swaps.
- 21 earlier clock-disabled full counter runs; pre/post counter records match exactly.
- **1072 positive executions, 794,262,184 field comparisons**, including
  760,217,600 fields audited outside the stock timing intervals.
- All counted no-GC owner lifecycles balanced. All 39 build-manifest hashes were
  rechecked, every raw sample matched its log/checksum, and all 15 ABBA sequences
  and arm medians/ratios were independently recomputed from retained JSONL.

At N4096/128 frames, System growth records 1536 logical allocation/free pairs on
both compilers; exact System records 256. Fixed records zero TN frame/lifecycle
events (external backing malloc excluded); cold arena 128; warm arena zero frame
events and one lifecycle pair for warmup/final Drop. Warm arena retains131079
payload bytes under the131136 budget; cold retains0. These logical TN counters
are not OS malloc/realloc counts. Direct owner constructors recorded zero TN
allocation events in this fixture; this is not a general return-placement claim.

Raw sources, compiler snapshots, object/binaries, logs/exit codes, samples and
counter records remain under `target/final3/`. No bytes there were relabeled.

| Artifact | SHA256 |
|---|---|
| manifest.json | `c6f35a57b258ce8ed4931166d6df3a8b7d511956f4c79d2be19a8c85ec348749` |
| samples.jsonl | `3e0f94c5c84e7e36c2f4f4ed91ee56adf50efec2db09a4bb76f824dbc7210b0e` |
| summary.json | `3e39f50cf03aa7fe41a12ab02f5bf4e0a8b33d5a29a5c0e287a147b166bca903` |
| counters.json | `51f4121853df1f2f4756c51144ca328d6951709dc86b3e0df97ae478ca625f61` |

## Preliminary 32-KiB threshold study

**Exploratory, not final delivery.** Parent separately authorized exactly one
System-only trial after targeted native tests passed and reported no competing
parent heavy jobs. Candidate:
`3a7f6206914f999cc9c730c05c7fcdbe1d2c109bf389797fab8882939e79dce0`.
Parent's policy uses native remap for new_size>=32768 with align<=pointer size.
Baseline is unchanged. `threshold_probe.py` reuses run.build/load/verify/execute
in memory; run.py, prepare.py and every measured TN source retain their original
byte identities. Eight System-only binaries, 40 positive boundary executions and
eight rejected field-swap controls passed before the 640 stock observations.

Each row below retains16 ABBA blocks/32 samples per arm and128 frames/sample.
Both intermediates use the same existing System source, with dynamic N only.

| N | Final row payload | Growth baseline ms | Growth candidate ms | Growth A/B | Exact control A/B |
|---:|---:|---:|---:|---:|---:|
| 32 | 1KiB | 0.45755 | 0.48085 | **0.952** | 0.986 |
| 512 | 16KiB | 0.76125 | 0.57335 | **1.328** | 1.022 |
| 1024 | 32KiB | 4.59340 | 3.97450 | **1.156** | 0.997 |
| 2048 | 64KiB | 7.50325 | 4.52815 | **1.657** | 0.991 |
| 4096 | 128KiB | 12.51495 | 7.52975 | **1.662** | 1.009 |

The earlier57%/30% small-growth regressions did not repeat at that magnitude.
N32 still took **5.1% longer** by arm median (A/B4.8% below one); do not call it proven regression-free.
Its block ratios spanned0.574–1.939, crossing one, as did N5120.798–1.628 and
N10240.909–1.475. All N2048 and N4096 growth blocks favored candidate, spanning
1.276–1.749 and1.481–1.835. Exact-control arm medians are within2.2% of baseline,
but individual blocks still vary: ranges0.632–1.705,0.830–1.419,0.760–1.433,
0.843–1.313 and0.845–1.187 in size order. Browser/system background variability
was not excluded. Cross-trial ratios are not directly paired measurements.

Parent accepted the32-KiB policy and froze production pin3a7f6206 for full gates
and the separately cleared final matrix. N32 and N512 never reach native remap;
their ratios do not demonstrate a remap gain. The remaining branch/code-layout
overhead tradeoff at small sizes and background variation are explicit limits.
This preliminary evidence does not establish an
optimal cutoff or a universal speedup. No threshold sweep, additional fixture,
new local-policy measurement or second trial was performed.

Readback independently checked all640 sample checksums/raw logs,10 ABBA groups
and medians/ratios;505,413,632 timed-run field comparisons passed outside timing.
The old final3 manifest and all39 original input hashes still validate. This
study's29 input hashes include the added wrapper and collector sources; the
wrapper also records its own hash in threshold-provenance.json. No measured
source was edited. No post-timing counter matrix was requested for this System
policy probe; its counted boundary checks passed. Full final counters remain
part of the eventual standard matrix.

Raw evidence: `target/threshold-preliminary/`.

| Artifact | SHA256 |
|---|---|
| manifest.json | `ff0064e6478b0bd4e09244ea801eecdfabe9e122e55f9f2d01288b9f4259b7fd` |
| threshold-samples.jsonl | `2e042fb7416d65c95701f5845e89e96f2f478213318965056d68dc86989373a5` |
| threshold-summary.json | `20e9a977456e995f45c46938dac3425d7bfefc7a3019ec36834789c562289a82` |
| threshold-provenance.json | `d364d95c94afdf6614df427b42db49a3e6cdc9ff9d0566463d61e7c8ae824c56` |
