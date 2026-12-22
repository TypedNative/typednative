# Owner-return regression isolation

Follow-up to the retained unfavorable trial in `../owner_returns/RESULTS.md`.
No previous source snapshot, measurement or compiler is replaced. Production
compiler sources remain unchanged; this study controls the two existing changes.

`variants.py` copies the versioned source workspace into
`reports/owner-isolation/compiler-source`, then builds four same-source diagnostic
compilers in a separate Cargo target. The only controlled implementation changes
are the Phase16 return flag fix and Phase15 bounded owner placement. No new
language/storage rule, allocator, sret convention, pool, commit or merge is added.

| Label | Return flag correction | Owner placement |
|---|---|---|
| none | off | off |
| drop | on | off |
| owner | off | on |
| both | on | on |

The disabled-Drop versions are negative controls, not usable releases. Native
measurements use only the previously validated direct-constructor owner shape.
Known-broken named-owner returns are never executed with those controls.
`variants.json`, the source manifest and per-variant overlays retain hashes and
build commands; the copy step asserts that its inputs in the checkout stayed
unchanged through the builds.

## Changed measurement

`prepare.py` preserves the old factory/fill formulas but moves the clock outside
the entire batch, including setup and final Drop of reused storage. Stock has
no allocation-counter calls. Environment and clock frequency are read once
before the interval; each workload batch has two clock reads, not four per frame.

During stock timing, a separate C object consumes every payload field and both
metadata fields to produce a checked whole-batch checksum, without validating
expected field values inside the interval. Separate clock-disabled executions
check every field against independent formulas. A compensating field swap must
be rejected despite preserving the sum. No n0 path dereferences an element.
Unlike the old segmented study, the timed batch includes checksum consumption;
absolute durations are therefore not directly comparable between the studies.

Three workloads retain their meanings: fresh direct factory, fresh caller fill,
and caller storage reuse. Extra controls measure the old clock operations,
a scalar loop with an opaque external identity call, and cached clock operations.
The clock controls are calibrations, not exact replicas of old TN call layout.

Initial verification covers four variants, five sizes, both memory modes and
stock/counted binaries, plus clock/empty controls:264 positive processes and
8 sum-preserving mutation rejections. Expected allocation/free budgets are
asserted independently of checksums. All no-GC full-cycle counts must balance;
GC free_count stays zero by contract. Counters measure TN events, not all mallocs
or resident memory. Verification processes include a prelude with two independent owners. In final
stock processes that prelude is disabled through cached OR_VERIFY, so it cannot
prepare different heap/stack/cache state before a control measurement.

Timing uses eight four-way Williams-square blocks per group: every variant has
each position twice, every ordered predecessor pair occurs twice. Calibration
selects one shared batch length using all variants, aiming for at least5ms per
process (10ms target, cap2million frames). Pilot samples remain separate; none
are promoted to final observations or silently discarded as outliers.
Final timing is enabled only after builds/verification and assembly compilation
finish. All artifacts and exact used scripts are pinned in immutable manifests.

The legacy replay reruns the original two executable snapshots with unchanged
128-frame segmented timing at n0/512, both modes and three policies, in alternating
ABBA/BAAB blocks. It checks whether the original negative reproduces before any
new-batch throughput interpretation. The original trial is retained regardless.

## Commands

```powershell
python projects/performance/owner_isolation/variants.py
python projects/performance/owner_isolation/run.py self-test
python projects/performance/owner_isolation/run.py build --out projects/performance/owner_isolation/target/batch3
python projects/performance/owner_isolation/run.py verify --out projects/performance/owner_isolation/target/batch3
python projects/performance/owner_isolation/run.py replay --timings-cleared
python projects/performance/owner_isolation/run.py measure --out projects/performance/owner_isolation/target/batch3 --timings-cleared
```

Final benchmark evidence: `target/batch3`. Initial `batch2` remains with its
confounded prelude and all unfavorable data. Causal setup/layout probes explain
why batch3 makes the prelude verification-only. Failed `batch1` remains: its guard
correctly rejected two stock/counted runtime objects in one cache. Batch2 uses
separate mode/kind caches. No timing ran from the failed preparation.

See [ASSEMBLY.md](ASSEMBLY.md) for exact original executable/object correspondence
and the diagnostic layout experiment. A smaller factory alone cannot establish
throughput, and identical unlinked control instructions do not establish an
identical linked layout. Stock outcomes and the final recommendation will be
recorded in [RESULTS.md](RESULTS.md), including negative and inconclusive observations.

## Selected integration check

`integration_bench.py` compares two explicitly supplied compiler binaries. Both
must contain the return-scope Drop fix. The baseline disables only the bounded
native Copy and owner-record placement extensions; the candidate enables them.
Keep binaries immutable and record their source revision and ablation patch.
The script records compiler, helper, generated source and executable hashes.

```powershell
python projects/performance/owner_isolation/integration_bench.py --baseline <baseline.exe> --candidate <candidate.exe> --out <new-output-directory> --stage build
python projects/performance/owner_isolation/integration_bench.py --baseline <baseline.exe> --candidate <candidate.exe> --out <same-output-directory> --stage measure
```

The build stage checks complete values, allocation/release budgets and deliberately
corrupted field oracles. Run measurement after other builds/tests have finished.
It uses eight alternating ABBA/BAAB blocks per group, separate stock/counter
binaries, a cached clock and a verification-only prelude. Native vec4 is a tiny
opaque-call factory control; its ratio does not predict a numerical kernel's
throughput. Preserve all control losses and block variation when reporting.
See the [integration delivery](../../../docs/status/owner-integration-delivery.md)
for selected-code results, source selection and gate provenance.
