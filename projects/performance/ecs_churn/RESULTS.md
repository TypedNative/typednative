# ECS churn: reserve and reuse; no component pool warranted

Completed2026-11-26. One authorized serial stock timing trial, baseline compiler
`3a7f6206914f999cc9c730c05c7fcdbe1d2c109bf389797fab8882939e79dce0`.
Generic LLVM O2, no-GC stock timings; both GC and no-GC full-field correctness
checks. Active evidence: `target/baseline3/`. No production/reference ECS edits,
pool implementation, compiler candidate comparison or further trials.

## Stock timings

Each observation performs **four worlds or four query passes**, not the original
reference executable's80-world process. Each row has16 serial ABBA blocks,
32 fresh-process observations/arm. A/B is median A divided by median B. Timed
intervals include construction/movement/Drop as specified; all-field audits sit
outside intervals. Counter/observer binaries are separate from stock.

| Entities | Matched comparison A → B | A median ms | B median ms | A/B | Block ratio range |
|---:|---|---:|---:|---:|---:|
| 4096 | Unreserved world+query → reserved reference world+query | 0.66950 | 0.51905 | 1.290 | 0.978–2.007 |
| 50000 | Unreserved world+query → reserved reference world+query | 5.77960 | 4.04590 | 1.429 | 1.264–1.639 |
| 4096 | Rebuild query each pass → cached query reset/reuse | 0.03385 | 0.00915 | 3.699 | 1.551–5.011 |
| 50000 | Rebuild query each pass → cached query reset/reuse | 0.49230 | 0.09680 | 5.086 | 4.001–6.133 |

Reservation favored the reference in15/16 blocks at4096 and16/16 at50000. Query
reuse favored caching in all16 blocks at both sizes. These are this workload's
observed comparisons, not universal/statistical speedup claims. Clock overhead,
short phase durations and ordinary background activity remain in the samples;
none were removed. No second trial or pool prototype was run.

The world pair times full world construction, plan construction, one movement
and both Drops for every cycle. **The query pair retains one world**: A includes
each plan build, movement and query Drop; B includes only query reset/movement.
World setup, cached plan setup and final retained cleanup are outside that pair's
timing but included in lifecycle counts. Thus5.086x is a repeated-query scope
result, not5.086x whole-ECS throughput. Retained worlds accumulate four movements;
recreated worlds each receive one, and independent oracles reflect that. The
two pairs must not be combined into a single speedup.

At50000, separate phase medians over four cycles/passes were:

| Case | World build ms | Plan build ms | Movement ms | Timed Drop ms |
|---|---:|---:|---:|---:|
| Unreserved world+query | 4.77100 | 0.29090 | 0.09615 | 0.58150 |
| Reserved world+query | 3.18450 | 0.32695 | 0.08220 | 0.42675 |
| Retained world/rebuilt plan | excluded | 0.35565 | 0.08700 | 0.05105 |
| Retained world/cached plan | excluded | excluded | 0.09680 | excluded |

Phase medians do not add exactly to the median total. Plan construction alone
was not faster in every reserved comparison, and cached movement alone was not
faster than rebuilt-query movement. Avoid attributing every difference to malloc
or to a faster movement loop; reuse removes plan construction/Drop work.

## Allocation denominators and pool decision

The **actual reference already reserves world storage and the query plan**. Its
churn rebuilds/drops the entire world each cycle and has no despawn path. No
component is a separately heap-allocated per-entity object: Position/Velocity,
Player and Transform occupy dense arrays. The no-reserve case is the explicit
local comparison, not a claim that the reference lacks reservation.

Exact no-GC counts at50000 entities, **four complete worlds/cycles**:

| Allocation domain | Unreserved, four worlds | Reserved reference, four worlds | Reserved per world |
|---|---:|---:|---:|
| World Array backing, including growth/remap requests | 784 | 52 | 13 |
| Query-plan Array backing, including growth/remap requests | 64 | 4 | 1 |
| Compiler world-owner temporary,528 bytes each | 4 | 4 | 1 |
| Compiler plan-owner temporary,40 bytes each | 4 | 4 | 1 |
| **Total events** | **856** | **64** | **16** |

Counts include successful remap's logical replacement event, not just fresh
malloc calls. All no-GC events have matching releases. Reserved world backing
requests2,400,000 bytes/world and query backing200,000 bytes/query; owner requests
are separate528+40 bytes. Four cycles request10,400,000 cumulative backing bytes
and2,272 owner bytes, not10.4MB retained or leaked. Zero-size requests are counted
as events but0 requested bytes; physical minimum blocks/metadata are excluded.

For a **single retained world and four query passes**:

| Scope | Rebuild each query | Cached query |
|---|---:|---:|
| One-time world setup:13 backing +1 compiler owner | 14 events | 14 events |
| Query construction over whole scope | 4 backing +4 owner | 1 backing +1 owner |
| **Whole lifecycle total, including setup/cleanup** | **22 events** | **16 events** |
| Allocations during movement phase | 0 | 0 |
| Allocations after setup with cached query | n/a | 0 |

Retained world plus cached plan has a bounded **2,600,000-byte backing payload**
budget during scope, released at final Drop. Caching assumes unchanged storage
topology: raw query pointers must not survive structural changes/reallocation.
Keeping a world across passes is an alternative lifetime, not a semantic
replacement when an application actually needs a fresh world each cycle.

**Decision: do not implement a component pool from this evidence.** Preserve
the reference's reserve/cached-plan pattern; reuse whole plans/storage where the
application lifetime permits. No measured per-entity object malloc demand exists
for a component pool to solve. A future variable-lifetime allocation workload
could justify another allocator decision, but it is not supplied by this ECS.
This study does not isolate malloc's share of total time or rule out every
possible buffer-pool benefit; no such feature is warranted by these observations.

Owner-return slots are a separate, concrete compiler target: named IR identifies
one528-byte world temporary and one40-byte plan-owner temporary per reconstructed
cycle. Histograms corroborate their sizes independent of N; both release inside
their factory phase. Removing those two temporary allocations would not remove
the14 backing blocks/world+query or guarantee an ECS speedup. Parent owns that
compiler work; no owner-return candidate is measured here. Detailed exact
histograms/lifetime limits remain in [COUNTS.md](COUNTS.md).

## Validation, timing window and identity

- Five binaries: GC/no-GC stock/counted, plus isolated no-GC observer.
- 80 positive boundary cases and20 rejected compensating x+1/y-1 mutations.
- 24 large diagnostic executions, with exact histogram/byte models for eight
  no-GC observations; GC counters are not interpreted as deterministic frees.
- 256 stock observations: four pair/size groups,64 samples/group,16 ABBA blocks.
- 360 positive executions total, **405,390,940 field comparisons**, including
  **370,438,144** audited outside stock timing intervals. GC accounts for40
  positive executions; no-GC accounts for320 including the observer and timings.
- Every raw stock log/oracle, ABBA order, sample ns sum, arm median and ratio
  was independently recomputed; all34 input/object/binary hashes validate.

Parent authorized timing after an explicit Russell CPU-quiet handshake. Russell
confirmed driver/native jobs finished and held new builds; parent reported only
reads/docs during the window. Russell was notified timing-complete immediately
after the256-observation run so builds could resume. No system-wide idle state
or continuous CPU monitoring was claimed. No more stock windows are required.

The full reference source is a byte-identical prefix of the local ECS module;
the reserved/retained cases call reference build_world directly. The diagnostic
IR alone redirects selected owner/default-backing routes and links the exact
stock runtime object produced by the pin. It does not observe all C malloc/free,
OS pages or GC sweeps. No production runtime source modification or GC leak claim.

Artifact SHA256 in `target/baseline3/`:

| Artifact | SHA256 |
|---|---|
| manifest.json | `f6050d1c38711e3530326d92c9c1a9b979473dc58d5d80cc3f947561695804a6` |
| samples.jsonl | `a28c0ad52e86d73ed7bb14a0ee3cdc2e419d7ea059becf1bd49f46d637af503e` |
| summary.json | `5c1d6d2888e3c1efc145333e2111d19d0922905bf05ef37cdb6b8a854c9bf959` |
| verification.json | `9f63f6dde47857ff81ee75b52afcdde461b3d53290d7702fa38f2034c716e016` |
| diagnostics.json | `2c80e13fc5795c6dbdde9416d1edc7212ba3e6a2fd3506e1a8218e98097a347a` |
| analysis.json | `9d07eca5730a5007e5dec201cd84a8e5d698a3525baa00f4c95f3d64921164b9` |
