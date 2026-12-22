# Isolate owner-return throughput regression

Authorized 2026-11-26: separate Drop/placement, batch timing, inspect optimized
machine code and decide from measurements. Existing isolated worktree retained.

- [x] Pin the unchanged production compiler and reverify current ledger/audit.
- [x] Build same-source none/Drop-only/placement-only/both diagnostic compilers
  in a private copied workspace, without editing production or previous evidence.
- [x] Confirm the none/both variants reproduce previous emitted-code semantics.
- [x] Add whole-batch stock timing with two cached-clock reads; separate full
  field audits/counts, explicit observation to prevent dead-code elimination,
  empty/clock controls and a checksum-preserving oracle rejection.
- [x] Verify all four variants, GC/noGC, boundaries, allocation budgets and native
  release balances before timing; never execute known-broken named-owner forms
  with negative Drop controls.
- [x] Run bounded serial four-way balanced stock samples with adequate batch
  duration and immutable source/compiler/object/executable manifests.
- [x] Inspect optimized LLVM/object assembly and distinguish final executable
  layout evidence; preserve the original unfavorable trial.
- [x] Decide whether placement is ready, requires correction, or remains deferred.
  No stage2/sret/pool without evidence. No commit/merge requested.
- [x] Independent review, relevant validation, status/report synchronization.

This is a measurement study, not a new ownership/specification rule. Production
Phase15rev8 and Phase16rev15 remain the normative contracts. Diagnostic controls
deliberately disable one existing change in copied sources only.

Final: all requested experiments complete. Production6b5acb60 source inputs
unchanged360 hashes. Four compiler factors, raw historical LLVM parity,
clock/layout and prelude relocation interventions plus A/A path checks. Final
batch3:1152 stock,264 positives/8 negatives; all studies3640 stock,576 pilots,
649 positives/19 negatives. Small n1/n17 factories win all8blocks in GC/noGC;
large-buffer gains are not established. Keep the bounded first family for
integration review; no production padding, pool, broader family, ABI change,
commit or merge. Latest evidence: docs/status/owner-return-isolation-delivery.md.
