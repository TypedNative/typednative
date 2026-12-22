# Auto-vectorization research delivery — 2026-11-26

Baseline commit: **be60071d**, existing isolated worktree. Prior native-data
research is preserved. This continuation adds an executable study, a concrete
implementation proposal and an open correctness probe; no production compiler
or runtime optimization is implemented.

```yaml
spec_ref: "Phase 34 rev 8, Phase 23 rev 8, Phase 33 rev 3 (existing frozen rules)"
files_changed:
  - path: "projects/performance/autovec/kernels.tn; driver.c; run.py"
    why: "Isolate loop gating, equivalent scalar guards and valid-length fast versions; audit fields, bit patterns, aliases and trap prefixes."
  - path: "projects/performance/autovec/observe_paths.py; front_probes.py"
    why: "Observe vector/scalar branch selection separately and verify frontend legal/illegal loans without running an invalid alias."
  - path: "projects/performance/autovec/report.py; PLAN.md; APPLICATION.md; README.md; RESULTS.md"
    why: "Check artifacts and record measured opportunities, concrete integration symbols and bounded proof obligations."
  - path: "docs/ledger/probes/A34-15.tn; docs/ledger/probes.tsv; docs/ledger/rc_map.tsv"
    why: "Record a deterministic pre-existing strict-FP reduction miscompilation with an open probe."
  - path: "docs/audit/phase-34.md; docs/status/phase-34.md; docs/ledger/GAPS.md"
    why: "Record A34-15 and refresh generated ledger/root-cause views; correct the informational status revision to the actual frozen rev 8."
  - path: "AGENTS.md; docs/status/autovec-optimization-research.md"
    why: "Record both ledger runs and final executable evidence."
invariants_preserved:
  - "Production compiler/runtime/stdlib and normative language rules unchanged; no new commit."
  - "No false noalias/parallel_accesses assertions; LLVM memory disambiguation remains enabled."
  - "Strict FP/no FMA; SLP stays disabled. Experimental ordered reduction is quarantined scalar, not claimed fixed in production."
  - "Invalid length predicates select the original scalar fallback, preserving original traps and diagnostic-build prefixes."
  - "No invalid memory access or metadata-induced UB is used as a negative control."
  - "Validation processes and observers do not overlap final serial timings."
spec_gaps_found:
  - description: "A34-15: original compiler strict f32 fold prints 3 in O0 and 6 in O2 under clang 22.1.0 without fast_math."
    marker: "SPEC-GAP: A34-15 / P33.2.9, P34.4.5, P34.5.7, P34.5.11"
    resolution_chosen: "Recorded open with deterministic run-llvm -O2 probe; preserve red source/IR and keep reductions scalar only in the experiment. Correct the gate before extending strict reductions."
tests_added:
  - "2550 final field/FP/alias/trap checks across generic/native and five LLVM variants plus a checked C reference."
  - "Signed zeros, subnormals, finite extremes, Inf/NaN and cancellation; NaN payload equality is not assumed."
  - "Same-view exact/disjoint/forward/backward offsets, shared read inputs, lanes/tails/thresholds, and 120 trap-prefix checks."
  - "Offset source/destination failures with partial writes; offsets beyond length and SIZE_MAX; empty out-of-range offsets; exact endpoint."
  - "Eager entry rejection changes the observed prefix; naïve packetization of a recurrence fails a field audit."
  - "28 separate optimized-path observations and six frontend checks (four native modes, two check-only conflicting loan rejections)."
  - "Eight standalone original-compiler FP reproductions: current/pre-Phase15 snapshots, GC/no-GC, O0/O2."
commands_run:
  - cmd: "cargo build -p driver"
    result: "pass"
    note: "reports/autovec/build.exit=0, compiler pinned as reports/autovec/tn.exe."
  - cmd: "python scripts/reverify_gaps.py --tn reports/autovec/tn.exe"
    result: "pass"
    note: "Initial OPEN=2; final gaps-final.exit=0: OPEN=3 (A41-15, A54-19, A34-15), DRIFT=0, REGRESSION=0, ok=206. Both runs recorded in AGENTS.md; new gap is not a closed regression relabeled expected."
  - cmd: "python scripts/audit_consolidate.py"
    result: "pass"
    note: "audit-final.exit=0: phases=61 gaps=754 alta=154 rc_mapped=186; RC fingerprint warning corrected."
  - cmd: "python projects/performance/autovec/run.py --repeat 15"
    result: "pass"
    note: "final-reviewed.exit=0: 2160 stock timing samples, 2550 checks; hashes unchanged. Normal inlining; no production edit. Original strict reduction failure retained separately."
  - cmd: "python projects/performance/autovec/observe_paths.py; front_probes.py; report.py"
    result: "pass"
    note: "28 path observations, four GC/no-GC O0/O2 executions, two frontend rejections, report/artifact hashes checked."
  - cmd: "clang -std=c11 -Wall -Wextra -Werror (harness); python -m py_compile"
    result: "pass"
    note: "Harness warnings are errors; expected LLVM missed-vectorization remarks are evidence, not suppressed failures. Python syntax checked separately."
  - cmd: "cargo fmt --all -- --check; python scripts/check_status.py --self-test; python scripts/check_status.py; git -c core.whitespace=cr-at-eol diff --check"
    result: "pass"
    note: "fmt/status/self-test exit 0: 1031 asserted, 73 check-only, 0 pending. Whitespace check respects tracked CRLF; the default check flagged CR on changed generated ledger rows, so the ledger was not reformatted wholesale."
  - cmd: "Full workspace tests and language corpus"
    result: "skipped"
    note: "No production or normative code change. Prior committed gates remain historical evidence; research/native/probe validation executed this turn is listed above."
metrics_exceeded:
  - rule_id: "ENG-3.1 / ENG-3.2"
    value: "Case-based research driver dispatch exceeds the per-function branch target (manual review, not an automated complexity score)."
    justification: "Keep five kernels and negative-case setup explicit and cross-checked against an independent Python oracle; no analogous production function is added."
open_risks:
  - "A34-15 remains open in the original compiler; no production FP fix is claimed."
  - "Measured backend potential is not the missing TypedNative root/affine/alias proof."
  - "Runtime check and pointer/metadata specialization policy must be specified before adding a new production Verdict strategy."
  - "One Windows x64 toolchain, no ARM/console/concurrency/fenv exception-flag measurements."
  - "C reference has checks; it is not the unchecked-intrinsic comparison from the prior native suite."
```

In the native large AXPY kernel, the store-loop hint changes **0.9933 →
0.1982 ms**; direct pointwise update **0.5053 → 0.0861 ms**; disjoint regions
within a single buffer **0.7085 → 0.1364 ms**. These are isolated kernels at
N=65536/R=32, not an ECS-wide speedup.

The forward recurrence stays scalar and near the original timing. The dynamic
equal-offset kernel also stays scalar despite being pointwise at runtime:
LLVM's generic difference check is conservative. A distinct normalized-index
proof/canonicalization would be useful there. The backward shift selects the
vector path and remains correct, illustrating dependence direction.

An independent read-only review identified two actionable issues, both addressed:
offset-specific invalid predicate tests were added, and the stale noinline
methodology string was corrected. Sources/binaries were rebuilt and all final
measurements rerun into `target/final_reviewed`; earlier data remain separate.
The reviewer ran no builds or benchmarks. Independent observer follow-up found
no actionable issue: removing instrumentation reproduces the original optimized
hint IR exactly, and all observed preheaders lead into the corresponding vector
loop. No independent execution of the final measurements is claimed.

The prefix observer runs in a diagnostic runtime and checks a conservative
property beyond the original message/abort checks; it is not a new public abort
contract. Global SLP, unconditional noalias and wrapping checked scalar integers
are not justified by the measured wins.

Results: [RESULTS.md](../../projects/performance/autovec/RESULTS.md).
Application proposal: [APPLICATION.md](../../projects/performance/autovec/APPLICATION.md).
