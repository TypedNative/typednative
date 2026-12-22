# Decision from real churn counts: no component pool warranted

2026-11-26. Baseline3a7f6206; generic O2, GC/no-GC functional checks, no-GC
domain observer. This report records the separately collected **clock-disabled
count phase**; those phase ns remain0. The subsequently authorized stock run is
complete in [RESULTS.md](RESULTS.md), with256 observations. Keep these count
domains separate from the stock duration fields.

The source is the actual sparse-set ECS with13 retained world arrays and one
PV plan array. There is no per-entity component heap object or despawn path to
pool. In the existing reference, reserved arrays avoid repeated growth; cached
queries eliminate per-pass plan rebuilding. Recommend preserving those forms,
then advancing compiler owner return slots, not introducing an object pool.
A future allocator pool would need evidence from actual variable-lifetime
allocation demand absent here. No pool implementation or spec decision is made.

## Exact no-GC domains over four cycles/passes

Owners are compiler allocation entry calls; backing is Array default allocation
requests, including successful remap replacement events. All shown events have
matching releases; outstanding at completed scope is0 for both domains.

| N | Workload | Owner events | Owner requested bytes | Backing events | Backing requested bytes |
|---:|---|---:|---:|---:|---:|
| 4096 | Rebuild, no reserve | 8 | 2272 | 624 | 1701984 |
| 4096 | Rebuild, reserve | 8 | 2272 | 56 | 851968 |
| 4096 | Retain world, rebuild plan | 5 | 688 | 17 | 262144 |
| 4096 | Retain world and cached plan | 2 | 568 | 14 | 212992 |
| 50000 | Rebuild, no reserve | 8 | 2272 | 848 | 27261024 |
| 50000 | Rebuild, reserve | 8 | 2272 | 56 | 10400000 |
| 50000 | Retain world, rebuild plan | 5 | 688 | 17 | 3200000 |
| 50000 | Retain world and cached plan | 2 | 568 | 14 | 2600000 |

At N50000 reserved reconstruction requests13 backing arrays/world plus one
200000-byte pair plan, and two owner temporaries/cycle. Of10400000 backing bytes,
9600000 are four world constructions and800000 four plans. Keeping the world
reduces setup to2400000 bytes once; four rebuilt plans still request800000.
Caching the plan requests200000 once and reuses it for all passes. Every case
has **zero allocations in movement phase4**. Cached world/query has zero owner
or backing allocation events after setup; its14 backing blocks are released in
query/world Drop, with a2.6MB payload retention budget in scope.

Reserve versus no-reserve changes growth, not component semantics. The independent
model enumerates the13 world arrays plus plan, initial zero-size requests and
capacity4 doubling for unreserved arrays; exact counts/size histograms/requested
bytes match all eight observed cases. Reserved sizes use hints, including full
entity capacity for each sparse index. Cumulative requested bytes are not peak
RSS, live OS allocations, payload copy volume or leaked bytes. A native in-place
remap can contribute a logical request without a new malloc.

## Compiler-owner return-slot evidence

Named IR for `build_world` (and the local no-reserve analogue) contains a
528-byte `tn_alloc`; `query_pv_with_capacity` contains a40-byte `tn_alloc` for
its named returned Array owner. The executed owner histograms contain exactly
those sizes, independent of N. Both are released inside the respective factory
construction phase before the final world/query payload is dropped. There is
no histogram evidence of per-entity owner allocation in this workload.

Owner temporary peak is one observed block/528 bytes. Its event-age maximum is
380 under N50000 no-reserve growth versus14 with reservation; that is observed
allocation/release event distance, not wall-clock lifetime. Backing wrapper peaks
are15 blocks/3407872 bytes for no-reserve versus14/2600000 reserved at N50000;
runtime-internal temporary copy overlap is not visible at wrapper boundaries.
Recent released addresses are reused in several phases, so repeated cycles are
not evidence of fresh OS page growth. The bounded recent4096-address measure is
process-specific and is not an application pool hit rate.

Return slots could target two small factory-owner allocations per reconstructed
cycle, or a40-byte plan temporary per rebuilt query. They do not eliminate the
reference's2.6MB backing payload or promise a material ECS speedup. Parent owns
that compiler work. For long-lived cached queries, all owner factory requests
already occur during setup, so component pooling targets the wrong lifetime.

## Correctness and diagnostic scope

Five binaries: GC/no-GC stock and counted, plus isolated no-GC observer. At
N0/1/17/257, all four workloads pass:80 positive executions and20 compensating
field-mutation rejections. N4096/50000 add24 positive diagnostic executions
(no-GC counters,GC counters,no-GC observer for each case). Together104 positive
executions audit34,952,796 fields. Each field and mapping is checked; no checksum
alone can hide a swapped component or lost position update.

At N50000, no-GC global allocation/free totals are856/856,64/64,22/22,16/16 in
case order; owner+backing observer domains reconcile independently. GC allocations
are856,64,22,16 and free_count remains0 by collecting runtime contract. No GC
leak, GC sweep count or full-process malloc conclusion is drawn from those zeros.

Instrumentation redirects only selected LLVM entry references in a diagnostic
copy; it links the pin's exact runtime object and observes no GC sweeps or
unrelated libc allocations. No production runtime change. Stock has no mem
counter instrumentation, counted binaries are distinct, and all clock helpers
remain disabled in these diagnostic executions. Stock construction/plan/movement/
Drop times are now reported separately in RESULTS.md; no diagnostic timing is
presented as stock throughput. The no-pool recommendation is unchanged.

Artifacts in `target/baseline3/`:

| Artifact | SHA256 |
|---|---|
| manifest.json | `f6050d1c38711e3530326d92c9c1a9b979473dc58d5d80cc3f947561695804a6` |
| diagnostics.json | `2c80e13fc5795c6dbdde9416d1edc7212ba3e6a2fd3506e1a8218e98097a347a` |
| analysis.json | `9d07eca5730a5007e5dec201cd84a8e5d698a3525baa00f4c95f3d64921164b9` |

The manifest validates34 input/object/binary hashes. `analysis.json` records
named IR locations, every expected allocation histogram and its analyzer hash.
All raw logs and exit codes remain, including preparation failures. No commits
or reference ECS edits; only this study directory changed.
