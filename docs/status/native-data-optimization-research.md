# Native-data performance research — 2026-11-26

The completed borrow-safety/fixed-array work was committed as **be60071d**.
New executable research is at
[projects/performance/native_data](../../projects/performance/native_data/README.md),
with [measured findings](../../projects/performance/native_data/RESULTS.md).
The research remains a worktree change for review; production sources are unchanged.

```yaml
spec_ref: "Phase 15 rev 6; Phase 30 rev 8; Phase 31 rev 3; Phase 33 rev 3; Phase 34 rev 8 (existing frozen rules; no spec change)"
files_changed:
  - path: "projects/performance/native_data/bench.tn; bench.c; bench.rs; support.c"
    why: "Matched native-vector/matrix, explicit SIMD, scalar, layout and factory workloads with per-field checks."
  - path: "projects/performance/native_data/run.py"
    why: "Independent integer oracle; O0/O2 boundary checks; strict-FP generic/native O2 timings; separate counters and artifact hashes."
  - path: "projects/performance/native_data/returns_probe.py"
    why: "Measure writing a vector result into the destination, with a paired inline control, without a compiler change."
  - path: "projects/performance/native_data/bounds_probe.py"
    why: "Isolate six LLVM guard call sites; retain checked failure behavior and use the same runtime object and stock-relink control."
  - path: "projects/performance/native_data/verify_large_counts.py; inspect_ir.py; report.py"
    why: "Verify full-size allocation formulas, inspect specific IR/assembly evidence and render the measured report."
  - path: "projects/performance/native_data/PLAN.md; README.md; RESULTS.md"
    why: "Record scope, reproducibility, measurements, ranked opportunities and limitations."
  - path: "projects/performance/README.md"
    why: "Identify the historical baseline, link the newer allocation/native-data results and reflect source versioning."
  - path: "AGENTS.md; docs/status/native-data-optimization-research.md"
    why: "Record the baseline ledger run and research delivery."
invariants_preserved:
  - "Production compiler/runtime/stdlib/spec/ABI/Drop are unchanged."
  - "Strict FP, no reassociation/FMA, LLVM reference backend; no C backend feature work."
  - "vec3 stride 16, vec4 stride 16, mat4 size 64, packed XYZ size 12 distinguished explicitly."
  - "Timed stock runs exclude setup, full-field audit and allocation observers."
  - "I3 aliases and I4 owner return-slot work remain separate."
spec_gaps_found: []
tests_added:
  - "1188 main O0/O2 generic/native boundary executions: N=0,1,3,4,7,8,9,17,257; all fields and independent checksums."
  - "72 stock/counted destination checks; zero destination allocations."
  - "108 isolated-guard boundary executions; four valid range shapes and six invalid-input rejections including int64 overflow shape."
  - "Sum-preserving output corruption is rejected; disabled range guard is detected before any invalid memory access."
  - "132 separate small counted runs and 12 full-size count checks: 262144 factory allocations versus zero destination/inline; no-GC releases balance."
commands_run:
  - cmd: "cargo build -p driver"
    result: "pass"
    note: "reports/native-data/build.exit=0; pinned compiler matches the committed implementation."
  - cmd: "python scripts/reverify_gaps.py --tn reports/native-data/tn.exe; python scripts/audit_consolidate.py"
    result: "pass"
    note: "gaps.exit=0: OPEN=2 (A41-15, A54-19), DRIFT=0, REGRESSION=0, ok=206. audit.exit=0: phases=61 gaps=753 alta=153 rc_mapped=185. Recorded in AGENTS.md."
  - cmd: "python projects/performance/native_data/run.py; returns_probe.py; bounds_probe.py"
    result: "pass"
    note: "3696 + 504 + 504 = 4704 stock timing samples, with separate builds, counters and checked hashes. Each script is invoked with its full path."
  - cmd: "python projects/performance/native_data/verify_large_counts.py; inspect_ir.py; report.py"
    result: "pass"
    note: "Full-size counts and report hashes pass; final IR evidence check recorded with delivery."
  - cmd: "clang -Wall -Wextra -Werror (O0/O2); rustfmt --check; python -m py_compile; oracle self-test"
    result: "pass"
    note: "C warnings are errors in every main suite build; Rust formatting and Python/oracle checks executed separately."
  - cmd: "cargo nextest run --workspace; full directive corpus"
    result: "skipped"
    note: "No production or normative edits in this research. Previous committed implementation was verified with 2275/2275 workspace tests, doctests and 2291/2291 directives; these are historical gates, not rerun claims."
  - cmd: "cargo fmt --all -- --check; python scripts/check_status.py --self-test; python scripts/check_status.py; git diff --check"
    result: "pass"
    note: "Workspace fmt and status/self-test pass: 1031 asserted, 73 check-only, 0 pending; banners/index/roadmap agree. Final whitespace check includes new research sources."
metrics_exceeded: []
open_risks:
  - "Single Windows x64 machine with AVX2/AVX-512; no ARM/console/multithread/energy measurements."
  - "C/Rust explicit SIMD uses programmer-proven unsafe/raw accesses; TN uses checked operations."
  - "Finite dyadic data does not validate the complete IEEE domain. No FP policy change is proposed."
  - "Bounds helper is an isolated IR experiment, not a production compiler fix or proof for all workloads."
  - "Alias/access proof is needed before enabling memory-loop vectorization or SLP; blanket enabling remains inappropriate."
```

The ranked findings are:

1. **Vector value return placement.** Native stream paired GC: 19.0193 →
   0.1464 ms writing the destination; no-GC: 7.4008 → 0.1562 ms. Counts,
   IR and Assembly agree. A Phase 15 revision is needed to admit this optimization;
   the current rule explicitly excludes vectors. This is separate from owner I4.
2. **Expose safe SIMD range guards to LLVM.** Native stream no-GC stock relink:
   SIMD4 1.9309 → 0.5536 ms; SIMD8 1.0299 → 0.3467 ms. Scalar control stays
   near baseline. Six invalid inputs continue to abort. Do not remove checking.
3. **Investigate matrix representation/lowering.** Equivalent explicit columns
   reduce native no-GC time from 2.1283 to 1.6130 ms. Expand dimensions/types and
   preserve layout and ordered FP before generalizing.
4. **Complete Phase 34's positive alias proof for store loops.** The existing
   pass conservatively skips all stores. This is a recorded partial implementation,
   not a new regression. Prioritize distinct-base affine loops, retain fallback.

Packing is not a measured win here: compact XYZ saves storage but is slower than
native vec3 in the tested workload. Native vec4/dot are already competitive with
the C/Rust implementations. The report does not turn these kernels into an
end-to-end ECS speedup or a universal language ranking.

An independent read-only review found no actionable issue in the kernels,
oracles, recorded controls, artifact hashes or isolated IR transformation.
The reviewer did not run builds, benchmarks or broad tests. Preliminary runner
issues (mixed loop/IR stdout and an invalid generated module filename) were
corrected before the final runs; their failed logs are retained.
