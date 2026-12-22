# Owner lifetime renewal and intermediate GC validation

2026-11-27, HEAD7ff90b0f, uncommitted analysis and diagnostic work.

The planner now recognizes the measured family with a payload loop in the
factory and a caller loop. It requires immediate transfer of the result temporary,
one static definition/use and an actual end of its scope on every backedge.
Removing the scope end rejects the candidate. Publishing an address rejects it
even if a later scope end exists. A branch bypassing the boundary also rejects it.
The earlier loop-negative fixture became a positive for this deliberately bounded
family; new negative fixtures retain missing-boundary and exposure coverage.

Resource-bearing source locals are recorded as preservation obligations. Only
numeric POD fields are proposed for redirection. These facts apply to typed MIR
before storage/Drop passes and must be translated/revalidated after mutations.
There is no LLVM consumer, new ABI, root-publication implementation or measured
production speedup. Phase15rev8 and runtime semantics remain unchanged.

The independent IR diagnostic uses the immutable integrated compiler97fb0159
prototype, not code emitted by the new planner. Eight diagnostic binaries passed
24 executions with collections after calls, before return and periodic branch
polling, including partial large-field initialization. Two live results and full
field checks are inherited from the original fixture. Stock and counted GC
variants cover O0/O2 and4/16KiB; n0/1/17 each use3frames. Counted runs retain
3allocations and0GC-domain frees. No timings were taken. All109 recorded input
and output hashes were independently verified. Evidence is under
`projects/performance/owner_copies/target/final1/root_stress/`.

```yaml
spec_ref: "Phase15 rev8 frozen; Phase18 section5.4; owned-return-slots-research.md"
files_changed:
  - path: "crates/analyses/src/fresh_result.rs; crates/analyses/src/mir_storage/construction.rs"
    why: "Recognize bounded result lifetime renewal and record source resource preservation obligations."
  - path: "crates/analysis/tests/owner_construction.rs"
    why: "Exercise actual stdlib factory/caller loops and missing-boundary rejection."
  - path: "projects/performance/owner_copies/root_stress.py"
    why: "Stress intermediate states of the existing pinned IR prototype without timing."
  - path: "docs/design/owned-return-slots-research.md; docs/status/owner-lifetime-root-validation.md; AGENTS.md"
    why: "Record the bounded proof, evidence and remaining physical/codegen obligations."
invariants_preserved: [public ABI, emitted LLVM, Drop ordering, runtime root scanning, managed precedence, 64KiB planner bound]
spec_gaps_found: []
tests_added: [renewal needs immediate move and boundary, publication survives scope end, every backedge needs boundary, real factory and caller loops, removed-boundary mutation]
commands_run:
  - cmd: "cargo test -p analyses --lib; cargo test -p analysis --test owner_construction"
    result: pass
    note: "276 analyses tests and10 real frontend tests; lifetime-analyses.log/lifetime-tests.log."
  - cmd: "python projects/performance/owner_copies/root_stress.py --out projects/performance/owner_copies/target/final1"
    result: pass
    note: "24 native GC executions,8 diagnostic binaries; manifest.json and independently checked verified.json; no throughput measurement."
  - cmd: "cargo check --workspace --all-targets; cargo clippy --workspace --all-targets --all-features -- -D warnings"
    result: pass
    note: "Both exit0; reports/owner-integration/lifetime-{check,clippy}.exit."
  - cmd: "cargo build -p driver; python scripts/reverify_gaps.py; python scripts/audit_consolidate.py"
    result: pass
    note: "Actual exit0; OPEN3/DRIFT0/REGRESSION0/ok208; audit61phases/755classified gaps/155high/187RC. Recorded in AGENTS.md."
  - cmd: "cargo fmt --all -- --check; python scripts/check_status.py --self-test; python scripts/check_status.py"
    result: pass
    note: "All exit0;1039asserted/74check-only/0pending; status banners, index and roadmap agree."
  - cmd: "full workspace nextest and production timing"
    result: skipped
    note: "Read-only planner without a lowering consumer; native IR evidence is separately bounded above."
metrics_exceeded:
  - rule_id: ENG-3.4
    value: "Lifetime query exceeds80 lines."
    justification: "Keep the global unique-use fence and backward all-path lifetime proof explicit; use canonical operand walking."
open_risks: [no LLVM consumer, physical destination storage not certified, partial cleanup and root publication not certified, ABI/cache/debug proof pending, no concurrency stress]
```
