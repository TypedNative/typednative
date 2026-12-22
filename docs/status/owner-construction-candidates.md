# Joint owner construction candidate planning

2026-11-27, on7ff90b0f, uncommitted analysis work.

Historical initial planner delivery. The subsequent bounded loop-renewal family
and intermediate GC diagnostic are recorded in
[lifetime/root validation](owner-lifetime-root-validation.md). The initial loop
exclusion described below has been superseded for that family; no LLVM consumer
has been enabled.

Connected caller freshness, canonical stdlib/callee eligibility and unique POD
field materialization in one MIR planner. Real TypedNative frontend tests cover
accepted Array/POD construction and conservative negatives: loop reuse, no POD
field, scalar read-access fence, repeated source field, oversized owner and
explicit managed storage. Exact callee symbols distinguish generic instances.

The planner is read-only and does not enable return-slot lowering. In particular,
root publication and loop-lifetime renewal are not yet proved, so previous IR
prototype gains are not gains from this implementation. The returned constructor must itself be fresh and dominate the sole return.
Plans carry caller/callee keys and the current MIR generation; they are ephemeral
and cannot be persisted as ABI decisions. The initial positive test used a
scalar read-access form and was correctly refused by the existing fence; the
positive uses the measured numeric-expression family and the read form remains
a negative test. No normative rule or
phase status changed. Other pending worktree changes are retained.

```yaml
spec_ref: "Phase15 rev8 frozen; owned-return-slots-research.md joint candidate research"
files_changed:
  - path: "crates/analyses/src/mir_storage/construction.rs; crates/analyses/src/mir_storage.rs; crates/analyses/src/fresh_result.rs"
    why: "Combine existing proofs with exact callee identity and single-use POD field candidates."
  - path: "crates/analysis/tests/owner_construction.rs"
    why: "Exercise typed real stdlib factories and refusals through frontend and MIR lowering."
  - path: "docs/design/owned-return-slots-research.md; docs/status/owner-construction-candidates.md"
    why: "Record evidence, consumer obligations and remaining loop/root proof boundaries."
invariants_preserved: [existing codegen, public ABI, Drop points, root publication, managed precedence, 64KiB bound]
spec_gaps_found: []
tests_added: [real stdlib factory, loop refusal, absent POD field, scalar read-access refusal, repeated field refusal, oversized owner refusal, explicit managed refusal, multiple return refusal]
commands_run:
  - cmd: "cargo test -p analysis --test owner_construction; cargo test -p analyses --lib"
    result: pass
    note: "8 real frontend tests and273 analyses tests, including216 independent CFG histories."
  - cmd: "cargo check --workspace --all-targets; cargo clippy --workspace --all-targets --all-features -- -D warnings"
    result: pass
    note: "Exit0; final analyses/analysis clippy rerun after refinements; incremental hard-link fallback warnings retained."
  - cmd: "cargo build -p driver; reverify_gaps.py; audit_consolidate.py"
    result: pass
    note: "Final full ledger OPEN3,DRIFT0,REGRESSION0,ok208; audit61phases/755classified gaps/155high/187RC."
  - cmd: "cargo fmt --all -- --check; check_status.py --self-test; check_status.py"
    result: pass
    note: "Status1039asserted/74check-only/0pending."
  - cmd: "full workspace nextest/native performance"
    result: skipped
    note: "Read-only candidate planning has no lowering consumer or emitted-program behavior change."
metrics_exceeded:
  - rule_id: ENG-3.4
    value: "Joint planner exceeds80 lines."
    justification: "Keep identity, return structure and field eligibility checks explicit; reuse canonical ownership and operand analyses."
open_risks: [no LLVM consumer, loop lifetime reuse excluded, rooting and cleanup not certified, benchmark gains remain prototype evidence]
```
