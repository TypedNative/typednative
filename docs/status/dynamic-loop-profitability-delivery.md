# Dynamic-loop profitability investigation — delivery

2026-11-28; existing `codex/borrow-safety-no-gc` worktree. **Research complete;
production optimization not adopted.** No commit or merge.

The guard-preserving outlined32 prototype does not meet the profitability gate.
At17 elements it takes53–78% more time than its scalar-disabled control across
f32/f64 and GC/noGC, losing8/8 balanced blocks in each combination. Its zero/one
and overlap cases also lose8/8. Long disjoint cases win, but do not establish a
workload-wide gain or a universal cutoff. No end-to-end ECS improvement is claimed.

The investigation includes156 prepared builds,2496 untimed positive executions,
156 compensating-mutation rejections and4096 timed native executions. The final
2304 samples comprise72 case/variant comparisons with eight balanced blocks each;
the remaining two pilots each contain896 samples. All ratios are off/variant,
with separate paired scalar observations for stock and prototype. The independent
review recomputed the artifacts and agreed with non-adoption.

Observed LLVM inliner cost445 exceeds threshold225 for the stock guarded kernel.
Forcing that complete function inline removes reachable vector arithmetic from
the timed main path even though an unused definition still contains vectors.
Private-stack guard pruning plus an ordinary hint recovers inlining/vector code,
but lacks a general source-language raw-address/storage proof. A guard-preserving
scalar wrapper/vector helper works on the exact heap-backed fixture and retains
reachable vector arithmetic, but fails short/fallback profitability. Static call
reachability is not branch-execution profiling; counts below32 remain scalar.

The next justified direction is caller-context profitability/bounded specialization
that preserves the original cheap scalar path, with explicit count/range and
code-cost evidence. General guard pruning and helper extraction require separate
storage/raw-authority, live-in/live-out, cleanup/exit and emitter/cache/debug proofs.
No new semantics were invented or installed to force a positive result.

Detailed tables, scripts and raw manifests are local workspace artifacts:
[RESULTS](../../projects/performance/dynamic_profitability/RESULTS.md),
[verifier](../../projects/performance/dynamic_profitability/verify.py),
[plan](../plans/dynamic-loop-profitability-investigation.md).
`/projects` and `/reports` remain ignored by the repository's existing policy;
this versionable delivery preserves the decision and counts independently.

```yaml
spec_ref: "Phase34rev10 section5.4, frozen; unchanged"
files_changed:
  - path: "projects/performance/dynamic_profitability/*.py, README.md, RESULTS.md"
    why: "Fixture-specific LLVM IR prototypes, balanced measurements, extended native boundary/overlap checks and independent artifact verification; local ignored research files."
  - path: "docs/plans/dynamic-loop-profitability-investigation.md"
    why: "Record scope, acceptance gate, safety ruling and completed investigation."
  - path: "docs/status/dynamic-loop-profitability-delivery.md"
    why: "Versionable non-adoption decision, evidence, limitations and next direction."
  - path: "AGENTS.md"
    why: "Record current full gap re-verification and final research summary."
invariants_preserved:
  - "No production compiler, MIR proof, runtime, ABI, cache identity or source-language change."
  - "Private-stack guard pruning remains research, not an inferred noalias contract."
  - "Original source inputs, runtime/support objects, scalar controls and immutable compiler pins retained."
  - "Failed trials, short/fallback losses and mutation controls retained."
spec_gaps_found:
  - description: "Raw-address authority is not precise enough here to justify globally omitting guards against fresh unexposed future activation storage."
    marker: "Research only; no implementation marker because no production rule was changed."
    resolution_chosen: "Retain all production guards and reject generalization of numeric-local IR pruning."
tests_added:
  - "Independent whole-buffer/tail oracles, including threshold31/32/64/128/256/257 and overlap257/4097 above every prototype cutoff."
  - "Compensating-mutation rejection for each prepared build."
  - "Verifier of exact hashes, native logs/exit codes, balanced sample completeness, medians/block ranges and static reachable vector-code evidence."
commands_run:
  - cmd: "spike*.py preparation (seven retained cohorts)"
    result: "pass"
    note: "156 builds,1248 initial positives,156 mutation rejections. First packed preparation failed on a pointer-load regex; corrected fresh cohort retained separately, not hidden."
  - cmd: "pilot_hint.py; pilot_safe_fast.py; confirm_safe_fast.py"
    result: "pass"
    note: "896+896+2304 timed field-checked executions; every command actual exit0. Performance losses retained and adoption rejected."
  - cmd: "extend_checks.py"
    result: "pass"
    note: "1248 additional boundary/above-cutoff overlap executions, actual exit0."
  - cmd: "python projects/performance/dynamic_profitability/verify.py"
    result: "pass"
    note: "reports/dynamic-profitability/verify-delivery.exit0; eight original modules also equal current e870 emitted modules after CLI newline normalization."
  - cmd: "python -m compileall -q projects/performance/dynamic_profitability"
    result: "pass"
    note: "reports/dynamic-profitability/python-compile.exit0."
  - cmd: "python scripts/reverify_gaps.py --tn reports/experimental-attrs/tn-delivery.exe"
    result: "pass"
    note: "Actual ledger.exit0: OPEN3,DRIFT0,REGRESSION0,ok209. Compiler SHA256 e8708a516241106cf79ddbd6a6f28624248537c25867b26ba40dc3d60c4074cc."
  - cmd: "python scripts/audit_consolidate.py"
    result: "pass"
    note: "Actual audit.exit0:61phases,755gaps,155high,187RC."
  - cmd: "python scripts/check_status.py --self-test; python scripts/check_status.py"
    result: "pass"
    note: "Both actual exit0;1042asserted,74check-only,0pending; banners/index/roadmap agree."
  - cmd: "workspace Rust build/check/clippy/nextest, language corpus and frozen-C build"
    result: "skipped"
    note: "No production changes. Previous e870 gates are historical and are not claimed as fresh passes."
metrics_exceeded: []
open_risks:
  - "Fixture-specific regex IR research is not a production MIR transformation."
  - "Only this machine/toolchain and heap-backed live buffers measured; no portable break-even, arbitrary raw alias proof, or end-to-end ECS/allocator/language ranking."
  - "No production fix for dynamic-loop short/fallback overhead is claimed."
```
