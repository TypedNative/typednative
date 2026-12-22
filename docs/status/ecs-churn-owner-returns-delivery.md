# ECS churn and bounded owner returns

Subsequent controlled study: [owner-return-isolation-delivery.md](owner-return-isolation-delivery.md). The original unfavorable result below is retained; the follow-up isolates clock/layout and preparation conditions and measures small-factory gains.

2026-11-26, branch `codex/borrow-safety-no-gc`, base `be60071d`, uncommitted.
Status: **isolated experiment complete and verified; throughput-backed integration deferred**.

The requested sequence is allocation evidence, pool decision, then owner
returns. The actual sparse-set ECS has no independently allocated component
object or despawn path. Its thirteen world arrays and cached query are the
relevant allocation lifetimes. At N50000/four cycles, separate no-GC counters
report 856 requests without reserve, 64 with reserve, 22 with a retained world
and rebuilt queries, and 16 with a retained world and cached query. All requests
have matching releases. Movement allocates nothing. These whole-lifecycle
counts are not a speedup between workloads with different setup scopes.

Decision: do not add a component pool for this workload. Reserve and reuse
already address the observed growth and lifetimes. The retained world/query
hold a bounded 2.6 MB of requested payload until final Drop. This is separate
from cumulative request bytes, allocator metadata and OS working set. Evidence:
[ECS counts](../../projects/performance/ecs_churn/COUNTS.md).

Cached queries here run over a structurally unchanged world; only component
values change. Rebuilding entity/component storage or resizing its arrays needs
the reference query's pointer/lifetime contract to be re-established. The reuse
measurement does not authorize keeping its raw pointers across those changes.

The bounded I4 experiment follows Phase15rev8 section5.1c: fresh canonical
stdlib Array/POD handles and inline numeric aggregates may use frame-local
record storage with the existing owned-value return ABI. Payload allocation,
allocator provenance and ownership remain. This is not construction into a
caller destination. It excludes borrowed/view/pointer-bearing, custom-Drop,
pinned/address-exposed, unknown-call and public/foreign-boundary shapes.

The ECS world's 528-byte and query's 40-byte owner temporaries are useful future
targets, but the reference factories are outside this initial proof: the world
is public and uses non-whitelisted methods; the query carries raw pointers and
borrows its world. No claim is made that the first family removes those ECS
allocations. Cached queries already move them out of the movement phase.

Native verification exposed an A16-15 variant: when another local's scope marker
follows the returned local's marker, the return flag was cleared after its Drop.
The expanded ledger probe reproduces the old destructor output on baseline
3a7f6206 (REGRESSION, exit1). The correction clears the final returned value's
flag before its own scope Drop, after its last assignment; earlier lifetimes and
overwrite drops remain. Tests check premature release before dereferencing any
payload view. 34 Drop tests and the 12-case O0/O2 GC/no-GC native matrix pass.
Two default-allocator GC tests assert the optimized stack decision, force
collection in factory and caller, and verify all 96 payload fields.

The owner sidecar completed 1920 stock samples, 300 functional/count/cache cases
and 60 field-oracle rejection controls. At n17/three frames, factory allocations
fall **6 to 3**, removing three 40-byte handle requests while retaining three
544-byte payload requests. Fresh caller fill stays at 3; caller reuse stays at
1. Counted no-GC lifecycles balance. Clean/incremental outputs agree and genuine
cache hits are retained. The two arms use matching source snapshots.

**The time result does not justify integration as a performance improvement.**
Every no-GC policy regressed, including both unchanged caller-fill controls.
At n0/128 frames the medians are 0.326 to 0.538 ms for factory, 0.314 to 0.535 ms
for fresh fill, and 0.159 to 0.276 ms for reuse. The shared cause remains
unresolved. Runtime/helper object code matches after COFF timestamps; only the
factory differs in pre-optimization IR. Optimized executable layout and repeated
clock/parameter lookup cost remain unisolated possibilities, not explanations.
GC results also do not isolate a factory-specific benefit. Keep stage1 in this
isolated worktree for review; defer broader owners and true caller destination
construction until that question is resolved. Full medians and raw provenance:
[owner results](../../projects/performance/owner_returns/RESULTS.md).

Independent read-only review confirmed the placement/drop proof and all ECS and
owner sample/hash/oracle summaries; it required the forced-GC test now present.
Final compiler SHA256:
`6b5acb60602563014cf0257d18f2170488fa2e3727335e002db8af908b66a85d`.
Current final-pin ledger is **OPEN2/DRIFT0/REGRESSION0/ok208**, including expanded
A16-15. Workspace build/check/clippy/fmt/frozen-C pass. Audit exit0 reports
phases61/gaps755/alta155/rc_mapped187; status/self-test pass with1039 asserted,
74 documented check-only,0pending. Corrected full nextest passed **2308/2308** in340.094s,0skipped; workspace
doctests passed and direct directive corpus passed **2302/2302**, all exit0.
Initial full nextest was2307/2308: bounds fixture used invalid
`check-pass`; corrected to `run-pass` plus documented `check-only`, preserving
all memory-decision assertions. The fresh full run is the passing result above.
Parent also reloaded all104 artifact hashes and recomputed all30 owner timing
summaries/ABBA groups without mismatches. No commit or merge.

```yaml
spec_ref: "Phase15 rev8 frozen P15.5.1i; Phase16 rev15 frozen section5.1/5.2"
files_changed:
  - path: crates/analyses/src/mir_storage/owner_return.rs
    why: "Source-aware fresh Array/POD owner placement with fail-closed shape/call/exposure checks."
  - path: crates/analyses/src/mir_storage.rs
    why: "Share source-aware query while preserving conservative legacy entry point and placement precedence."
  - path: crates/driver/src/pipeline.rs
    why: "Supply actual definition/source provenance."
  - path: crates/analysis/src/semantic.rs
    why: "Use the same source-aware storage query in semantic analysis."
  - path: crates/analyses/src/mir_drops.rs
    why: "Disarm the final returned owner's scope Drop before it runs; preserve earlier lifetimes."
  - path: crates/driver/tests/owner_value_returns.rs
    why: "Native values/counts/moves/overwrite/fences/collection checks."
  - path: tests/storage/owner_value_return*.tn
    why: "Directive fixtures, expected outputs and check-only memory boundaries."
  - path: docs/ledger/probes/A16-15.tn
    why: "Extend the existing probe to cover a trailing older-local ScopeEnd."
  - path: docs/ledger/closed.tsv
    why: "Record the expanded regression and correction without weakening defect expectations."
  - path: docs/audit/phase-16.md
    why: "Keep the existing A16-15 explanation current."
  - path: projects/performance/ecs_churn
    why: "Real ECS allocation domains, lifetimes, reserve/reuse pairs and pool decision."
  - path: projects/performance/owner_returns
    why: "Separate header/payload counts, full-field oracles, cache parity and stock negative evidence."
  - path: docs/plans/phase-15-storage-analysis.md
    why: "CHANGELOG-first rev8 rule with synchronized status/index/roadmap."
invariants_preserved:
  - "Owners remain non-Copy; buffers retain their allocator and lifecycle."
  - "No I3, external GC registry, caller-destination convention or ABI change."
  - "Explicit managed, address/view/capture, recursive-call and frame-bound fences remain conservative."
  - "Overwrite constructs the new value before destroying the old one."
  - "Exactly-once payload Drop and roots across explicit collection are checked natively."
spec_gaps_found: []
tests_added:
  - "Drop flag RED/GREEN with trailing ScopeEnd and earlier reinitialized lifetime."
  - "12 native O0/O2 GC/noGC ownership/count/fence cases."
  - "Two forced default-GC cases with stack proof and all96 fields checked."
  - "Managed/64KiB/recursive-helper conservative placement decisions."
commands_run:
  - cmd: "cargo build --workspace; cargo check --workspace --all-targets"
    result: pass
    note: "Separate exit0 logs in reports/ecs-owner-returns."
  - cmd: "cargo clippy --workspace --all-targets --all-features -- -D warnings; cargo fmt --all -- --check; cargo build -p codegen-c"
    result: pass
    note: "All exit0; C development remains frozen."
  - cmd: "cargo nextest run --workspace --no-fail-fast (first full run)"
    result: fail
    note: "2307/2308; unsupported new check-pass directive, corrected without changing assertions."
  - cmd: "cargo nextest run --workspace --no-fail-fast (corrected full run), doctests and directive corpus"
    result: pass
    note: "Corrected full2308/2308 in340.094s,0skipped; workspace doctests and direct corpus2302/2302 pass, all exit0."
  - cmd: "python scripts/reverify_gaps.py --tn reports/ecs-owner-returns/tn-final.exe"
    result: pass
    note: "Actual exit0 OPEN2/DRIFT0/REGRESSION0/ok208; expanded A16-15 included. Baseline expansion first reproduced REGRESSION1."
  - cmd: "audit_consolidate.py; check_status.py --self-test; check_status.py"
    result: pass
    note: "Exit0; 1039 asserted,74 check-only,0pending."
  - cmd: "ECS and owner sidecar stock/count/cache/oracle stages"
    result: pass
    note: "256+1920 stock samples; performance outcome is not a pass criterion. Unresolved noGC slowdown retained."
metrics_exceeded:
  - rule_id: ENG-3.1
    value: "Manual review: type/call whitelists have more than10 decision alternatives."
    justification: "Explicit fail-closed MIR/type matching is cohesive; splitting per variant would hide the proof surface. No numeric complexity gate was invented."
  - rule_id: ENG-3.3
    value: "acyclic traversal has five nested control levels,28 lines."
    justification: "Direct traversal keeps the recursive-cycle exclusion visible; no indirect dispatch or general framework introduced."
open_risks:
  - "NoGC stock candidate slowdown also affects unchanged controls; cause and optimized executable layout are unresolved."
  - "Stage1 is an isolated experiment, not a throughput-backed integration recommendation."
  - "Raw-pointer/public ECS factories remain outside this first family; stage2 construction into caller storage is deferred."
  - "Existing A41-15 and A54-19 stay open."
```
