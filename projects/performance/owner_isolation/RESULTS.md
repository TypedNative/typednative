# Owner returns: regression isolated, small-factory benefit confirmed

2026-11-26. Same isolated worktree, production compiler **6b5acb60 unchanged**.
The corrected measurement supports the bounded Phase15rev8 family. It does not
justify a padding policy, a new return ABI, broader owners or universal speedups.

## Decision

Keep the return-flag safety correction independently. Retain the bounded
Array/POD owner placement for integration review: its one-header reduction now
has reproducible throughput evidence for small factories in both memory modes.
Keep the current address/view/custom-Drop/public/unknown-call fences. Do not
advance true caller destination construction until a workload shows remaining
copies are important; larger buffers are dominated by other work here.

No compiler/runtime/allocator change was needed during this investigation. The
change is the benchmark method and its interpretation. No commit or merge.
Original unfavorable measurements remain immutable in `../owner_returns/target/`.

## Final corrected batch result

Active evidence: **`target/batch3/`**, four same-source compilers, strict generic
LLVM O2, GC and no-GC, default allocator. Compare **Drop-only / both**: the valid
safety correction is active on both sides, leaving owner placement as the factor.
Eight balanced samples/arm/group; every small-factory row below favored placement
in all eight blocks. Time includes building, consuming every field for checksum,
and complete lifecycle Drop. Full expected-field comparisons run separately.

| Mode | Elements/frame | Drop-only ns/frame | Both ns/frame | Ratio | Block ratio range |
|---|---:|---:|---:|---:|---:|
| GC | 1 | 348.36 | 171.79 | 2.028 | 1.798–2.168 |
| GC | 17 | 546.71 | 339.16 | 1.612 | 1.483–1.724 |
| no-GC | 1 | 73.12 | 41.72 | 1.753 | 1.577–2.010 |
| no-GC | 17 | 113.25 | 85.18 | 1.330 | 1.074–1.913 |

The empty edge case favored placement6.221x GC/1.918x no-GC. It is not the main
workload claim. Larger512/4096-element factory ratios are1.019–1.084, with mixed
blocks; do not claim a stable large-buffer gain from those medians alone.
Fresh-fill/reuse control medians range0.954–1.068, with mixed block signs and
retained outliers. The old systematic60–80% control slowdown is absent. At GC
fresh-fill4096, final ratio is0.974, versus0.872 in the confounded first batch.
This is a bounded observation, not proof that every application is unaffected.

All sizes, modes, controls and block ranges: [MEDIANS.md](MEDIANS.md) and
`reports/owner-isolation/verified-results.json`. Normalized ns/frame is only a
reporting unit; batches have shared lengths within each comparison, not across
different sizes/modes. No timing overhead was subtracted and no samples discarded.

## What caused the old observations

**The original no-GC slowdown reproduces.**384 fresh samples reran the exact old
executables and segmented128-frame clock code, n0/512, three policies, both modes.
At n0 no-GC baseline/candidate ratios were0.589 factory,0.558 fresh fill,0.594
reuse. This was not dismissed as noise or a stale binary.

**Layout affects the instrumented path.** Optimized object and saved-executable
inspection proves only factory instructions change. Factory shrinks542→488
bytes; all following code shifts48 bytes. Fill instructions are byte-identical.
Main/independent retain identical object bytes/relocations, with changed linked
displacements. The saved images were reproduced byte-for-byte after normalizing
only the COFF timestamp, so this is actual executable-layout evidence.

A candidate with48 NOP bytes before fill keeps candidate factory instructions
but restores all shared mapped symbol addresses to baseline. Roundtrip, padding
removal and relocation proofs precede execution.216 balanced no-GC observations
and45 full-field checks passed. For n0, medians in milliseconds were:

| Policy | Original baseline | Original candidate | Candidate + diagnostic gap |
|---|---:|---:|---:|
| Factory | 0.31535 | 0.57565 | 0.31085 |
| Fresh fill | 0.30825 | 0.57145 | 0.32565 |
| Reuse | 0.16325 | 0.36350 | 0.16970 |

This intervention establishes layout sensitivity of that segmented measurement;
it does not identify a cache, branch-predictor, clock/API or frequency mechanism.
Addresses are link-time RVAs/preferred VAs; runtime ASLR addresses were not sampled.
An A/A path control also reconstructed the unmodified candidate in the same
diagnostic directory. It remained slow while its padded counterpart recovered
control timings, excluding a simple output-directory explanation. No padding is
added to production. The corrected batch reads the clock twice,
with environment/frequency cached beforehand. Separate old/cached-clock controls
retain the cost and layout sensitivity instead of silently subtracting it.

Not every diagnostic control normalizes: in final batch3 the GC old-clock
operation control still differs **2.044x** (Drop-only11647.63 versus both5697.53
ns per four clock operations). The cached-clock control is90.57 versus90.05ns,
ratio1.006. No-GC old/cached-clock ratios are0.985/0.989. Those are retained
instrumentation-path observations, not factory improvements or universal parity.

**The first whole-batch GC control had a second confound.** `batch2` includes an
outside-timer `independent()` prelude that calls the experimental factory twice.
It leaves different prepared state even for the subsequent caller-fill control.
GC fresh-fill4096 regressed about14.6% (ratio0.872), all eight blocks. Restoring
layout alone did not remove it: the follow-up144-sample probe still had ratio0.896
for the padded candidate, versus0.874 without padding.

The next probe changes only the relocation target of the prelude call from
`independent()` to the existing no-op `or_begin`. Whole object instruction bytes
and section layouts remain identical; exactly one relocation target changes.
Five-way balanced200 observations,20 field checks and one mutation rejection:

| GC fresh-fill4096 comparison | Drop / both |
|---|---:|
| Original prelude retained | 0.846 |
| Prelude omitted | 1.021 |
| Prelude omitted, code addresses restored | 1.001 |

The outside-interval preparation is therefore causal for that control result.
Heap, stale conservative roots, register/cache state and their precise interaction
were not individually profiled; no collector bug or exact GC mechanism is claimed.
This can matter to a real application with such preparation, so the negative is
retained rather than erased. It does not isolate the fill kernel's instruction cost.

A second A/A check places unmodified roundtrip and skip-prelude images in the
same directory. Fresh-fill4096 retains a0.904 ratio with the prelude, versus1.002
without it and1.004 without it plus restored layout. This supports the prelude
intervention independently of executable output location.

**`batch3` fixes the measurement.** The prelude executes only when cached
`OR_VERIFY` is true. Functional cases still validate both independent owners;
stock timing starts without that factory-dependent preparation. Workload source
and helper are identical across the four arms. The final1152-sample matrix is a
fresh directory, not a filtered or refreshed version of batch2.

## Ownership, counts and provenance

The matrix has neither/Drop-only/placement-only/both variants, compiled in a
copied source workspace with a separate Cargo target. Root compiler sources are
unchanged (360 input hashes checked). Negative Drop controls execute only the
previously validated direct-constructor native workload. The broken named-owner
form is checked through MIR only: returned-local flag true for none/owner,
false for drop/both. No invalid named-return native access is run.

Four historical-endpoint comparisons produce **raw identical LLVM** for the
same batch2 source: original3a7f6206 versus none, original6b5acb60 versus both,
GC/no-GC. Stock `none/drop` and `owner/both` have identical actual `.text`/layout
and normalized complete images in batch2; the safety fix is inactive in this
valid direct-return workload, not unnecessary generally.

For n17/three frames, expected and observed in both modes:

| Policy | No placement total events | Placement total events | Payload requests |
|---|---:|---:|---:|
| Direct factory | 6 | 3 | 3×544 bytes |
| Fresh caller fill | 3 | 3 | 3×544 bytes |
| Reuse caller storage | 1 | 1 | 1×544 bytes |

The factory removes3×40-byte handle requests. Payload allocation remains.
No-GC release counts balance; GC free_count0 follows its existing contract.
These are TN-domain events, not all mallocs, resident memory or sweep bytes.
No owner becomes Copy. Existing value-return ABI remains; this is stage1,
not construction into caller destination storage.

Evidence totals, kept separate by scope:

- Final batch3:1152 stock observations,292 calibration observations,264 positive
  functional/count cases,8 checksum-preserving field-swap rejections.
- Initial batch2:1152 stock,284 pilots,264 positive cases,8 mutation rejections.
- Original replay384, old no-GC layout216, GC layout144, setup-state200 stock
  observations, plus392 A/A path-control observations:3640 stock observations
  across all studies.
- Layout/setup probes add77 positive field checks and3 mutation rejections;
  path controls add44 positive checks. Total649 clock-disabled positives and
  19 mutation rejections across the study.
- Two batches have49/54 hashed artifacts; assembly/proof manifests add their
  own input/output hashes and exact command logs. `report.py` recomputes medians,
  ordering, checksums, counts, pilot/sample totals and production-source identity.

Initial `batch1` preparation stopped before timing because stock and counted
runtime objects shared one cache; its guard rejected the ambiguity. Separate
mode/kind caches fixed preparation. All failed attempts and unfavorable data
remain. No compiler or runtime source was patched during this study.

## Limits and next work

No pinned CPU affinity or hardware-counter attribution; ordinary host activity
and outliers remain. Eight samples/arm are evidence for these workloads, not a
universal estimate or significance claim. Batches target≥5ms,10ms preferred,
cap2million frames; the empty-call controls hit the cap near2ms and one GC reuse
observation was4ms. Pilots are separate, retained, never promoted to final samples.

The final checksum consumer is timed and touches every field. Full expected-field
oracles run separately; final absolute times are not comparable to the old
segmented intervals which excluded audit execution. Samples share batch length
within a comparison. Large-buffer medians and a few-percent control differences
need application profiling before claiming a benefit or regression.

No new pool is justified for the prior ECS. Its public/raw-pointer factories
remain outside this bounded owner proof, and no new ECS speedup is claimed.
The next compiler opportunity should come from measured remaining copies or
another frequent small-owner family with a separate alias/Drop proof.

Independent read-only review found no critical blockers, checked the causal/path
controls and final reporting, and required the old-clock2.044x observation above
to remain explicit. Its conclusion is bounded integration review, not a universal
speedup or a hardware/collector-mechanism diagnosis.

## Scoped integration validation

The figures above describe their recorded compiler snapshots. The subsequent
integration selects the Drop correction and Phase15rev7/rev8 storage work while
excluding other pending compiler and allocator changes. Fresh whole-lifecycle
owner/native-control measurements and full gates for that selection are recorded
in the [integration delivery](../../../docs/status/owner-integration-delivery.md).
Its `integration_bench.py` accepts explicit immutable baseline/candidate compilers;
both arms retain the Drop correction. Earlier unfavorable observations remain
part of this study and are not replaced by the integration run.
