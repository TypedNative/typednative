# Owner destination storage and layout validation

2026-11-27, HEAD7ff90b0f, uncommitted analysis and native-test work.

The transported candidate now exposes a borrow-bound, immutable destination
layout requirement. It admits only a direct stack slot: either a unique
StackLocal selection in the entry prefix or a compiler temporary without an
allocation/storage override. It excludes arguments, access-backed locals,
explicit local storage/alignment/parallel metadata and multiple definitions.
A sole Call assignment rules out the address-backed representations the LLVM
prologue selects from other assignments. POD sources must remain stack slots.

The first test exposed an important existing distinction: storage analysis skips
ordinary compiler temporaries, whereas LLVM still emits their direct alloca.
Missing ResolveStorage is therefore accepted only for this constrained temporary
family, not for arbitrary user locals. HeapOwned/HeapTraced, allocations, duplicate
or misplaced selections fail closed. No heap-slot family was added.

The canonical type-layout module now provides struct_field_offset. It uses the
existing size/alignment rules and checked accumulation; it does not round a
prefix to its aggregate size (u64,u8,u8 has offsets0,8,9). No existing layout
calculation was replaced. The destination query uses instantiated field types,
checks source type equality, field alignment, containment and non-overlapping
ranges. Zero-sized redirections, packed/row-major records and owners above64KiB
remain excluded. The result is not a persisted cache or ABI certificate.

Real frontend checks assert explicit layouts:4088bytes/align8 and4096bytes/align32,
with the506-u64 field at offset40, size4048, align8. Additional cases put the POD
field first (offset0) or add a leading u8 (offset48), and reject an empty POD.

The native test inspects each of the two actual caller result slots in raw LLVM:
the value returned by each factory call must be stored into a direct owner alloca
with alignment8 or32. This is distinct from checking an arbitrary alloca elsewhere
in the module. Eight executions cover both alignments, O0/O2 and GC/noGC. A linked
C observer borrows the final owners' addresses for one call, checks alignment,
offset40, disjoint object ranges and all506 numeric elements of each owner. TN
also checks the independent Array payloads. Wrong-offset and same-object controls
return0 before dereferencing an invalid candidate. The observer retains no pointer.
These tests use explicit sizes/offsets; they do not compare with the frozen C backend.

Limits: layout facts and current raw LLVM slots are validated, but no new LLVM
consumer redirects construction. Native address observations apply to the final
named owners; raw IR separately verifies the call-result temporary slots. There
is no claim that either observation proves future sret root publication or partial
cleanup. Runtime bounds/GC behavior, private ABI/cache/debug identity and
further-pass proof transport remain obligations before activation. No production
benchmark was run and no prior prototype gain is attributed to this compiler.
Phase15rev8 and the public ABI are unchanged; no commit was made.

Execution record: offset and destination stubs first failed their tests; the
missing temporary storage marker was reproduced and resolved with the constrained
implicit-slot rule. Initial clippy rejected a manual divisibility expression;
the final expression uses the standard integer method without a lint suppression.
Raw native tests passed before and after tightening the IR check to the exact
call-result slots. Earlier failed logs remain under reports/owner-integration.

Final workspace gate: **2338/2338 tests passed**,0skipped,488.320s, actual
exit0 (`reports/owner-integration/destination-nextest.exit`). Full corpus
execution, LLVM verification, diagnostics, formatter and frontend/CLI parity
all passed within that run.

```yaml
spec_ref: "Phase15 rev8 frozen; existing canonical layout/alignment rules; owned-return-slots-research.md"
files_changed:
  - path: "crates/ty/src/layout.rs"
    why: "Provide checked field offsets in the canonical layout owner, with explicit padding/packed tests."
  - path: "crates/analyses/src/mir_storage/construction/destination.rs; construction.rs; construction/transport.rs"
    why: "Derive immutable stack-slot and field layout requirements from transported candidates."
  - path: "crates/analysis/tests/owner_construction.rs; crates/driver/tests/owner_destination_layout.rs"
    why: "Validate typed layouts and actual LLVM slots plus native owner contents/addresses in both memory modes."
  - path: "docs/design/owned-return-slots-research.md; docs/status/owner-destination-layout.md; AGENTS.md"
    why: "Record evidence and distinguish layout validation from production destination construction."
invariants_preserved: [existing type layouts, public ABI, production pipeline, emitted LLVM, original Drop and root behavior, source owner separation, frozen phase status]
spec_gaps_found: []
tests_added: [prefix padding offsets, packed offset helper, implicit/direct stack selection, duplicate/misplaced/heap selection refusal, bounds/overflow/alignment refusal, field order, type alignment32, empty POD refusal, two exact raw LLVM call-result slots, native full-field and disjoint-address checks, wrong-offset and same-owner controls]
commands_run:
  - cmd: "cargo test -p analyses --lib; cargo test -p ty --lib; cargo test -p analysis --test owner_construction"
    result: pass
    note: "281 analyses tests,153 type tests,14 real frontend tests; destination-* logs."
  - cmd: "cargo test -p driver --test owner_destination_layout"
    result: pass
    note: "8 native executions;16 valid owner audits/16 rejected controls and8096 POD comparisons, plus payload output checks; raw IR checks4 exact result slots. Final log destination-native-final.log."
  - cmd: "cargo build -p driver; cargo check --workspace --all-targets; cargo build -p codegen-c; cargo test --workspace --doc"
    result: pass
    note: "Actual exit0; destination-{driver,check,frozen-c,doc}.exit."
  - cmd: "cargo clippy --workspace --all-targets --all-features -- -D warnings"
    result: pass
    note: "Final retry exit0 in destination-clippy-final.exit; initial lint failure retained separately. Toolchain hard-link fallback warnings retained."
  - cmd: "python scripts/reverify_gaps.py; python scripts/audit_consolidate.py"
    result: pass
    note: "Full actual exit0; OPEN3/DRIFT0/REGRESSION0/ok208; audit61phases/755classified gaps/155high/187RC; AGENTS.md updated."
  - cmd: "cargo fmt --all -- --check; python scripts/check_status.py --self-test; python scripts/check_status.py"
    result: pass
    note: "Actual exit0;1039asserted/74check-only/0pending; banners/index/roadmap agree."
  - cmd: "production throughput benchmark"
    result: skipped
    note: "No production consumer or emitted-program change; native C helper checks layout/content only."
  - cmd: "TN_TEST_JOBS=8 cargo nextest run --workspace --no-fail-fast -j 16"
    result: pass
    note: "2338/2338,0skipped,488.320s,actual exit0; destination-nextest.log/.exit."
metrics_exceeded:
  - rule_id: ENG-3.4
    value: "Destination analysis spans87 lines."
    justification: "Keep storage, instantiated type and field-range obligations together; delegate canonical offsets to ty."
open_risks: [no LLVM consumer, future root publication and partial cleanup unproved, private ABI/cache/debug identity pending, further rewrites require transport, native evidence is current x86_64 host only, no throughput claim]
```

## Scoped commit verification

The delivery commit was independently validated from canonical staged tree
`e2c1f1da`, extracted with core.autocrlf=false to reports/p2. The snapshot excludes
pending allocator, interface and auto-vectorization work. Its code/test bytes
match the delivery; later edits only record verification results.

Selected gates: build driver, check workspace/all-targets, clippy/all-features,
fmt,271 analyses tests,153 type tests,14 frontend tests, the compile-fail doctest,
and the native layout test with8 O0/O2 GC/noGC executions all pass. Status and
self-test pass1036asserted/74check-only/0pending. The matching selected ledger is
OPEN3/DRIFT0/REGRESSION0/ok206, exit0; audit61phases/753classified gaps/153high/185RC.
Logs and actual exit files: reports/owner-integration/commit-selected-*.
The benchmark oracle/generator/order self-test passes as well.

The2338-test and208-closed-probe full-worktree results above are separate evidence;
they are not claimed as complete-suite results for the selected snapshot. Research
scripts/results and the untriaged indexed-address probe are included; raw target
artifacts, binaries and unrelated pending changes are excluded from the commit.
