# Owner construction proof transport

2026-11-27, HEAD7ff90b0f, uncommitted analysis work.

Scope: implement step1 of the agreed sequence, preserving/revalidating candidate
identity across the canonical Drop and storage passes. Physical destination
selection and LLVM destination construction remain subsequent steps.

`construction::transport::prepare` discovers candidates while holding an exclusive
borrow of the MIR, type results, definitions and sources. `Prepared::lower` runs
the existing escape/storage analyses, storage boundary check, liveness, Drop
elaboration, storage application and Drop verification. It does not implement a
second version of those passes. Already elaborated input is rejected.

The adapter checks the two canonical generation advances. It preserves body keys,
instance metadata, original local declarations and CFG terminators; appended flags
must have unique positional local IDs. The call, returned constructor and numeric
POD initializers must each be found exactly once by their complete instruction
content. Their updated program points replace the old statement indices. A
changed, removed or ambiguous identity invalidates the whole batch. Existing
resource source locals remain distinct. Exact Debug text is a conservative
session-only equality guard, without hashing or persistence; it is not a cache
format or a complete semantic equivalence checker.

`Validated` exposes immutable borrowed facts and MIR. Safe Rust prevents mutation
while those facts are borrowed; a compile-fail doctest checks this API boundary.
Releasing the borrow permits further passes, after which these tokens/references
cannot be reused. There is no API to refresh a stale generation unconditionally.
Failure after a pass does not roll back MIR: it returns no validated token.

This is a research adapter exercised by real frontend tests, not a replacement
for the driver pipeline. The production pipeline has diagnostic stages between
Drop and storage, followed by further rewriting; those stages must remain when a
future consumer is integrated. No physical destination, root publication, ABI,
cleanup redesign, LLVM coalescing or production speedup is authorized here.
Frozen Phase15rev8 is unchanged.

Execution record:

- Initial adapter stub compiled and failed the real factory transport test as
  intended (`transport-red-runtime.log`).
- The initial test assumed every call shifts. Canonical passes only prefix the
  entry block, so a loop call can retain its point. The final test covers both
  cases and requires a shifted point in the straight-call case.
- Duplicate appended local ID control reproduced a missing guard
  (`transport-id-red.log`); positional-ID validation makes it reject.
- Initial ambiguous-body fixture wrongly assumed a source name survived in the
  MIR call symbol. It now obtains the caller key from the actual typed candidate;
  ambiguity rejects before generation changes.
- 279 analyses tests and12 real frontend tests pass. Frontend cases verify updated
  call, constructor and POD initializer points, actual storage/drop statements,
  Drop verification and refusal of second elaboration. One compile-fail doctest
  passes. Existing negative ownership/storage fences remain.
- Workspace check, clippy-all-targets/all-features and frozen-C build exit0.
  Toolchain incremental-cache hard-link fallback warnings are retained.
- First full-nextest preparation failed with Windows access-denied replacing
  `target/debug/tn.exe` while ledger validation was using it; no test result is
  claimed from that attempt. Full validation results follow below.
- The first host full run later stopped without an exit marker after reporting
  prolonged native/corpus tests. A process inventory found no remaining process
  from that run; it is incomplete evidence, not a passing gate. A new complete
  run uses8 nextest workers and `TN_TEST_JOBS=8`, retaining the interrupted log.

Final complete retry: **2332/2332 tests passed**,0skipped,671.390s; actual
exit0 in `reports/owner-integration/transport-nextest-final.exit`. Full workspace
doctests also exit0. Earlier failed/interrupted attempts remain separately retained.
No production timing was run because this adapter has no driver/codegen consumer.

```yaml
spec_ref: "Phase15 rev8 frozen; owned-return-slots-research.md proof transport research"
files_changed:
  - path: "crates/analyses/src/mir_storage/construction/transport.rs; crates/analyses/src/mir_storage/construction.rs"
    why: "Borrow-bound, fail-closed transport through canonical Drop/storage passes with relocated instruction points."
  - path: "crates/analysis/tests/owner_construction.rs"
    why: "Exercise real factory/caller transport, preserve existing candidate tests, and reject ambiguous bodies and repeated elaboration."
  - path: "docs/design/owned-return-slots-research.md; docs/status/owner-proof-transport.md; AGENTS.md"
    why: "Record validation, execution decisions and remaining consumer obligations."
invariants_preserved: [production pipeline, public ABI, emitted LLVM, canonical Drop and storage semantics, source resource identities, frozen phase status]
spec_gaps_found: []
tests_added: [real straight-call and loop transport, relocated call/constructor/POD points, duplicate body key refusal, second elaboration refusal, original local metadata and CFG preservation, unique appended local IDs, missing or duplicate instructions, immutable token compile-fail]
commands_run:
  - cmd: "cargo test -p analyses --lib; cargo test -p analysis --test owner_construction; cargo test -p analyses --doc"
    result: pass
    note: "279 analyses,12 frontend,1 compile-fail doctest; transport-* logs under reports/owner-integration."
  - cmd: "cargo check --workspace --all-targets; cargo clippy --workspace --all-targets --all-features -- -D warnings; cargo build -p codegen-c"
    result: pass
    note: "All actual exit0."
  - cmd: "cargo build -p driver; python scripts/reverify_gaps.py; python scripts/audit_consolidate.py"
    result: pass
    note: "Actual exit0; OPEN3/DRIFT0/REGRESSION0/ok208; audit61phases/755classified gaps/155high/187RC; AGENTS.md updated."
  - cmd: "cargo fmt --all -- --check; python scripts/check_status.py --self-test; python scripts/check_status.py"
    result: pass
    note: "Actual exit0;1039asserted/74check-only/0pending; banners/index/roadmap agree."
  - cmd: "cargo test --workspace --doc"
    result: pass
    note: "Actual exit0, including the new immutable-token compile-fail doctest."
  - cmd: "TN_TEST_JOBS=8 cargo nextest run --workspace --no-fail-fast -j 8"
    result: pass
    note: "Final complete retry:2332/2332,0skipped,671.390s,exit0; transport-nextest-final.log/.exit. Initial access-denied preparation and interrupted first host attempt retained separately."
  - cmd: "production performance benchmark"
    result: skipped
    note: "No driver/codegen consumer or emitted-program change; prior IR gains are not new compiler gains."
metrics_exceeded:
  - rule_id: ENG-3.4
    value: "Transport lower method exceeds80 lines."
    justification: "Keep exclusive-borrow pass ordering, identity validation and relocation together; reuse canonical analyses/passes without duplicated semantics."
open_risks: [research adapter not installed in driver, physical destination storage and layout unproved, further MIR passes require their own transport, root publication and partial cleanup unproved, private ABI/cache/debug integration pending, no production performance claim]
```
