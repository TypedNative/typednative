# Bounds-check availability and call-effect integration

2026-11-27, parent aa682e11; uncommitted compiler work. No ECS implementation,
allocator, ABI, GC or I4 policy change.

```yaml
spec_ref: "Phase23 rev8 frozen (transitive effects); Phase34 rev8 conservative legality; no normative rule changed"
files_changed:
  - path: "crates/analyses/src/mir_bounds.rs; lib.rs"
    why: "Final-MIR must-available successful-check facts and conservative closed scalar call graph admission."
  - path: "crates/analyses/src/alias.rs"
    why: "Shared bounds-preservation query; write scalar formal modifies; unconditional opaque/storage/cancellation translation."
  - path: "crates/driver/src/pipeline.rs"
    why: "Compute facts from final immutable MIR and hand them directly to LLVM."
  - path: "crates/codegen-llvm/src/lib.rs; runtime.rs; body.rs"
    why: "Narrow body/block/statement facts; suppress only a proven ordinary Index read check."
  - path: "crates/driver/tests/bounds_effects.rs; alias_dump.rs; owner_destination_codegen.rs"
    why: "Positive/invalidating cases, mode cache identity, corrected transitive storage snapshot and removal of a non-contract PE relink byte-equality assumption."
  - path: "docs/ledger/probes/PERF-BOUNDS-WRITE.tn; probes.tsv; closed.tsv"
    why: "Deterministic30 versus unsafe20 oracle for write-call index changes."
  - path: "projects/performance/bounds_effects/"
    why: "Pinned same-source runtime/emission comparisons with independent C fields and negative controls."
  - path: "docs/plans/bounds-effects-implementation.md; docs/status/phase-23.md; AGENTS.md"
    why: "Bounded scope, unchanged normative classification and actual ledger record."
invariants_preserved:
  - "Never hoist a check; first successful read proves only the same stable base/header and index."
  - "Must intersection over reachable predecessors; entry has no facts, including with backedges."
  - "Assignments, moved operands, exposed/indirect storage, unknown effects and lifetime boundaries invalidate facts."
  - "All monomorphized owner bodies must satisfy a closed scalar call graph; write/resource/pointer/environment/recursive graphs excluded."
  - "Only ordinary Rvalue::Index checked loads consume facts; stores, views, SIMD/gather/scatter/raw columns remain unchanged."
  - "No new noalias/memory LLVM attributes, C backend feature, public ABI or language diagnostic."
spec_gaps_found: []
tests_added:
  - "Three RED/GREEN effect-summary regressions: write scalar assignment, no-argument opaque wrappers, non-parameter storage/cancellation translation."
  - "512 independent diamond histories compared with forward execution of both paths."
  - "Nine real-driver tests, including12 native O0/O2 GC/noGC cases plus four cache-mode executions; first/second invalid checks abort."
  - "CFG both/one predecessor, loop first check, header/index reassignment, foreign wrappers and write argument barriers."
commands_run:
  - cmd: "cargo build --workspace"
    result: "pass"
    note: "build-delivery.exit0; frozen C included. Final SHA256 dcc3ea1cf1b1f170c6a500ba7fad36b609eac21a145fbab0e76becdfb2191b5c."
  - cmd: "cargo check --workspace --all-targets"
    result: "pass"
    note: "check-delivery.exit0."
  - cmd: "cargo clippy --workspace --all-targets --all-features -- -D warnings"
    result: "pass"
    note: "clippy-delivery.exit0; toolchain hard-link cache warnings retained."
  - cmd: "cargo fmt --all -- --check"
    result: "pass"
    note: "fmt-delivery.exit0."
  - cmd: "cargo test --workspace --doc"
    result: "pass"
    note: "doc-delivery.exit0."
  - cmd: "cargo nextest run --workspace --no-fail-fast -j16"
    result: "fail"
    note: "Final943.386s run:2357/2358 passed,0skipped. Sole failure was old I4 mode0 relink .text equality, corrected test-only; entire affected binary rerun5/5pass. No clean final full pass claimed. Earlier pre-togglef1 full2356/2356 pass709.005s is separate historical evidence."
  - cmd: "cargo test -p driver --test owner_destination_codegen"
    result: "pass"
    note: "owner-cache-corrected.exit0;5/5,71.57s. All16 O0/O2 GC/noGC field/root/overwrite/count executions and same-mode cache-hit check retained."
  - cmd: "cargo test -p driver --test bounds_effects"
    result: "pass"
    note: "native-cache-final.exit0;9/9,49.14s; explicit0/1/unrecognized-mode behavior and separate stored IR/native cache hit."
  - cmd: "TN_EXPERIMENTAL_BOUNDS_CHECKS=1 tn-delivery-final.exe test tests"
    result: "pass"
    note: "corpus-delivery.exit0:2302/2302."
  - cmd: "TN_EXPERIMENTAL_BOUNDS_CHECKS=1 python scripts/reverify_gaps.py --tn reports/bounds-effects/tn-delivery-final.exe"
    result: "pass"
    note: "ledger-delivery.exit0:OPEN3/DRIFT0/REGRESSION0/ok209; includes PERF-BOUNDS-WRITE, recorded in AGENTS."
  - cmd: "python scripts/audit_consolidate.py; python scripts/check_status.py --self-test; python scripts/check_status.py"
    result: "pass"
    note: "audit61phases/755classified/155high/187RC;1039asserted/74check-only/0pending. Actual exit0 markers retained."
  - cmd: "bounds_effects native/compile studies and independent recomputation"
    result: "pass"
    note: "384stock/72functional/24negative;192 emission observations across three separate cohorts;24 final emitted modules byte-identical to measured references and24 native field audits. All hashes, logs, orders and14 initial runtime/emission summary rows plus four final cost rows checked independently."

metrics_exceeded:
  - rule_id: "ENG-3.5"
    value: "Transfer takes8 explicit context/state arguments versus5–7 guideline."
    justification: "Keep borrowed immutable MIR/type/effect context and mutable facts/output explicit; no artificial wrapper introduced solely to satisfy a metric."
  - rule_id: "ENG-3.4/ENG-3.3"
    value: "Transfer function about90lines, plus nested conservative admission/dataflow checks."
    justification: "Keep invalidation and proof generation together for safety review; independent static review found no concrete important issue. Test history generation is separate."
open_risks:
  - "This is identical-check availability, not general interval/affine inference or first-check removal from source comparison guards."
  - "Resource/read-view call families, dynamic/closure calls and recursive scalar SCCs remain conservative barriers."
  - "LLVM already removes the redundant checks at O2 in the measured families; raw IR improvement alone is no runtime speedup claim."
  - "Effects are recomputed for final MIR only when opted in and a body has at least two indexed reads. Isolated ECS overhead3.98% by medians; no O2 benefit established."
  - "Final default ECS emission remains3.69% slower than baseline by medians in its separate variable cohort. Shared effect correctness is retained; SCC/cache/demand work remains."
  - "One full-run test-only failure required a scoped corrected rerun; no clean final full-suite pass is claimed."
  - "No new C/Rust/Zig ranking or ECS speedup claim."
```

Implementation and safety

The range certificate originates at a checked load that actually succeeded.
A fact identifies exactly two MIR locals: sequence header and integer index.
Reassigning either removes it; opaque operations and lifetime boundaries clear
facts. Body-wide exposure exclusion keeps later-created aliases conservative.
Forward must-dataflow starts empty, intersects every reachable predecessor and
only marks redundant loads after convergence. Thus a loop backedge cannot prove
the first iteration's check, and an unchecked branch cannot prove a join.

The existing EffectMap is reused, with two missing transfers corrected. Assigning
a write formal changes caller storage even when the formal is scalar. Opaque,
program-storage and cancellation effects belong to the call itself and must
propagate even when the actual-argument list is empty. The former alias snapshot
incorrectly omitted main's transitive read/write of counter; updating its exact
expected output strengthens it rather than weakening a safety assertion.

Effects alone do not authorize the new optimization. The first call consumer
also checks every concrete owner body: scalar locals/results only, no write
formals, no environments/resources/addresses, whitelisted arithmetic/bookkeeping,
and direct calls to already-admitted scalar owners with existing exact names.
The least fixpoint excludes recursive cycles. Generic owners require all bodies,
not one favorable instance. Unknown/dynamic calls never reuse a check.

Driver emission computes fresh facts immediately before the immutable LLVM
backend call, keyed by BodyKey/block/statement. Only a matching ordinary Index
assignment can suppress its read guard; the flag is reset after each statement.
No MIR mutation or stale-generation refresh is involved. Slot specializations
retain the same MIR statement identity and their separate disjoint-output proofs.

Validation history

The initial RED check emitted2 guards instead of1, as independently confirmed
with the old pinned compiler. An early driver-test harness reused one Scratch
tag across concurrent tests; unique tags fixed that test-only race. The alias
summary's write-formal and zero-argument translation defects then failed three
unit tests before correction. Native changed-index failures were never accepted
as expected behavior. Original first traps and arithmetic semantics remain.

A first sandbox full run was interrupted after Windows junction/path-case
failures plus the newly expected transitive-storage snapshot mismatch. The
snapshot was corrected with its semantic justification above. A full host retry
uses a workspace-owned scratch path without weakening path assertions. Logs are
retained separately; an interrupted run is not a passing gate.

The first benchmark preparation exported address_of(xs), which deliberately
excludes it from this proof family. Its guard-count assertion failed before any
timing. A fresh preparation audits scalar values instead, so the local header
remains unexposed. The C oracle rejects a perturbed first value; that is an
oracle-boundary negative control, not a claim to mutate the compiler array.

Independent read-only review by Russell found no concrete important safety or
correctness issue in invalidation, joins/loops, effect propagation or LLVM
statement identity. It performed no tests, edits or builds. Execution and raw
measurement checks remain the parent's responsibility.

Final policy and results

Effect fixes are active; check availability stays default off, enabled only by
TN_EXPERIMENTAL_BOUNDS_CHECKS=1. Cache identity includes bcev1 and the effective
mode. This prevents program artifacts built with one mode being mistaken for
the other. Same-mode cache-hit artifact bytes and per-mode stored IR are checked.

The enabled historical comparison has O2 native parity and mixed short O0
intervals; it adds about4% to emission in that cohort. Final same-compiler
isolation confirms ECS analysis-on overhead3.98% by medians (7/8 blocks slower),
without an O2 output benefit. Default-final versus baseline still shows ECS
emission3.69% slower in a separate variable cohort; the correctness fixes are
kept. These costs are explicit and are not all assigned to one cause. Exact
figures, block ranges and all negative controls:
[results](../../projects/performance/bounds_effects/RESULTS.md).

Raw logs and exit markers: reports/bounds-effects/. Final compilerdcc3ea1c is
immutable. Benchmarkf1c37abe remains separately pinned; final default/opt-in
LLVM modules match the measured old/enabled references exactly for all24 cases,
with native fields checked. The UTF8 cleanup afterf1 restores comments and one
unsupported-target diagnostic; no measured supported-target IR change.

A previous I4 test also assumed bitwise .text equality after relinking mode0.
The reproduced difference includes RIP-relative import-table displacements,
while the emitted LLVM is identical. Removing that non-contract assumption is
justified under ENG-4.4: mode-specific calls, every field/root/overwrite/release
oracle, O0 mode-change check and exact same-mode cache hit remain asserted.
The full run has2357 passes/one obsolete assertion; its corrected entire test
binary passes5/5. No final full clean pass is claimed or inferred from a marker.

No commit/merge/push, native allocator change or default promotion. Existing
unrelated worktree changes remain. Benchmark files are local under the existing
/projects ignore rule and need explicit inclusion in a later authorized commit.
