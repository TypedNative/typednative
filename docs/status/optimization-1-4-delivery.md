# Optimizations 1-4: native values, SIMD guards and MIR memory families

Implemented and verified, 2026-11-26, `codex/borrow-safety-no-gc`, base `be60071d`.
The previous uncommitted auto-vectorization implementation is preserved.
No commit or merge is requested or performed.

1. Phase 15 rev 7 extends the bounded inline-Copy return rule to concrete
   pointer-free vec/mat/simd/mask and their inline aggregates. No-Drop,
   movability, address/view/capture/pin/call fences, explicit managed precedence
   and the 64-KiB per-local bound are retained. The plain-Copy rule and owning
   resource return convention are unchanged. Actual allocation observations
   show the vec4 factory changing from 262144 allocations to zero in GC/no-GC.
2. SIMD load/store calls an internal alwaysinline LLVM range predicate. It
   checks nonnegative arguments and `index <= len && count <= len-index` without
   overflow flags, keeping each check at its original access and the existing
   cold bounds diagnostic. Scalar and unrelated slice-construction checks keep
   their paths; runtime source is unchanged.
3. Fresh builtin `[T]` and fixed arrays, direct SliceRange/Tail and transparent
   value/access bindings can provide known constructor/offset/length facts.
   The certificate reuses canonical view_roots and rejects unknown/multiple
   roots, fields/raw boundaries, mutation or capture. Constructor identity is
   separate from an owner local id. A parameter mode or library type name is
   never fresh allocation evidence.
4. The same certificate admits f64 pointwise operations, integer copies,
   nonzero unit-stride starts and runtime bounds limited by a dominating safe
   branch edge. `MemoryProof.bound` is a proven maximum exclusive bound, not
   an assumed exact runtime trip count. Writable/exposed scalar bounds and
   counters invalidate facts; indirect/place/environment-backed definitions cannot
   establish a value-snapshot bound. Integer element arithmetic and reductions remain
   closed without their distinct trap/order proof.

Direct library `Array.slice_mut()` factory/projection chains and arbitrary
Slice parameters remain Skip: their existing loan summaries do not prove a
fresh allocation, offset and stable initialized length. Capacity is not length.
There is no dynamic versioning, new noalias/parallel_accesses metadata, wide
alignment assumption, ABI/allocator/Drop change, physical free or I3/I4 delivery.

## Measured result

Final compiler `52085ee6` is paired with unchanged baseline `8d0c0467`.
**1536 stock timing samples**, 16 per compiler/case, serial alternating AB/BA;
two warmups each. Of these, 128 integer-copy diagnostic samples are excluded
from performance claims, leaving 1408 reportable samples. Generic O2 medians
(baseline / candidate):

| Kernel | GC milliseconds | GC speedup | No-GC milliseconds | No-GC speedup |
|---|---:|---:|---:|---:|
| SIMD4 | 1.5379 / 0.6586 | 2.335x | 1.6278 / 0.6982 | 2.332x |
| SIMD8 | 0.8942 / 0.4022 | 2.224x | 0.8136 / 0.3455 | 2.355x |
| vec4 factory | 33.1573 / 0.1390 | 238.542x | 7.5149 / 0.1561 | 48.157x |
| Fixed f64 | 1.1313 / 0.6379 | 1.773x | 1.2732 / 0.6189 | 2.057x |
| Nonzero f64 | 1.1308 / 0.8149 | 1.388x | 1.1735 / 0.8145 | 1.441x |
| Fresh builtin f32 slice | 0.9365 / 0.3142 | 2.981x | 0.9810 / 0.3020 | 3.248x |
| Guarded capacity | 0.8828 / 0.2469 | 3.576x | 0.9064 / 0.2535 | 3.576x |
| Guarded length | 0.9416 / 0.2996 | 3.143x | 0.9158 / 0.3107 | 2.947x |
| Unknown library view control | 0.8666 / 0.9072 | 0.955x | 0.9098 / 0.9776 | 0.931x |

The factory executes 4096 returns x 64 repetitions: **262144 -> 0 allocation
calls** in all four O2 profile/memory configurations. Counted binaries run
separately from stock timings; no-GC allocations/releases balance. This isolates
the temporary-allocation cost; it is not a whole-ECS or application speedup.
SIMD raw IR changes six external guards to six internal guards, with no internal
guard calls surviving optimization. Optimized new numeric kernels contain actual
vector arithmetic; enabled metadata alone is not used as evidence.

CPU-native profiles are included in the [complete results](../../projects/performance/optimization_1_4/RESULTS.md).
Some intervals are below 1 ms. Controls vary: generic no-GC inline control changes
by 1.356x, while the unknown-library control is **4.5-6.9% slower** in this paired
run and remains uncertified; its cause is not isolated. Native library control
also regresses (0.935x GC, 0.961x no-GC). Do not interpret all differences as
optimization benefits or extrapolate a language ranking. Integer-copy samples
are retained only as diagnostics, excluded from throughput claims because bulk
work can be hoisted and R-scaling is not proven. C/Rust and full ECS timings were
not rerun by this focused suite.

Each compiler passes **1212 functional executions**, with **4199244 field
comparisons**, and **96 separate counter executions**. Wrong-field negative
controls reject a checksum-preserving field permutation. Parent verification
independently reloaded both manifests (159 retained artifact hashes), checked
compiler/source identities, all execution/sample checksums and no-GC balances,
ABBA order, and recomputed all medians and ratios. Evidence and exact flags:
[benchmark README](../../projects/performance/optimization_1_4/README.md), raw
`projects/performance/optimization_1_4/target/final_52085/`.

```yaml
spec_ref: "Phase 15 rev 7 (frozen spec extension, CHANGELOG first); Phase 34 rev 8, Phase 33 rev 3 and existing Phase 41/54 loans"
files_changed:
  - path: "crates/analyses/src/mir_storage.rs; mir_storage/array_copy.rs"
    why: "Native numeric Copy values under the existing bounded placement fence."
  - path: "crates/codegen-llvm/src/items.rs; body.rs"
    why: "Overflow-safe alwaysinline range checks at SIMD load/store sites only."
  - path: "crates/analyses/src/mir_loop_memory.rs; mir_loop_origins.rs"
    why: "Restricted fresh-buffer/offset/length facts, broader numeric families and dominating bound proofs."
  - path: "crates/driver/tests/native_copy_returns.rs; simd_range_guards.rs; mir_memory_families.rs"
    why: "Independent allocation, field/tail, vector IR, bounds/trap and negative-gate native checks."
  - path: "crates/driver/tests/linkage_visibility.rs"
    why: "Exclude the new exact internal compiler helper from the user-body count, additionally asserting its internal linkage; user export assertions remain intact."
  - path: "tests/storage/native_copy_value_return.tn; native_copy_value_return.expected"
    why: "Directive corpus oracle for native values, zero temporary allocation, copy independence and owner Drop."
  - path: "docs/plans/CHANGELOG.md; phase-15-storage-analysis.md; README.md; docs/status/phase-15.md; phase-34.md; docs/IMPLEMENTATION_PLAN.md; manual/05-ownership-memory.md; AGENTS.md"
    why: "Normative revision for storage only, synchronized implementation progress and recorded ledger checks."
  - path: "projects/performance/optimization_1_4/"
    why: "Actual TN baseline/candidate stock timings and separate allocation observations with retained identities."
invariants_preserved:
  - "Owned values copy before frame destruction; no resource owner is relabeled Copy."
  - "Address/pin/capture, managed precedence, size and existing Drop points."
  - "Strict floating order, checked integer arithmetic and original bounds diagnostics."
  - "Canonical loan roots are reused; unknown factories/projections and aliases remain conservative."
  - "Generic gate conjunction, existing cache identity and frozen-C build."
spec_gaps_found: []
tests_added:
  - "Native vec/mat/simd/mask/nested Copy return allocation budgets and independent copies in O0/O2 GC/no-GC."
  - "Exposure keeps three native temporaries on heap; resource owner allocates once and drops exactly once."
  - "SIMD signed-boundary helper cases through i64 MAX/MIN; invalid language indices use the actual i32 API."
  - "SIMD valid zero/end/tails and invalid load/store aborts before invalid memory is accessed."
  - "f64 arithmetic, signed/unsigned integer swaps, nonzero/partial ranges, fixed/owned range and tail views; every field and suffix checked."
  - "Guarded runtime length/capacity and empty ranges; actual optimized vector arithmetic or loads/stores."
  - "Unknown roots/factories, shifted and conflicting loans, capture, calls, rebound bounds and hidden reductions stay closed."
  - "Integer overflow remains scalar, with directly executed child process and flushed prefix oracle."
commands_run:
  - cmd: "cargo build --workspace; cargo check --workspace --all-targets"
    result: "pass"
    note: "build-final/check-delivery logs; final benchmark pin SHA256 52085ee6de1a09d441d863cf1cd730fd8c6a11dd5a8d773da8d61506646904b0."
  - cmd: "cargo clippy --workspace --all-targets --all-features -- -D warnings"
    result: "pass"
    note: "clippy-delivery.log/exit0. First run flagged four manual-copy Rust oracle loops; replaced with stdlib copy_from_slice without changing expected values."
  - cmd: "cargo test --workspace --doc; cargo build -p codegen-c"
    result: "pass"
    note: "doctests-delivery/codegen-c-delivery logs/exit0. Existing Cargo Windows hard-link cache warnings are retained."
  - cmd: "cargo test -p analyses mir_loops"
    result: "pass"
    note: "20 loop tests, including RED/GREEN family/origin/guard/exposed-bound and indirect-place regressions."
  - cmd: "cargo test -p driver --test native_copy_returns --test fixed_array_stack --test simd_range_guards"
    result: "pass"
    note: "Native and previous fixed-array tests pass; SIMD final 4/4. An initial invalid fixture used unsupported i64 intrinsic indices; corrected to i32 while keeping helper i64 boundaries."
  - cmd: "cargo test -p driver --test mir_memory_families --test linkage_visibility; codegen run_pass_fixtures_are_asserted_or_documented"
    result: "pass"
    note: "Final targeted 4/4 + 4/4 and oracle coverage 1/1. No field/trap assertions weakened."
  - cmd: "cargo nextest run --workspace --no-fail-fast"
    result: "pass"
    note: "Initial 2298/2300 in393.109s: missing new expected sidecar and stale internal-helper user-body count; both corrected. Second run passed 2300/2300 in380.695s. A later read-only review found indirect place bounds wrongly certified; a RED/GREEN regression and snapshot-definition fence were added. Final corrected-pin run: 2301/2301 passed, 0 skipped in 371.145s; nextest-delivery.exit=0."
  - cmd: "reports/optimization-1-4/tn-final.exe test tests"
    result: "pass"
    note: "2294 passed, 0 failed."
  - cmd: "python scripts/reverify_gaps.py --tn reports/optimization-1-4/tn-final.exe"
    result: "pass"
    note: "OPEN=2 (A41-15, A54-19), DRIFT=0, REGRESSION=0, ok=207; actual exit0, recorded in AGENTS.md."
  - cmd: "python scripts/check_status.py --self-test; python scripts/check_status.py; python scripts/audit_consolidate.py"
    result: "pass"
    note: "1034 asserted, 73 documented check-only, 0 pending; banners/index/roadmap agree; phases61 gaps754 alta154 rc_mapped186."
metrics_exceeded:
  - rule_id: "ENG-3.1 / ENG-3.2 / ENG-3.4"
    value: "Manual review: prove ~175 lines, counted_loop ~145, upper_bound ~90; branch count exceeds10; no automated cognitive complexity measurement claimed."
    justification: "Separate range, origin and exposure fact providers retain explicit fail-closed conditions without introducing a second mutable alias solver. Fresh independent review found no actionable issue."
open_risks:
  - "Library Array factory/projection freshness, arbitrary dynamic lengths and parameter views remain future proof families."
  - "Integer copy throughput is not claimed when LLVM may hoist repeated invariant bulk work; functional and vector-IR evidence is distinct."
  - "Local microbenchmark medians do not establish a whole-application or cross-language ranking."
```

Independent reviewers inspected the full delta and the restricted origin/guard
proof. A focused check confirmed that explicit managed numeric temporaries are
allocated once at function entry in current LLVM codegen; ScopeEnd emits no
operation, so numeric temporary cleanup does not hide an iteration allocation.
Reviews were read-only and did not independently execute gates. One follow-up
found an indirect place bound that could change through its holder after a guard.
A check-only CLI reproduction and unit test demonstrated the old positive verdict;
no invalid access was executed. The corrected gate rejects indirect definitions
and the regression passes. Old compiler 59053492 is archived as
`tn-before-bound-fence.exe`; delivery and final measurements use compiler
52085ee6 only.

Test integration corrections are explicit: illegal simultaneous loans are
checked for frontend E1101 without execution; `tn run` drops child stdout on
failure, so the abort-prefix test builds and runs the executable directly; a
constant swap loop could be optimized into scalar SSA assignments, so its
actual-vector test uses a runtime guarded trip count. The original exact
field, allocation, prefix and linkage assertions are retained or strengthened.

Final full-suite, directive-corpus and serial paired measurements use the
corrected pin; all timing began after functional gates ended. Raw logs: `reports/optimization-1-4/`; performance
sources and manifests: `projects/performance/optimization_1_4/`.
