# Owner-return throughput isolation delivery

2026-11-26, `codex/borrow-safety-no-gc` on `be60071d`, uncommitted worktree.
The production compiler remains6b5acb60. This change fixes the measurement and
records a decision; it adds no compiler/runtime optimization or language rule.

The bounded owner placement has measured value for small factories. In the final
whole-batch comparison with Drop corrected on both arms, one-element factory
time improved **1.753x no-GC / 2.028x GC**;17 elements improved **1.330x / 1.612x**.
All eight blocks favored placement in those cases. The expected three-frame
allocation reduction remains **6→3**, removing three40-byte handles and retaining
three544-byte payload requests. Controls now vary around parity; large-buffer
factory results do not establish a stable general improvement.

Decision: retain the small, proven Phase15rev8 Array/POD family for integration
review and keep the Drop correction independently. Preserve its current alias,
address, custom-Drop, capture, public and unknown-call exclusions. Do not add
production padding, a pool, or true caller destination construction on this
evidence. No commit or merge was requested or made.

## Evidence chain

1. Four diagnostic compilers were built from one copied workspace, toggling only
   the return flag correction and owner placement. Compilation uses a separate
   Cargo target;360 production crate/Cargo input hashes remain unchanged.
2. Four raw-LLVM comparisons prove historical endpoints match the matrix:
   original3a7f6206→none, original6b5acb60→both, in GC/no-GC. The valid factory
   benchmark has identical normalized images for none/drop and owner/both in
   the initial batch. This does not weaken the independently needed Drop fix.
3. The original unfavorable no-GC result reproduces with unchanged old binaries.
   A diagnostic48-byte gap restores link-time code addresses and control timings
   while retaining candidate instructions. This establishes layout sensitivity
   in the segmented clock path, not a specific cache/predictor/API mechanism.
4. The first whole-batch GC fill control retained a factory-dependent validation
   prelude outside timing. Padding alone did not fix it. Changing only that
   prelude call's relocation target to a no-op restored control parity, including
   with layout restored. Heap/root/register/cache preparation is causal; its
   exact internal mechanism was not profiled.
5. Final batch3 caches environment/frequency once, times complete batches with
   two clock reads, and executes the independent-owner prelude only in functional
   validation. Every stock frame contributes all fields and metadata to a checked
   checksum; separate clock-disabled cases check every expected field.

The two interventions explain different observations. Original negatives remain
valid observations for those executable/preparation conditions and are retained.
This is not evidence that placement always speeds up arbitrary warmed applications.
Microarchitectural attribution, precise conservative-GC state and other hardware
remain outside the completed study.
The deliberately retained old-clock GC control still differs2.044x; the cached
clock control is1.006x. This is not a claim that every control or old context
became identical. Independent review found no critical blockers and required
that limitation to stay explicit.

## Validation and artifacts

- Final batch3:1152 stock samples,292 pilots,264 positive functional/count cases,
  8 checksum-preserving mutation rejections,54 hashed input/build artifacts.
- Initial batch2:1152 stock,284 pilots,264 positives,8 mutation rejections.
- Causal/replay/path studies:1336 stock observations,121 additional positive cases,
  3 mutation controls. Total3640 stock observations across separate scopes.
- Four MIR-only Drop controls check the invalid return-lifetime variant without
  executing invalid named-owner native accesses.
- Python self-checks, native C warnings-as-errors builds, full-field/budget checks,
  source/hash guards and independently recomputed summaries pass. Windows x64,
  generic LLVM O2; no pinned CPU affinity, outlier removal or overhead subtraction.
- Current-session ledger on unchanged6b5acb60: exit0, **OPEN2/DRIFT0/REGRESSION0/ok208**;
  audit exit0. Status/self-test and whitespace checks are recorded in
  `reports/owner-isolation/`. The2 existing open gaps are A41-15 and A54-19.
- The preceding full gates for the unchanged production pin remain2308/2308
  nextest and2302/2302 corpus plus doctests/build/check/clippy/fmt/frozen-C. They
  were not repeated for this measurement-only change; no fresh full-gate claim.

Detailed medians, ranges, limitations and reproduction:
[RESULTS.md](../../projects/performance/owner_isolation/RESULTS.md),
[MEDIANS.md](../../projects/performance/owner_isolation/MEDIANS.md),
[ASSEMBLY.md](../../projects/performance/owner_isolation/ASSEMBLY.md).
Machine-readable recomputation: `reports/owner-isolation/verified-results.json`.
Private compiler controls: `reports/owner-isolation/variants.json` and overlays.
No old report, source snapshot, failed preparation or unfavorable sample was replaced.

```yaml
spec_ref: "Phase15rev8 frozen P15.5.1i; Phase16rev15 frozen; measurement-only follow-up"
files_changed:
  - path: projects/performance/owner_isolation/variants.py
    why: "Isolated same-source 2x2 compiler controls without production edits."
  - path: projects/performance/owner_isolation/prepare.py
    why: "Whole-batch workload and verification-only independent-owner prelude."
  - path: projects/performance/owner_isolation/support.c
    why: "Cached clock/configuration, independent full oracle, checksum consumption and clock controls."
  - path: projects/performance/owner_isolation/run.py
    why: "Immutable build/verify/timing stages, budgets, four-way balance and legacy replay."
  - path: projects/performance/owner_isolation/inspect.py
    why: "Optimized object and exact saved-executable correspondence/layout evidence."
  - path: projects/performance/owner_isolation/inspect_gc_layout.py
    why: "Separate padding-only GC diagnostic with byte/relocation/address proofs."
  - path: projects/performance/owner_isolation/layout_replay.py
    why: "Original no-GC layout causal experiment."
  - path: projects/performance/owner_isolation/gc_layout_replay.py
    why: "Preserve the unfavorable large-GC control and test padding alone."
  - path: projects/performance/owner_isolation/setup_probe.py
    why: "Relocation-only prelude intervention, keeping measured loop/layout fixed."
  - path: projects/performance/owner_isolation/path_controls.py
    why: "A/A unmodified roundtrips and same-directory setup interventions exclude simple path confounds."
  - path: projects/performance/owner_isolation/parity.py
    why: "Raw historical-endpoint LLVM equivalence."
  - path: projects/performance/owner_isolation/report.py
    why: "Recompute stock medians/order/checksums, source identity and summary artifacts."
  - path: docs/plans/owner-return-isolation-plan.md
    why: "User-authorized investigation and verification checklist."
  - path: docs/status/phase-15.md
    why: "Synchronize measured status, phase banner, index, roadmap and prior report follow-up links."
invariants_preserved:
  - "All production compiler/runtime/library inputs and the6b5acb60 pin remain unchanged."
  - "Owners stay non-Copy; buffers, allocator provenance, ABI, loans and Drop policies remain."
  - "No I3, pool, new destination convention, broad owner-family extension or production padding."
  - "Broken named-return negative controls are inspected through MIR only."
  - "Stock counters are disabled, full oracles are separate, and unfavorable evidence stays immutable."
spec_gaps_found: []
tests_added:
  - "Oracle/parser and balanced-order self-checks."
  - "Two264-positive/8-negative matrices with independently checked allocation/release budgets."
  - "77 field checks and3 mutation rejections for layout/setup diagnostics."
  - "Four MIR flag controls and four raw-LLVM endpoint equivalence checks."
commands_run:
  - cmd: "variants.py; run.py self-test/build/verify"
    result: pass
    note: "Four offline compiler builds; final source snapshots and all native oracle/budget checks pass."
  - cmd: "run.py replay/measure; layout_replay.py; gc_layout_replay.py; setup_probe.py"
    result: pass
    note: "3640 retained stock observations plus576 separate pilots; passing checks do not imply every performance outcome is favorable."
  - cmd: "Initial batch1 build"
    result: fail
    note: "Guard rejected ambiguous shared stock/counted runtime cache; fresh mode/kind caches used thereafter, no batch1 timing."
  - cmd: "report.py; Python compilation; C syntax warnings-as-errors; status/self-test; whitespace"
    result: pass
    note: "Final verification logs retained in reports/owner-isolation."
  - cmd: "reverify_gaps.py --tn reports/ecs-owner-returns/tn-final.exe; audit_consolidate.py"
    result: pass
    note: "Fresh session baseline exit0, OPEN2/DRIFT0/REGRESSION0/ok208; production sources unchanged thereafter."
  - cmd: "Full workspace gates"
    result: skipped
    note: "Measurement-only change; unchanged source/pin retains preceding2308/2308 and2302/2302 evidence, not claimed as a new run."
metrics_exceeded:
  - rule_id: ENG-3.3
    value: "Fixed matrix/calibration traversal has four nested loops."
    justification: "Keep the serial measurement protocol visible; no general benchmark/dispatch framework added."
  - rule_id: ENG-3.5
    value: "execute has8 explicit arguments including two booleans."
    justification: "Small diagnostic helper; direct native inputs and execution controls stay visible rather than introducing artificial configuration types."
open_risks:
  - "Exact hardware cause of layout sensitivity and precise prepared GC/root/cache state remain unprofiled."
  - "Eight samples/arm and ordinary host activity limit generalization; all outliers remain."
  - "Small-factory gains do not establish a stable large-buffer gain or a new ECS throughput result."
  - "True caller destination construction, broader owner proofs and existing A41-15/A54-19 remain separate."
```
