# Real ECS validation of experimental I4

2026-11-27, parent aa682e11. Measurement-only; no new compiler/runtime change.

```yaml
spec_ref: "Phase15 rev9, frozen; existing opt-in contract unchanged"
files_changed:
  - path: "projects/performance/ecs_churn/owner_slots.py"
    why: "Reuse the existing ECS generator/oracle, pinned compiler, GC/noGC off/on builds and balanced stock timing."
  - path: "projects/performance/ecs_churn/OWNER_SLOTS.md; README.md"
    why: "Report zero eligible sites, identical native sections, complete counts, timing variation and next evidence needed."
  - path: "projects/performance/owner_slots/RESULTS.md"
    why: "Prevent attributing POD microbenchmark gains to the ineligible real ECS."
  - path: "AGENTS.md; docs/status/ecs-owner-i4-validation.md"
    why: "Record this session's ledger/audit and bounded delivery."
invariants_preserved:
  - "Compiler pin25004d88 and default-off experiment unchanged; no broader owners or ABI rule."
  - "Original ECS reference is a byte-exact prefix of the local audit source."
  - "Old baseline3 and POD microbenchmark inputs/logs unchanged; no evidence overwrite."
  - "Complete owner lifecycle counters separated from timed scopes; GC explicit release0 is not a leak claim."
spec_gaps_found: []
tests_added:
  - "192 functional executions across eight binaries, four policies and six sizes, GC threshold1;93087872 audited fields."
  - "32 compensating-field mutation rejections."
  - "512 stock timing invocations audit740876288 fields outside timing."
  - "36 hashes, raw logs, ABBA/BAAB order,16 summary rows and every initialized PE section independently checked."
commands_run:
  - cmd: "python projects/performance/ecs_churn/owner_slots.py build --out projects/performance/ecs_churn/target/owner-i4-1"
    result: "pass"
    note: "ecs-build.exit0; eight binaries, zero specialized call sites. Same immutable compiler both modes."
  - cmd: "TN_GC_THRESHOLD=1 python projects/performance/ecs_churn/owner_slots.py verify --out projects/performance/ecs_churn/target/owner-i4-1"
    result: "pass"
    note: "ecs-verify.exit0;192 positives/32 negatives; noGC balanced; off/on budgets equal."
  - cmd: "python projects/performance/ecs_churn/owner_slots.py measure --out projects/performance/ecs_churn/target/owner-i4-1"
    result: "pass"
    note: "ecs-measure.exit0;512 serial stock samples. No compile/test concurrent from this task. Identical code/data means A/A variation only."
  - cmd: "python scripts/reverify_gaps.py --tn reports/owner-i4/tn-final.exe"
    result: "pass"
    note: "ecs-ledger.exit0, mode0:OPEN3/DRIFT0/REGRESSION0/ok208; recorded in AGENTS."
  - cmd: "python scripts/audit_consolidate.py"
    result: "pass"
    note: "ecs-audit.exit0:61phases/755gaps/155high/187RC."
  - cmd: "full compiler gates"
    result: "skipped"
    note: "No compiler/runtime/stdlib changes this continuation. Prior final-pin2345 workspace/2302 experimental corpus results are historical, not rerun claims."
metrics_exceeded:
  - rule_id: "ENG-3.4"
    value: "Benchmark build approximately40lines with nested matrix loops; manually reviewed as bounded orchestration."
    justification: "Reuse existing generator/parser/oracle rather than duplicate the workload. No new quantitative gate."
open_risks:
  - "Zero I4 sites: this is no positive test of nested-owner specialization."
  - "Separate-process allocator/GC/address/scheduling and short clock windows produce visible A/A variation."
  - "Coarse build89.63%GC/79.36%noGC shares are sums of component medians, not instruction sampling."
  - "No new Rust/C comparison or native profiler run; no cross-language claim."
  - "Sources/results remain local under the repository's ignored projects directory; include explicitly in a future authorized scoped commit."
```

Result: **no I4 gain established in the real ECS**. World uses nested SparseSet
owners, the planner requires a redirectable inline POD ArrayRepeat field and
query construction uses write self/raw-pointer/nested-row state. Current gates
correctly produce no private clone calls. All initialized PE sections agree
off/on in GC/noGC stock/counted pairs. No gate was weakened to force eligibility.

At50000/four cycles, both modes allocate856 unreserved,64 reserved,22 with a
retained world/rebuilt query,16 with cached query. All noGC lifecycles release
the same counts. Prior reservation/query reuse recommendation survives; no pool
is justified by these observations. I3 remains separate and conditional.

Keep default off. Profile the reserved world's build phase (growth/reserve,
initialization/copies, insertion) before widening ownership/layout proofs.
Measure long-lived-world movement separately for vectorization. Native profiler
attribution and new optimization implementation are subsequent work.

The original 16-row report was recorded in `projects/performance/ecs_churn/OWNER_SLOTS.md` outside the current tree.
Raw logs/manifests: projects/performance/ecs_churn/target/owner-i4-1/;
independent recomputation: reports/owner-i4/ecs-independent-verification.json.
No commit, merge or push.
