# Proven MIR auto-vectorization

Delivery work log, 2026-11-26, `codex/borrow-safety-no-gc`, base `be60071d`.
Implementation and validation in this worktree; no new commit or merge.

The typed gate fixes A34-15 and adds a bounded, fail-closed proof for independent
memory loops. The original strict f32 cancellation probe now returns 3 at O0
and O2; the baseline returned 3/6. Recognized reductions, including integer
reductions without a trap/order proof, remain scalar. Invariant-step FP or
integer accumulators do not acquire permission by being called induction
candidates. Existing explicitly requested SIMD reductions are unchanged.

`mir_loops::memory::prove` records the control local/bound and each access's
base, backing root, length and read/write role. It requires a single linear
counted cycle, zero initialization, unit usize increment after the accesses,
an exclusive constant/fixed-array length bound, stable fresh unexposed fixed
f32 arrays and the exact same i index for every memory access. Every write is
therefore injective across iterations. Whole-array borrows use the existing
flow-sensitive view_roots result; array types or different local ids are not
alias evidence. Constructors must dominate the preheader. Calls, raw exposure,
capture, unknown roots, rebinding, shifted/scattered indices and checked element
arithmetic keep the new memory gate closed. Bounds checks are retained in MIR;
LLVM can remove those implied by the proven range. No alias.scope, noalias,
parallel_accesses, wide alignment, runtime versioning or ABI change is added.

Normal/incremental emission and `--emit-loops` use the same typed query. The
existing gate map retains its conjunction across monomorphic bodies sharing
an owner/latch key. Compiler-binary/target/optimization/source identities already
protect persisted codegen caches; no mutable proof cache was added.

```yaml
spec_ref: "Phase 34 rev 8 and Phase 33 rev 3, frozen; existing strict-FP and proven-legality rules"
files_changed:
  - path: "crates/analyses/src/mir_loops.rs"
    why: "Reject unproven reductions, distinguish controlling integer IVs, exclude preheader initializers from current-iteration definitions; share typed gating traversal."
  - path: "crates/analyses/src/mir_loop_memory.rs"
    why: "Bounded counted-range, unexposed origin and pointwise memory certificates, reusing view_roots."
  - path: "crates/driver/src/pipeline.rs"
    why: "Same typed decision in all three explanation/emission paths."
  - path: "crates/driver/tests/codegen.rs; tests/strict_reductions/"
    why: "Independent numerical oracles, negative gates, actual optimized vector instructions and complete output/tail checks."
  - path: "docs/plans/CHANGELOG.md; docs/status/phase-34.md; docs/plans/README.md; docs/IMPLEMENTATION_PLAN.md"
    why: "Implementation progress under unchanged frozen rules; classification remains Partial."
  - path: "docs/ledger/closed.tsv; docs/ledger/GAPS.md; AGENTS.md"
    why: "Executable closure of A34-15 and recorded revalidation."
  - path: "projects/performance/autovec_mir/"
    why: "Reproducible unchanged-source baseline/candidate native performance and field validation."
invariants_preserved:
  - "Strict FP evaluation order and scalar integer overflow traps."
  - "No borrowed access or lifetime rule, storage/allocator/Drop policy or public ABI change."
  - "No new alias or alignment assertions; no unproven new memory family."
  - "LLVM development backend only; frozen C remains buildable."
  - "Phase status remains Partial; no normative revision change."
spec_gaps_found: []
tests_added:
  - "Reduction-shape rejection across six operators and direct/lowered recurrence forms."
  - "Typed induction positive control and negative integer/f32/f64 accumulators."
  - "f32/f64 cancellation, intermediate copies, signed zero, infinity and NaN at O0/O2 in GC/no-GC."
  - "Fresh fixed arrays, direct whole-array write borrows and overlapping read-only borrows."
  - "Zero/partial/fixed-length bounds, in-place pointwise operations and independent roots."
  - "Negative shifted/scattered indices, excessive bounds, parameter roots, raw/capture exposure, descriptor mutation, non-unit/reordered updates and internal exits."
  - "Preheader initializer is not a current-iteration write (review finding RED/GREEN)."
  - "Actual optimized fmul/fadd vectors; all 130 fields and untouched tails of pointwise and shifted fixtures."
commands_run:
  - cmd: "cargo build --workspace"
    result: "pass"
    note: "build-workspace.log; pinned compiler reports/autovec-implementation/tn-final.exe"
  - cmd: "cargo check --workspace --all-targets"
    result: "pass"
    note: "check-final.log"
  - cmd: "cargo clippy --workspace --all-targets --all-features -- -D warnings"
    result: "pass"
    note: "clippy-final.log; existing Windows hard-link cache warnings are Cargo infrastructure warnings."
  - cmd: "cargo test --workspace --doc"
    result: "pass"
    note: "doctests.log"
  - cmd: "cargo build -p codegen-c"
    result: "pass"
    note: "codegen-c.log"
  - cmd: "cargo fmt --all -- --check; python scripts/check_status.py --self-test; python scripts/check_status.py"
    result: "pass"
    note: "fmt-final/status-self-final/status-final logs; 1033 asserted, 73 check-only, 0 pending; banner/index/roadmap agree."
  - cmd: "python scripts/audit_consolidate.py"
    result: "pass"
    note: "phases=61 gaps=754 alta=154 rc_mapped=186; generated ledger marks A34-15 corrected."
  - cmd: "cargo test -p analyses mir_loops"
    result: "pass"
    note: "14 targeted tests after the review correction."
  - cmd: "cargo test -p driver --test codegen autovec_ -- --nocapture"
    result: "pass"
    note: "5 targeted tests; native execution, typed verdicts and optimized vector IR."
  - cmd: "cargo nextest run --workspace --no-fail-fast"
    result: "pass"
    note: "Host run: 2283/2283, 0 skipped, 418.560 s; nextest-final.log. Two earlier sandbox prebuild attempts failed to replace tn.exe with AccessDenied; the complete retry passed."
  - cmd: "reports/autovec-implementation/tn-final.exe test tests"
    result: "pass"
    note: "2293 passed, 0 failed; corpus.log."
  - cmd: "python scripts/reverify_gaps.py --tn reports/autovec-implementation/tn-final.exe"
    result: "pass"
    note: "Final OPEN=2 (A41-15, A54-19), DRIFT=0, REGRESSION=0, ok=207; gaps-final.log. The pre-closure DRIFT was reproduced manually and A34-15 recorded closed."
  - cmd: "python projects/performance/autovec_mir/run.py --prepare-only; python projects/performance/autovec_mir/run.py --skip-build --timings-coordinated"
    result: "pass"
    note: "12 builds; 72 full-field executions; 256 balanced serial timing samples, validated manifest and hashes."
  - cmd: "python projects/performance/autovec_mir/cache_parity.py"
    result: "pass"
    note: "Independent no-emit fresh/cache runs, both GC modes; identical executable hashes and functional results, second build hit."
  - cmd: "python projects/performance/autovec_mir/run.py --self-test; python projects/performance/autovec_mir/report.py"
    result: "pass"
    note: "Oracle/IR self-checks and retained report; parent separately verifies all manifest hashes, sample counts, cache and negative control."
metrics_exceeded:
  - rule_id: "ENG-3.1 / ENG-3.2 / ENG-3.4"
    value: "Manual review: counted-range and access certificate functions exceed the 50-80-line guideline and ten decision branches; no automated cognitive/cyclomatic measurement claimed."
    justification: "Separate counted_loop/prove/unexposed_arrays domain checks keep rejection predicates explicit; further generic dispatch would obscure the safety argument. Fresh review accepted the structure."
open_risks:
  - "Dynamic views, fresh dynamic owner slices, affine displacement, reductions and runtime versioning remain future separately proven families."
  - "The gate authorizes LLVM consideration; it does not promise vectorization on every target or a whole-application speedup."
  - "Generic instance conjunction is conservative and can disable an otherwise eligible instance."
```

Independent read-only review found a carried-dependence defect in the existing
shared helper: a preheader initializer could hide an accumulator behind a second
local. Its new unit regression failed before the correction and passed after it;
the shared dominator check now accepts only definitions within the loop. Final
review found no remaining important findings in the bounded scope. The reviewer
did not independently execute tests. Red controls and failed setup attempts are
retained alongside passing logs; they are not reported as clean full runs.

All listed compiler gates passed. Serial measurement after the gates: **256
stock samples**, 16 balanced AB/BA repetitions per compiler/profile/GC mode,
with 4096-element arrays and 2000 outer iterations. Functional matrix: **72
executions, 1644 kernel checks and 317208 field comparisons** at generic O0/O2
and native O2, baseline/candidate, GC/no-GC. Timed samples additionally check
**2097152 fields** after their measured intervals; warmups are separate.
The sum-preserving wrong-field control aborts as required. Compiler, source,
executable and IR hashes were rechecked by the parent and all agree.

| Profile/memory | Constant bound, baseline -> candidate | Fixed len(), baseline -> candidate |
|---|---:|---:|
| Generic GC | 2.0077 -> 0.5019 ms (4.000x) | 2.0490 -> 0.5151 ms (3.977x) |
| Generic no-GC | 2.1806 -> 0.5073 ms (4.298x) | 2.0284 -> 0.5003 ms (4.054x) |
| Native GC | 2.1884 -> 0.3897 ms (5.616x) | 2.3066 -> 0.3688 ms (6.254x) |
| Native no-GC | 2.0377 -> 0.4975 ms (4.096x) | 2.2329 -> 0.3984 ms (5.605x) |

The measured functions contain scalar fadd/fmul in the baseline and vector
fadd/fmul in the candidate (generic 4 lanes, native 16 lanes). Two independent
no-emit fresh/cache comparisons, GC/no-GC, report cache hits, identical binary
SHA256 and all 27 functional kernel results. No mixed-compiler cache is reused.

These are local medians for exact finite f32 kernels, not a whole-application,
C/Rust or dynamic-view performance claim. The historical C/Rust suite was not
rerun for this change. Reproduction and raw manifests:
[autovec_mir/RESULTS.md](../../projects/performance/autovec_mir/RESULTS.md).
Parent verification: `reports/autovec-implementation/benchmark-verification.json`.
Raw gate logs: `reports/autovec-implementation/`.

The measured generated `bench.tn` remains byte-identical and ignored alongside
its raw evidence. The retained deterministic generator recreates it with
`run.py --generate`; source/scripts/reports are visible in the review diff.
CRLF-aware whitespace validation of the review diff passes.
