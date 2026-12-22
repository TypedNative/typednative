# Caller-proven scalar routing — delivery

2026-11-28; existing codex/borrow-safety-no-gc worktree. **Implemented and verified**,
limited to selected bounded kernels and direct calls proven usize0..=1. No commit.

The compiler now emits a private copy of the original checked scalar MIR for
literal/copy/range-proven zero/one calls. Unknown/larger/indirect calls retain the
original guarded symbol. There is no guessed32/64-element threshold, guard pruning,
alwaysinline, noalias, raw-storage rule, runtime/allocator or application change.
Cache revisiondlv3 separates this lowering. The experiment remains default off.

Baseline immutable compiler e8708a51; final immutable compiler **33a61363**
(`reports/dynamic-call-context/tn-delivery.exe`, full SHA256
33a61363ba322ce960f86fde93402f0db65d69044b1a7d99090effef47c21a84).

Final same-source native results: **5.577–6.272x for one element**, **2.642–2.911x
for range-proven zero**, all8/8 blocks favorable in each of12 type/memory/case
comparisons. Literal-zero machine code was already identical. All16 original
guarded bodies remain byte-identical; all32 optimized original functions retain
vector arithmetic. Pure-unknown native and all ECS control pairs have identical
linked .text. No ECS speedup is attributed to this change.

Final native1280 timed samples/40comparisons, ECS256/8, CLI128/4; eight balanced
ABBA/BAAB blocks each. Final preparation344 positive executions and40 mutation
rejections across40 builds. Earlier6a421 pilot320 samples is separate. Mixed-size
range callers retain negative observations, including ratio0.9526 at f64 GC4097
(about4.98% more time,4/8 favorable blocks). CLI median old/new: disabled ECS0.9774,
enabled ECS1.0089,64-branch caller0.9748,256-branch caller1.0153. Compile cost is not
claimed zero: the64-branch case takes about2.59% more time,7/8 blocks unfavorable.
These are bounded short-path wins, not universal whole-application gains.

[Full results and tables](../../projects/performance/dynamic_call_context/RESULTS.md),
[verification](../../projects/performance/dynamic_call_context/verify.py),
[implementation record](../plans/dynamic-call-context-implementation.md).
Research outputs under projects/reports remain ignored under the existing policy;
this versionable delivery preserves the decision and principal evidence.

```yaml
spec_ref: "Phase34rev11 section5.4, frozen; CHANGELOG before implementation"
files_changed:
  - path: "crates/analyses/src/mir_loop_calls.rs; mir_loop_dynamic.rs"
    why: "Indexed final-MIR must facts and exact call-point attachment to the existing immutable-MIR-bound guarded certificate."
  - path: "crates/codegen-llvm/src/{lib,body,runtime,dynamic_loops}.rs"
    why: "Private checked scalar copies only when used, collision-safe names and indexed exact call routes, original guarded bodies and target/FP/ABI preserved. Default value-call emission borrows original names without a new String allocation."
  - path: "crates/driver/src/pipeline.rs"
    why: "Transport call points with source/generation identity and bump persisted lowering identity to dlv3."
  - path: "crates/driver/tests/dynamic_loops.rs; crates/driver/tests/support/dynamic_loop_oracle.c; crates/driver/tests/experimental_attrs.rs"
    why: "Three new route/adversarial/generic/collision regressions, literal-one zero-length source/destination traps, retained header alias coverage and new cache revision checks."
  - path: "docs/plans/CHANGELOG.md; phase34 spec/README; docs/IMPLEMENTATION_PLAN.md; docs/status/phase-34.md; manual/03-declarations.md"
    why: "Document narrow cardinality rule, retained guards/selection and synchronized revision/status; no other phase normative rule changed."
  - path: "docs/plans/dynamic-call-context-implementation.md; docs/status/dynamic-call-context-delivery.md; AGENTS.md"
    why: "Delivery, decisions, validation and gap-run records."
  - path: "projects/performance/dynamic_call_context/"
    why: "Local ignored same-source native/ECS/CLI campaign, independent verifier, frozen pins, raw results and all negative observations."
invariants_preserved:
  - "No extra vector permission, no bounds/alias/header guard weakening; scalar copy retains original checks/order/traps/zero-trip behavior."
  - "Original symbols, function values, larger/unknown calls, public ABI, GC/Drop/ownership and default feature selection retained."
  - "Exact caller/callee/instance/body/block/statement identity under immutable source/generation; no stale-generation refresh or persisted proof."
  - "Constants/copies and selected true/false edges only; predecessor meet/backedges, calls/mutations and exposed/indirect origins conservatively handled."
  - "No unrelated pending work committed or new dependencies added."
spec_gaps_found: []
tests_added:
  - "caller_cardinality_routes_only_proven_short_calls_to_checked_scalar_copy: six expected literal/copy/range routes; original guarded symbol retained."
  - "caller_cardinality_rejects_stale_aliased_join_and_backedge_facts:12 adversarial programs, joins/backedges/stale comparison/address/place/write origin/unknown arithmetic/call barriers."
  - "scalar_copy_names_avoid_imports_and_generic_instances_execute: import collision suffix and f32/f64 instance execution in both memory modes."
  - "Existing native O0/O2 × GC/noGC × feature0/1 matrix expanded to624 cases, including one-element source/destination bounds traps."
  - "Independent frozen source/module/binary hashes, full-buffer/tail/mutation oracles, exact case grids, balanced completeness/medians/block ranges, independent type-name bijection, PE .text and static vector evidence."
commands_run:
  - cmd: "cargo test -p driver --test dynamic_loops caller_cardinality_routes -- --nocapture"
    result: "pass"
    note: "Observed RED missing clone, then GREEN; initial compiler field/type errors retained and corrected before GREEN."
  - cmd: "cargo test -p driver --test dynamic_loops --test experimental_attrs"
    result: "pass"
    note: "Targeted dynamic/attribute suite and separately added generic/collision regression pass; final nextest reruns all."
  - cmd: "cargo build --workspace; cargo check --workspace --all-targets; cargo clippy --workspace --all-targets --all-features -- -D warnings"
    result: "pass"
    note: "Final pin build-delivery/check-final-pin/clippy-final-pin.exit0. Existing incremental-cache hard-link fallback warnings retained; no Rust-code warning introduced."
  - cmd: "TN_TEST_JOBS=8 cargo nextest run --workspace --no-fail-fast --test-threads 8"
    result: "pass"
    note: "Final33a nextest-delivery.exit0:2391/2391,0skipped,316.191s. Earlier6a421 also2391/2391,405.167s; not substituted for final run. Host execution permits existing Windows junction tests."
  - cmd: "cargo test --workspace --doc; cargo build -p codegen-c; cargo fmt --all -- --check"
    result: "pass"
    note: "Final doctests/frozen-c-delivery/fmt.exit0. Frozen C remains compile-only; no differential claim."
  - cmd: "reports/dynamic-call-context/tn-delivery.exe test tests"
    result: "pass"
    note: "corpus.exit0:2310passed,0failed."
  - cmd: "python scripts/reverify_gaps.py --tn reports/dynamic-call-context/tn-delivery.exe"
    result: "pass"
    note: "ledger-delivery.exit0:OPEN3(A41-15,A54-19,PERF-OWNER-COPY-INDEX),DRIFT0,REGRESSION0,ok209; AGENTS records this run."
  - cmd: "python scripts/audit_consolidate.py; python scripts/check_status.py --self-test; python scripts/check_status.py"
    result: "pass"
    note: "Audit61phases/755gaps/155high/187RC. Status1042asserted/74check-only/0pending, synchronized banners/index/roadmap."
  - cmd: "delivery.py native/ecs/cli prepare and measure; verify.py native/ecs/cli; python -m compileall"
    result: "pass"
    note: "Final344positive/40negative,1280native+256ECS timed runs,128CLI observations; all command exits0 and medians independently recomputed. Native/ECS timed serially after all gates; prior320pilot separate."
metrics_exceeded:
  - rule_id: "ENG-3.4"
    value: "classify127 lines after fmt"
    justification: "One cohesive indexed must-dataflow fixed point and call publication; reviewed without artificial helper fragmentation."
  - rule_id: "ENG-3.3"
    value: "Manual logical nesting reaches7 in fixed-point predecessor meet/refinement."
    justification: "Nested CFG traversal and monotone meet; indexed inputs, explicit conservative rejection, adversarial native/frontend coverage and independent review. No automated cognitive/cyclomatic metric claimed."
open_risks:
  - "Only0..=1 cardinality family implemented; constant2/17/etc, unsupported bodies and unknown/indirect calls retain existing behavior. No universal portable cutoff."
  - "Mixed-caller layout/timing and small CLI losses retained; compilation overhead is not claimed zero. Iterative dataflow is not guaranteed linear-time."
  - "Kernel timing uses live C malloc payloads outside timed allocation; no allocator/collection throughput claim. ECS phase sums are not process wall time or a whole-application speedup."
  - "Private type instance naming/declaration order can vary in otherwise alpha-equivalent ECS modules; no determinism fix is bundled."
```

ENG-4.4: the original header-route diagnostic failed after literal-one routing
because that input no longer enters the original guard. Its count was made opaque
through the existing dg_n fixture (one for f64, two for f32); route/header/trap
assertions remain unchanged. The ordinary native literal-one header case still
exercises scalar-copy aliasing. No check was removed to obtain a pass.

Failed initial filename/raw-IR comparison preparation attempts are retained. The
hyphenated TN filename was invalid; underscore names fix the harness. Fresh-cache
ECS type-name variance required a bijection, with exact body/declaration checking
and identical linked .text; no equal-layout types were merged to hide differences.
