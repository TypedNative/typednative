# Completed ECS churn timing and allocation decision

Completed after parent authorization and Russell's explicit CPU-quiet handshake.
The256-observation serial stock matrix and readback audit passed. Timing window
has been released to Russell/parent; no more trials. RESULTS.md contains timings
and exact world/query allocation denominators. All34 input/object/binary hashes
and prepared/reference source bytes remain unchanged; no production edits/commits.

```yaml
spec_ref: "Phase18 sections13-14; Phase50 Array/default allocator contract; actual ecs.tn/bench_churn.tn workload"
files_changed:
  - path: projects/performance/ecs_churn/prepare.py
    why: Byte-preserved reference prefix with local no-reserve/audit helpers and phase workload
  - path: projects/performance/ecs_churn/run.py
    why: Snapshot/hash compiler, separate stock/counted/observed builds, functional validation, diagnostic collection and held timing matrix
  - path: projects/performance/ecs_churn/support.c
    why: Independent every-field oracle, compensating mutation control, disabled clock helpers
  - path: projects/performance/ecs_churn/observer.c
    why: Isolated LLVM-route allocation domain/size/phase/lifetime evidence using unchanged runtime object
  - path: projects/performance/ecs_churn/analyze.py
    why: Independent array capacity/requested-byte model and named IR attribution
  - path: projects/performance/ecs_churn/README.md
    why: Concrete comparison scopes, retained budget, domains and clearance commands
  - path: projects/performance/ecs_churn/COUNTS.md
    why: Count-based no-pool recommendation, owner-return-slot evidence and explicit limits
  - path: projects/performance/ecs_churn/RESULTS.md
    why: Final stock timings, matched-scope limits, exact allocation denominators and provenance
  - path: projects/performance/ecs_churn/DELIVERY.md
    why: Verification record and remaining timing hold
invariants_preserved:
  - All new files confined to projects/performance/ecs_churn
  - No compiler/runtime/spec/reference ECS edits, commits or subagents
  - Reference ECS source is byte-identical prefix of measured local module
  - Reserved/retained cases call the actual reference build_world
  - Logical work matches within reservation and query-reuse pairs; pair scopes are distinguished
  - Full field/mapping audit sits outside timing, counter and observer binaries are separate from stock
  - Every counted no-GC lifecycle balances; GC free_count0 is not called a leak
  - Requested payload/event domains exclude all-malloc/OS/GC-sweep claims
  - Stock timing ran only after parent authorization and explicit Russell quiet handshake
spec_gaps_found: []
tests_added:
  - 80 positive functional executions across GC/no-GC stock/counted and no-GC observer
  - 20 compensating x+1/y-1 full-field mutation rejections
  - 24 large diagnostic executions at N4096/50000,all four workload cases
  - Independent exact allocation histogram/byte models for eight no-GC observed runs
  - 256 stock observations with full field/mapping audits outside timing
commands_run:
  - cmd: run.py build --out target/baseline
    result: fail
    note: E4912 native bool ABI and duplicate external symbol declaration; corrected with i32/native check adapter
  - cmd: run.py build/verify/diagnose --out target/baseline2
    result: pass
    note: Preparation only; subsequently replaced captured reserved helper call with direct unchanged reference builder
  - cmd: run.py build --out target/baseline3
    result: pass
    note: Five binaries, exact pinned compiler and its own runtime object, all34 hashes stable
  - cmd: run.py verify --out target/baseline3
    result: pass
    note: 80 cases and20 negative controls,clock0
  - cmd: run.py diagnose --out target/baseline3
    result: pass
    note: 24 large positive runs; global counters equal intercepted no-GC owner+backing routes
  - cmd: analyze.py --out target/baseline3
    result: pass
    note: Exact phase/domain/request-size histograms and requested bytes match independent model
  - cmd: run.py measure --out target/baseline3
    result: pass
    note: Expected clearance refusal, no timing started
  - cmd: run.py measure --timings-cleared --out target/baseline3
    result: pass
    note: Single authorized256-sample no-GC trial,16 ABBA blocks/32 per arm,two pairs/two sizes
  - cmd: independent raw log/oracle/ABBA/median and34-input-hash validation
    result: pass
    note: All256 samples and four median pairs revalidated,360 positive executions/405390940 field comparisons total
metrics_exceeded: []
open_risks:
  - Timed query-reuse scope excludes retained world/cached-query setup and final cleanup; not whole-ECS speedup
  - Workload-specific observed ratios are not universal/statistical claims; background activity not excluded
  - Observer covers selected LLVM allocation routes,not all C malloc/free or GC sweeps
  - Event-age and wrapper-boundary peaks are not wall lifetimes or physical RSS peaks
  - No entity-removal or variable-lifetime component object path exists in this reference,so pool conclusion is workload-specific
  - Owner return slots are parent-owned compiler work,not implemented or measured as a candidate here
```

Evidence: `target/baseline3/`.104 positive executions audit34,952,796 fields;
20 negative controls reject. The stock run adds256 positive executions and
370438144 audited fields, for360 positives/405390940 fields total. GC has40
positive functional/count executions; no-GC has320 including observer/timings.
At N50000/four cycles, backing request counts
848/56/17/14 distinguish unreserved world/reserved world/rebuilt plan/cached plan.
Owner counts8/8/5/2 correspond to528-byte world and40-byte plan factory
temporaries, corroborated in named IR. Every movement phase has0 allocation
events. Retained world+plan payload budget2.6MB is released at final scope Drop.
Recommend reservation/cached query reuse and separate owner-return slots; no
component pool warranted by this allocation demand. Stock reservation ratios
at4096/50000 are1.290/1.429; query-reuse ratios3.699/5.086 in its narrower scope.
Actual reference already reserves; retained-world reuse is valid only when
application/storage topology permits. Final reports distinguish these scopes.
