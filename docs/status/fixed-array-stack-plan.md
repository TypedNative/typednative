# Fixed-array stack placement and follow-up investigations

User-authorized sequence, 2026-11-25, existing isolated worktree.

- [x] Record Phase 15 rev 6 before implementation; synchronize in-progress status.
- [x] RED unit/source regressions for concrete fixed-array owned-value returns.
- [x] Implement bounded eligibility and a conservative body exposure fence.
- [x] Validate Drop/capture/address/borrowed return/size/managed exclusions,
  runtime values, allocation budget and negative controls.
- [x] Run relevant/full ENG-5 gates and reverify ledger; synchronize final status.
- [x] Remeasure the original named-return workload with stock timing and separate
  counters; keep the old compiler for matched controls.
- [x] Record owner return slots as a separate I4 stage with initialization/cleanup,
  ownership, pinning, indirect-call and ABI constraints; do not ship speculative
  changes under the Copy proof.
- [x] Investigate native resize/remap on isolated runtime copies after placement
  verification; measure unknown-capacity growth after eliminating temporaries.
- [x] Keep I3 behind alias proofs (including A41-15), and any mixed-reference
  external-root/STW protocol. No implicit physical free in this change.

Ruling: use a body-wide address/view/call fence in the first slice. It may miss
safe optimization opportunities but avoids a second partial alias analysis.
Only actual owned-value fixed-array-return bodies gain the new exception;
existing plain Copy behavior is preserved.

No commits/merges. Validation logs live under ignored reports/fixed-array-stack.

Final evidence: [delivery](fixed-array-stack-delivery.md), and the matched
measurement report at `projects/performance/allocation_growth/IMPLEMENTATION.md`.
