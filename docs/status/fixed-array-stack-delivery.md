# Bounded fixed-array stack placement

Delivery record, 2026-11-25, `codex/borrow-safety-no-gc` on
`5f539913`, isolated worktree with earlier I1/I2 changes. No commit or merge.

Phase 15 rev 6 permits a bounded fixed-array-containing Copy value to leave a
callee through a value copy without promoting its backing local to Heap+Owned.
This addresses the measured named-array factory allocation. It does not provide
owner return slots, alter physical reclamation, or change allocator routing.

```yaml
spec_ref: "Phase 15 rev 6, frozen, section 5.1b / P15.5.1h"
files_changed:
  - path: "crates/analyses/src/mir_storage.rs"
    why: "Select bounded fixed-array Copy placement after existing precedence checks; retain the old plain-Copy domain."
  - path: "crates/analyses/src/mir_storage/array_copy.rs"
    why: "Conservative type eligibility and body-wide address/view/capture/call fence."
  - path: "crates/driver/tests/fixed_array_stack.rs"
    why: "Execute allocation, value-copy, address and resource-Drop contracts at O0/O2 in GC/no-GC."
  - path: "tests/storage/fixed_array_value_return.tn"
    why: "Directive-driven native regression and complete result checks."
  - path: "tests/storage/fixed_array_value_return.expected"
    why: "Expected native result."
  - path: "tests/storage/escaping_owned_small.tn"
    why: "Keep the escaping-resource test on dynamic owning storage outside the new Copy rule."
  - path: "tests/storage/explain_memory.tn"
    why: "Retain the heap diagnostic contract using a dynamic owner."
  - path: "tests/storage/explain_memory_aggregate_escape.tn"
    why: "Retain the embedded-owner heap contract using a dynamic owner."
  - path: "crates/driver/tests/managed_storage.rs"
    why: "Check the 16-byte dynamic owning-record heap allocation explicitly on 64-bit LLVM."
  - path: "docs/plans/CHANGELOG.md; docs/plans/phase-15-storage-analysis.md; docs/plans/README.md; docs/IMPLEMENTATION_PLAN.md; docs/status/phase-15.md"
    why: "CHANGELOG-first normative revision and synchronized phase status."
  - path: "manual/05-ownership-memory.md; docs/design/README.md; docs/design/owned-return-slots-research.md"
    why: "Explain the bounded optimization and separate owner return-slot investigation."
  - path: "projects/performance/allocation_growth/native_remap_probe.py"
    why: "Ignored, reproducible old/new compiler comparison and isolated native-remap experiment."
  - path: "docs/audit/phase-54.md; docs/ledger/probes/A54-19.tn; docs/ledger/probes.tsv; docs/ledger/GAPS.md; docs/status/phase-54.md"
    why: "Record the pre-existing symbolic-repetition limitation and its deterministic probe; refresh generated ledger/status blocks."
  - path: "AGENTS.md; docs/status/fixed-array-stack-plan.md; docs/status/fixed-array-stack-delivery.md"
    why: "Record every ledger run and final implementation/measurement evidence."
invariants_preserved:
  - "Explicit managed/traced precedence and 64 KiB per-local bound."
  - "Borrowed/place results, resource owners, Drop timing, pinning, I1/I2 loans and public ABI."
  - "No production runtime, allocator, external tracing registry or implicit free changes."
  - "Frozen C backend builds; new execution coverage uses LLVM."
spec_gaps_found:
  - description: "A symbolic const parameter used as an array repetition count is rejected E5407 before specialization, even at repeated<2>(); baseline and current compiler agree."
    marker: "SPEC-GAP: A54-19 / P54.2.2.1, P54.2.6.3"
    resolution_chosen: "Record the existing limitation with a check-only ledger probe; keep native placement coverage on concrete lengths and do not claim generic repetition fixed."
tests_added:
  - "Unit: nested/empty arrays and aggregate returns; size boundary; explicit managed; address/index, read-aggregate/write-scalar call, closure/indirect and borrowed-return exclusions; string and address-sensitive type exclusions; old scalar behavior."
  - "Native: independent copies, complete Row fields, nested/enum/empty returns, named-array mutation, address fence and exactly-once resource Drop in four compiler/runtime modes."
commands_run:
  - cmd: "cargo fmt --all -- --check"
    result: "pass"
    note: "final-fmt.exit=0"
  - cmd: "cargo check --workspace --all-targets; cargo clippy --workspace --all-targets --all-features -- -D warnings"
    result: "pass"
    note: "final-check.exit=0 and final-clippy.exit=0"
  - cmd: "cargo build --workspace; cargo build -p codegen-c"
    result: "pass"
    note: "gate-build.exit=0 and gate-codegen-c.exit=0"
  - cmd: "cargo nextest run --workspace --no-fail-fast; cargo test --workspace --doc"
    result: "pass"
    note: "2275/2275, 386.955 seconds; doctests exit 0. First full run had two stale Heap expectation failures; migrated the owning-resource fixtures, then reran the full suite successfully."
  - cmd: "reports/fixed-array-stack/tn-final.exe test tests"
    result: "pass"
    note: "2291 passed, 0 failed; final-corpus.exit=0"
  - cmd: "python scripts/reverify_gaps.py --tn reports/fixed-array-stack/tn-final.exe; python scripts/audit_consolidate.py"
    result: "pass"
    note: "ledger-final.exit=0: OPEN=2 (A41-15, pre-existing A54-19), DRIFT=0, REGRESSION=0, ok=206. Audit exit 0: phases=61 gaps=753 alta=153 rc_mapped=185. Both ledger runs recorded in AGENTS.md."
  - cmd: "python projects/performance/allocation_growth/native_remap_probe.py; python projects/performance/allocation_growth/implementation_report.py"
    result: "pass"
    note: "1008 stock timing samples, 216 boundary executions, 72 separate counter runs, 32 owner-boundary checks, 6 separate native-remap observations; source/runtime/compiler/binary hashes verified."
  - cmd: "python scripts/check_status.py --self-test; python scripts/check_status.py; git diff --check"
    result: "pass"
    note: "status-final-self.exit=0; status-final.exit=0: 1031 asserted, 73 check-only, 0 pending; all banners/index/roadmap agree. whitespace-final.exit=0 after normalizing the generated GAPS.md newline encoding."
metrics_exceeded:
  - rule_id: "ENG-3.6"
    value: "mir_storage.rs: 984 nonblank lines versus 905 at HEAD"
    justification: "The existing co-located storage unit tests grow; new eligibility logic is isolated in array_copy.rs. No unrelated test/module reshuffle."
open_risks:
  - "The body-wide fence misses safe optimization opportunities; it deliberately avoids a new partial alias analysis."
  - "The limit is per local, not a whole-frame stack budget."
  - "The native fixture covers concrete lengths; generic length instantiations are not claimed by its execution coverage."
  - "A54-19 is a pre-existing generic repetition limitation, reproduced on both compilers and left open."
  - "Owner return slots remain a separate research stage."
  - "I3 remains blocked on alias/exclusivity proof and any external tracing/STW protocol, including the existing A41-15 limitation."
```

## Executable controls

The new unit expectations failed before implementation (Heap versus Stack).
Disabling the address fence makes its exclusion test fail; the source was
restored before validation. Running the new allocation-budget fixture with the
old compiler fails its zero-allocation assertion. Logs and controls are retained
under ignored `reports/fixed-array-stack/`.

The 64-KiB boundary was executed in all four native modes, then reduced to a
1-KiB routine CI fixture: the large literal made the four-mode test take about
399 seconds. The old compiler also exceeded a 150-second build timeout for that
stress source, so this is not attributed as a demonstrated new regression.

## Validation and measurements

The final full suite passes: **2275/2275**, workspace doctests and **2291/2291**
directive tests. All workspace/all-target checks, all-feature clippy, formatting,
workspace build and frozen C build pass. Logs retain both the initial stale-test
failures and the successful full rerun, rather than presenting only rechecks.

Matched results and method are in
[the performance report](../../projects/performance/allocation_growth/IMPLEMENTATION.md).
The same named-return program now uses 8 allocations with exact reservation,
instead of 160008. For 64-byte records, median GC time changes **25.376 → 2.188 ms**,
and no-GC **6.514 → 2.193 ms** (21 samples each). These are construction-workload
results, not an end-to-end ECS speedup claim. All no-GC counter executions balance
allocations/releases. C/Rust O2 baselines and p95/min/max are retained.

The owner factory/caller counts and checksums remain unchanged across compilers.
The isolated native remap experiment has a stock-relink control and separate
in-place observations; it is not shipped in the runtime. A reversible UTF-8/cp1252
decoding mismatch in the old dumped runtime was detected before timing; reversing
it yields exact equality with the freshly extracted runtime (recorded in JSON).

Ledger revalidation: **OPEN=2, DRIFT=0, REGRESSION=0, ok=206**. A54-19 is the
newly documented existing symbolic-repetition rejection; A41-15 remains open.
No other new gap or regression is claimed. Independent read-only review of the
placement implementation found no actionable issue; benchmark validation and
controls were executed locally. A follow-up attempt to reuse that reviewer was
unavailable, so no independent execution or follow-up benchmark review is claimed.

## Follow-up boundaries

[Owner return-slot research](../design/owned-return-slots-research.md) distinguishes
an owner record's temporary storage from its payload and considers a stack-local
owner before any new internal destination convention. Construction order,
partial cleanup, fresh destinations, moved flags, Drop timing, roots and ABI/cache
identity need separate specification and executable proof before implementation.

Native growth is investigated on generated runtime copies only. The prototype
uses native realloc for payload alignments up to the pointer width and retains
the old allocate/copy/free path for larger alignments. It does not implement
native resize, OS page remapping, a managed-GC realloc, or a production allocator
change. Results must be interpreted for the tested Windows x64 allocator.
