# Guarded dynamic Slice loops — delivery record

Started 2026-11-27; validation continued 2026-11-28. Existing isolated worktree,
parent aa682e11. No commit or merge is part of this continuation.

```yaml
spec_ref: "Phase 34 revision 9, frozen, Partial"
files_changed:
  - path: "crates/analyses/src/mir_loop_dynamic.rs"
    why: "Final immutable MIR candidates for the bounded dynamic Slice family."
  - path: "crates/analyses/src/mir_loop_memory.rs"
    why: "Share counted-control shape without granting unconditional memory permission."
  - path: "crates/codegen-llvm/src/dynamic_loops.rs"
    why: "Pure overflow/length/range/header predicates, fast loop copies and immutable snapshots."
  - path: "crates/codegen-llvm/src/body.rs, lib.rs, runtime.rs"
    why: "Isolated copied blocks/check omission, source-MIR identity and generation validation."
  - path: "crates/driver/src/pipeline.rs"
    why: "Default-off experiment/profile gate, dlv1 cache identity and guarded-loop explanation."
  - path: "crates/driver/tests/dynamic_loops.rs, support/dynamic_loop_oracle.c"
    why: "Native fields/traps/alias/profile/cache/vector/diagnostic regressions."
  - path: "docs/plans/CHANGELOG.md, phase-34-autovec-advanced-simd.md, README.md; docs/IMPLEMENTATION_PLAN.md"
    why: "CHANGELOG before implementation, revision9 bounded conditional permission contract and synchronized status."
  - path: "projects/performance/dynamic_slices/"
    why: "Same-compiler flag0/1 stock native comparison with complete independent field oracles."
invariants_preserved:
  - "Original unknown loop verdict remains Skip; only the runtime-guarded copy receives Vectorize permission."
  - "Failed predicates retain original scalar order, bounds diagnostics and partial writes."
  - "Zero count branches to original loop before loading headers for guards."
  - "No new noalias, parallel_accesses, wider alignment, fast math, public ABI, GC or allocator policy."
  - "Immutable source MIR borrow plus pointer equality and generation guard; no persisted or refreshed certificates."
  - "C backend remains frozen and receives no new feature."
spec_gaps_found: []
tests_added:
  - "Real frontend/MIR acceptance and conservative rejection tests."
  - "Native f32/f64 x O0/O2 x GC/noGC x flag0/1: all fields/tails, both overlap directions, same-header inplace, partial bounds failure, physical header storage and indirect float place writes."
  - "Independent two-loop snapshots, both fast/fallback execution orders."
  - "Diagnostic IR-only route observation for physical-header overlap."
  - "Default/debug/shared profile exclusion; mode-switch and same-mode cache reuse."
  - "Actual generic O2 vector fmul/fadd with SLP disabled for the inspection."
  - "Equal-generation different-MIR replay and stale generation rejection."
commands_run:
  - cmd: "cargo check --workspace --all-targets"
    result: "pass"
    note: "check-delivery.exit0, final853 pin."
  - cmd: "cargo build --workspace"
    result: "pass"
    note: "build-delivery.exit0; includes frozen codegen-c."
  - cmd: "cargo clippy --workspace --all-targets --all-features -- -D warnings"
    result: "pass"
    note: "emission-clippy.exit0; host incremental hard-link fallback warnings retained."
  - cmd: "cargo fmt --all -- --check"
    result: "pass"
    note: "fmt-delivery.exit0."
  - cmd: "cargo test --workspace --doc"
    result: "pass"
    note: "doctests-delivery.exit0."
  - cmd: "cargo test -p driver --test dynamic_loops"
    result: "pass"
    note: "emission-native.exit0,9/9 on final853 pin. Earlier supplemental link failure LNK1104 occurred while nextest was executing that same Windows test binary; unchanged host retry passes."
  - cmd: "python scripts/reverify_gaps.py --tn reports/dynamic-loops/tn-delivery-final.exe"
    result: "pass"
    note: "TN_EXPERIMENTAL_DYNAMIC_LOOPS=1, delivery-ledger.exit0: OPEN3/DRIFT0/REGRESSION0/ok209."
  - cmd: "python scripts/audit_consolidate.py"
    result: "pass"
    note: "delivery-audit.exit0:61 phases/755gaps/155high/187RC."
  - cmd: "python scripts/check_status.py --self-test; python scripts/check_status.py"
    result: "pass"
    note: "status-delivery-self/status-delivery.exit0:1039asserted/74check-only/0pending."
  - cmd: "cargo nextest run --workspace --no-fail-fast"
    result: "pass"
    note: "Initial424 pin nextest.exit0:2370/2370,475.736s,0skipped. Final853 current run is recorded separately below."
  - cmd: "TN_EXPERIMENTAL_DYNAMIC_LOOPS=1 tn-final.exe test tests"
    result: "pass"
    note: "Initial424 corpus.exit0:2302/2302. Final853 current run is recorded separately below."
  - cmd: "python projects/performance/dynamic_slices/verify_compile.py"
    result: "pass"
    note: "192 raw CLI observations across initial/final/default and same-final-compiler enabled balanced cohorts; source/compiler/output hashes and summaries reconciled."
  - cmd: "python projects/performance/dynamic_slices/delivery_parity.py"
    result: "pass"
    note: "parity4:8/8 measured-source final LLVM modules match after explicit CLI newline normalization. First three attempts compared binary/text newline representations inconsistently; retained parity/parity2/parity3 logs are not compiler failures."
  - cmd: "cargo nextest run --workspace --no-fail-fast (final853 pin)"
    result: "fail"
    note: "2370/2371pass,485.778s,0skipped; sole unchanged C os_process write_gone timing assertion."
  - cmd: "cargo test -p runtime-c --test os_process (isolated host replay)"
    result: "pass"
    note: "process-recheck.exit0:2/2 in2.20s, same source/assertions. No clean final full-suite pass claimed."
  - cmd: "TN_EXPERIMENTAL_DYNAMIC_LOOPS=1 tn-delivery-final.exe test tests"
    result: "pass"
    note: "delivery-corpus.exit0:2302/2302."
  - cmd: "python projects/performance/dynamic_slices/verify.py target/delivery"
    result: "pass"
    note: "768stock observations/48warmups/112functional/8negative, all hashes/raw logs/24summary rows reconciled."
metrics_exceeded:
  - rule_id: "ENG-3.4"
    value: "The dynamic candidate proof and guard entry emitter exceed80 lines."
    justification: "One auditable whitelist and one cohesive predicate builder keep the safety obligations adjacent; independent review covered aliases/control/snapshots and fallback."
  - rule_id: "ENG-3.3"
    value: "Native matrix has four nested variant dimensions."
    justification: "Enumerate type/optimization/memory/feature combinations without duplicating semantic oracles."
  - rule_id: "ENG-3.6"
    value: "The dynamic-loop driver regression file is 640 lines."
    justification: "One bounded feature, shared source generator and separate semantic/cache/profile/diagnostic oracles; no production abstraction added for test size."
open_risks:
  - "Default-off bounded experiment, not general dynamic-loop legality. Calls, reductions, raw/place/captured/resource paths and checked element integer arithmetic remain excluded."
  - "Short/empty/overlap loops regress; duplicated body changes inlining. Preserve a cheap caller path and establish profitability before any default promotion."
  - "Final full nextest has one load-sensitive existing C process-test failure; isolated binary replay2/2passes. No clean final full-suite claim."
  - "Native external-buffer benchmark measures loop code, not ECS throughput or TN allocator/GC pressure."
```

Review note: a suggested indirect-place reproducer was already rejected by the
previous candidate (the nominal RED regression test passed). It is not reported
as a reproduced prior compiler bug. Whole-body place/access/address exclusions
make that boundary explicit; both flags retain identical native partial-state
failure. The review's equal-generation replay concern is addressed with a live
immutable borrow of the source MIR and pointer identity at backend consumption.

Initial measured compiler pin: `reports/dynamic-loops/tn-final.exe`, SHA256
`424995649a8c9d04040f91a717b267b9a2a4607ce645f968838cc5948ebe6eed`.

Delivery compiler pin: `reports/dynamic-loops/tn-delivery-final.exe`, SHA256
`853e05bdc33f68931c671a276daf5fc8b2c78d9ea6d68c0d69bb29a5b27901a3`.
The final refinement avoids dynamic access/entry/copy work for inactive plans and
formats original labels directly. It does not change the eight inspected LLVM
modules. The independent follow-up review found no stale store-check flag risk.

Initial native study and all unfavorable observations remain under
`projects/performance/dynamic_slices/target/final1/`. Final-pin repetition is
separate under `target/delivery/`; no data is overwritten. Results and caveats:
[RESULTS.md](../../projects/performance/dynamic_slices/RESULTS.md).

Default compiler emission is measured on the dev/debug compiler binaries, using
32 balanced CLI observations per case/cohort and no concurrent builds/tests.
The initial ECS ratio old/new0.95913 (0/8 favorable) means4.26% more time; the
inactive-path refinement ratio is1.00158 (3/8 favorable), so no compile speedup
is claimed. The small case is0.99162 (5/8 favorable), with block range0.210–1.066;
the unfavorable outlier is retained. These results are not release-compiler
performance measurements and do not establish a universal zero-overhead bound.

Final pin verification completed:
- `nextest-delivery.exit100`:2371 tests run,2370passed/1failed/0skipped,485.778s.
  The only failure is unchanged C runtime `os_process` at `write_gone`: it
  assumes a child has closed its read pipe after a400ms sleep. Both writes
  succeeded under the full load. This test compiles the C runtime directly and
  does not invoke the changed TN compiler. No assertion/runtime code was edited.
- Exact entire process test binary host replay `process-recheck.exit0`:2/2pass
  in2.20s. This supports a load-sensitive failure; no clean final full-suite
  pass is claimed. The earlier2370/2370 belongs to pin424 only.
- Final enabled corpus `delivery-corpus.exit0`:2302passed/0failed.
- Final stock repeat `delivery-measure.exit0` and independent
  `delivery-verify-performance.exit0`:768samples,48warmups,112functional cases,
  8mutation rejections,68.169.984 stock field comparisons;24 summary rows and
  all native/raw/optimized/source/compiler/object hashes reconciled.
- Final large disjoint ratios: f32 **3.380–4.587x**, f64 **1.930–2.058x**,
  all8/8blocks per large case. Empty/singleton/overlap regress consistently;
  n17 is mixed. Keep default off. These are loop benchmarks, not ECS throughput.

The unchanged process-test failure remains an explicit validation limitation,
not a compiler gap closure or a silently accepted expected result.


The enabled-mode CLI cohort is separate: small off/on0.97493 (2/8favorable),
ECS1.02713 (6/8); no compile-time improvement is attributed to the extra query.
All192 CLI samples,6 summaries, balanced orders and immutable input/output
hashes are independently reconciled (`verify-compile-delivery.exit0`).
