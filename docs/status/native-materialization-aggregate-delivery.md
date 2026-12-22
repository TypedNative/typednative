# Native materialization → bounded aggregate destinations

2026-11-28; existing isolated worktree; implementation and verification completed
before the subsequent user request to commit. No merge. User order5→4;
general compiler optimization, no ECS application rewrite.

## Implemented scope

**5. Native values.** Phase15 rev11 permits the existing bounded Copy return
placement across exact internal closed leaf calls with numeric/native by-value
arguments. Inputs, locals and result contain only numeric/bool/char/unit scalars
or eligible vec/mat/simd/mask values. The certificate rejects ambiguous identities,
write/indirect bindings, closures, explicit/parallel storage, borrowed results,
addresses, globals, memory access and further calls. CFG is forward-only;
128 locals/8 blocks/256 statements bound work. Caller exposure/managed/64KiB
fences remain. This is non-exposure evidence, not nontrapping or LLVM purity.

A named matrix result after `affine(vec)` previously retained a heap backing even
under O2; the direct constructor return did not. The same named result now remains
on the stack and LLVM can keep its components in values/registers. Simple matrix
multiply and native chains already optimized by LLVM receive no extra SSA pass.

Broadcast uses one insertelement and a zero-mask shuffle; one lane remains one
insertion. Constructors reuse that helper. Repeated `Copy` operands of the same
scalar local qualify; expressions already evaluated into distinct MIR temporaries
do not. Tests preserve negative-zero/quiet-NaN payload/infinity bits and single
versus four distinct evaluations. No new FP flags, FMA/reassociation, public
layout or ABI permission. Native-call discovery inspects actual native-argument
sites before requesting return properties and memoizes canonical type facts only
during that immutable analysis.

**4. Destinations.** Phase15 rev12 adds exactly two positive scalar-array dimensions
to experimental private owner slots. The unique outer ArrayRepeat aliases an
existing disjoint output range; the inner row stays independent. Candidate,
transport, lifetime/layout/generation checks, source resource roots/flags and
overwrite/Drop commit remain unchanged. No masks/native/record elements, deeper
arrays, zero-size destinations, multiple-return/error or custom-Drop extension.

Completed I4 results moved into another direct same-type stack local use canonical
TriviallyRelocatable plus memmove, keeping existing ownership flags. Indirect or
aliased destinations, nontrivial relocation and unrelated moves retain the old
path. This prevents the complete caller transfer from expanding into hundreds
of scalar SSA loads/stores. Cache revisions i4v4/nv1; original value ABI and
private clone signature v1 remain intact. The experiment stays opt-in, including
the existing `@experimental_opt(owner_return_slots)` selection.

## Pinned evidence and rejected first result

Baselinefff5b420; stage5 pin5c20131d; initial candidateed8d9c4c; refined delivery
`70a37916dde69125c976a04369bb4a1a68e7bb346d6cc564a7cc9f1fa61b981d`.
Pins and logs are under `reports/native-aggregate-54/`. The first cohort uses
`projects/performance/native_materialization/target/first` and `target/cli`;
the refined cohort uses `target/delivery` and `target/delivery_cli` through the
recorded delivery.py wrapper. Original runners/oracle/pins are not overwritten.

The first candidate passed2417/2417 tests but failed the performance delivery
criterion: nested owner4k was4.51x slower GC/6.29x slower noGC. Owner16k was only
1.058/1.108x favorable. All observations remain. Actual O2/no-SLP IR exposed the
caller transfer's scalarization. An IR-only same-runtime paired diagnosis changed
only that transfer to memmove, passing fields and balanced corruption controls;
two-block SSA/move ratios13.62/16.28x established a hypothesis, not final results.
The production refinement has its own RED/GREEN regression and new full gates.

Initial native_direct controls have identical linked .text in all eight O2
stock/counted pairs; their varying timings are A/A, not optimizer gains/losses.
Initial debug compiler costs, including native/chain increases, are retained.
No release-built compiler throughput or whole-application speedup is inferred.

## Final measured results

| Microbenchmark | GC old/new | noGC old/new | Favorable blocks |
|---|---:|---:|---:|
| Named mat4 f32 return |49.201x|8.594x|8/8 each|
| Named mat4 f64 return |80.161x|10.925x|8/8 each|
| Owner4KiB nested scalar arrays |2.044x|2.345x|8/8 each|
| Owner16KiB nested scalar arrays |2.072x|2.525x|8/8 each|

These are same-source stock microbenchmarks. Named-return gains remove one TN
allocation per factory invocation (n×rounds→0 in counted preparation). Owner
allocations and noGC releases stay unchanged; the gain comes from temporary/
transfer code. All direct-return old/new O2 stock/counting controls retain
identical linked .text; their timing differences are A/A observations.

Final CLI median wall-time deltas (debug compilers): integer+1.60%, named+5.37%,
direct+0.28%, splat64−6.48%, chain64−3.45%, owner_off+1.57%, owner_on+5.59%.
Block directions are mixed (3–4 of8 favorable); no stable
release compiler throughput result is established. Integer/owner_off LLVM modules
remain identical after explicit CRLF normalization. Absolute old-arm times also
changed substantially between cohorts: do not infer a refinement gain from
cross-cohort timings. All first/final observations, block ratios and raw paths:
[RESULTS](../../projects/performance/native_materialization/RESULTS.md).

Final preparation96builds/384full-field functional runs/96mutation rejections;
384native timing observations and224CLI observations+14warmups. The first cohort
has the same counts, separately preserved. Owner stock timings use sampled
checks, distinct from full-field functional validation.

## Validation

New probe PERF-NATIVE-RETURN-CALL prints1 on the baseline and0 after placement,
with independent value checks. Final full ledger (all three experiment overrides1)
passes: OPEN3/DRIFT0/REGRESSION0/ok211. Existing A41-15, A54-19 and
PERF-OWNER-COPY-INDEX remain open. An attempted indexed-address matrix-layout
probe hit that existing E0803; it was never executed and establishes no new layout
claim or fix. Measurements use mat4 f32/f64 and scalar nested arrays.

Storage tests cover native/inline-aggregate named returns, read-address/global/
managed/borrowed-result/foreign/transitive rejection, separate type instances and
a mixed const generic whose exposed instance cannot inherit approval.

Native tests cover O0/O2 GC/noGC, zero temporary allocation counts, every matrix
entry via independent C expected values, copy independence, broadcast bit patterns
and evaluation counts. Owner tests preserve the original flat-family oracles and
add nested504-element arrays, independent results, repeated calls, overwrite and
later allocation with forced GC. Twelve default-path allocations remain twelve;
noGC releases exactly twelve, GC explicit releases remain zero by policy.

Layout tests assert explicit offsets/sizes/alignments: field1/offset40/4032 bytes,
owner4072/align8; field reorder offset0; @align32 owner4096. Same-generation body
edits and generation changes invalidate nested receipts. Zero/deep/oversized/
managed/native and named-row access cases remain rejected.

First RED fixture corrections are retained in logs: generic constructors require
all scalar lanes; aliases fix f32; an unannotated inner element list inferred an
owning slice; a named fixed row introduced AccessRef and remains unsupported.
Use inline `[[x+1;4];N]`, not a weaker borrow fence. Initial test scratch tags
collided under parallel Cargo tests and were made distinct. No production rule
was relaxed to satisfy those fixtures.

Refined build/check/clippy/fmt/frozen-C/doctests and corpus2310/2310 passed.
Final nextest2418/2418,0skipped,415.062s passed. Status/self-test pass:
1042asserted/74check-only/0pending; banner/index/roadmap agree. All382 frozen
production/test inputs remain unchanged and target/debug/tn.exe matches delivery.
Independent final artifact reconciliation passed (details below).

## Benchmark method

Both pins receive the same TN source and C oracle. Native named/direct cases
comparebaseline→delivery; owner cases comparestage5→delivery, isolating4 from5.
O0/O2, GC/noGC, stock/counting profiles prepare96 builds,384 functional executions
and96 balanced field-corruption rejections per cohort. Counted and stock binaries
are separate; system setup buffers do not count as TN default-path allocations.

Native stock timing uses4097 elements×32 rounds. Inputs and every output matrix
entry/tail are audited after the clock (17×(n+2) fields). Owner timing uses257×16
frames, opaque consume calls and sampled payload/header/edge checks inside the
clock. Owner functional runs audit all504/2040 pad elements plus five payload/
header checks per visit. Timed owner runs must not be described as full-field
audits. Setup/reference outside timing; existing owner allocation/drop stays
inside. Full fields alone do not prove iteration counts, so inspect optimized CFG.

Eight balanced ABBA/BAAB blocks give384 stock native observations,12 comparisons
per cohort. Separate debug-compiler CLI emission uses224 observations plus14
warmups,7 cases, including unchanged LLVM controls. Comparisons retain costs and
negative/control results. C supplies expected values, not a competitive language
ranking. I3, allocator policy, class policy and physical GC frees are unchanged.

## Independent reconciliation

Separate reviewer found no material issue in the bounded certificate, nested
receipt extension or completed-result relocation. Offline artifact verification
passes in `reports/native-aggregate-54/independent_delivery_report.json`;
`independent_delivery_verify.py` retains the initial report separately. It checks
382 production/test source hashes, compiler/harness/wrapper provenance,96 builds,
384 functional runs (34,020,704 field checks),96 mutations,384 stock observations,
all12 native summaries,224 CLI observations/14warmups and all7 CLI summaries.
Medians and block directions are independently recomputed. All8 direct-return
O2 linked .text pairs and unchanged CLI LLVM controls are checked.

After all timings,24 inspection modules were optimized with the production
clang22.1.0 flags `-O2 -ffp-contract=off -fno-slp-vectorize -S -emit-llvm`;
`prepare_optimized.py` records input/output hashes, commands and version. The
reviewer checks24 raw and24 optimized loop CFGs: opaque n/rounds dependencies,
repeated barriers/work and clocks remain. These inspection artifacts do not
replace or modify any measured binary. Artifact review did not independently
execute clang, tests, binaries or timings; producer exits/environment are not
independently attested. Owner timing still audits only sampled fields.

## ENG-6.1 record

```yaml
spec_ref: "Phase15 rev12 frozen (rev11 native calls); Phase30 rev8; Phase31 rev3; Phase33 strict FP"
files_changed:
  - path: "crates/analyses/src/mir_storage/array_copy.rs; mir_storage.rs"
    why: "Exact closed native leaf-call non-exposure certificate and bounded return placement"
  - path: "crates/codegen-llvm/src/types.rs; body.rs"
    why: "Shared broadcasts and completed I4 result bulk transfer using canonical relocation"
  - path: "crates/analyses/src/mir_storage/construction/receipt.rs"
    why: "Two-level scalar array admission with existing outer range proof"
  - path: "crates/driver/src/pipeline.rs; tests/experimental_attrs.rs"
    why: "Cache invalidation i4v4/nv1, retaining mode-specific cache assertions"
  - path: "crates/driver/tests/native_materialization.rs; tests/support/native_materialization_oracle.c; tests/owner_destination_codegen.rs; crates/analysis/tests/owner_construction.rs"
    why: "IR/native/field/FP/count/Drop/layout/receipt regressions, preserving flat oracles"
  - path: "docs/plans/CHANGELOG.md; phase-15-storage-analysis.md; README.md; docs/IMPLEMENTATION_PLAN.md; docs/status/phase-15.md"
    why: "Normative changes first and synchronized implementation evidence"
  - path: "docs/ledger/probes/PERF-NATIVE-RETURN-CALL.tn; probes.tsv; closed.tsv; AGENTS.md"
    why: "Deterministic default-path allocation regression and recorded ledger runs"
invariants_preserved: ["canonical type/effect owners", "exact instance identity", "caller exposure and frame fences", "strict FP/traps/evaluation", "physical layout/ABI", "resource roots/flags/Drop", "opt-in I4", "frozen C backend"]
spec_gaps_found: []
tests_added: ["4 native-call storage tests", "5 native materialization driver tests", "4 owner destination driver tests", "nested layout/receipt test", "PERF-NATIVE-RETURN-CALL probe"]
commands_run:
  - cmd: "cargo build --workspace; cargo check --workspace --all-targets; cargo clippy --workspace --all-targets --all-features -- -D warnings; cargo fmt --all -- --check; cargo build -p codegen-c; cargo test --workspace --doc"
    result: "pass"
    note: "delivery-* exit0; existing host hard-link fallback warnings retained"
  - cmd: "tn-delivery.exe test tests (owner1/bounds1/dynamic1)"
    result: "pass"
    note: "2310/2310"
  - cmd: "python scripts/reverify_gaps.py --tn reports/native-aggregate-54/tn-delivery.exe; python scripts/audit_consolidate.py"
    result: "pass"
    note: "OPEN3/DRIFT0/REGRESSION0/ok211; audit61/755/155/187"
  - cmd: "cargo nextest run --workspace --no-fail-fast --test-threads 8 (TN_TEST_JOBS=8)"
    result: "pass"
    note: "2418/2418,0skipped,415.062s; delivery-nextest.exit0"
  - cmd: "python scripts/check_status.py --self-test; python scripts/check_status.py"
    result: "pass"
    note: "1042asserted/74check-only/0pending; all three status views agree; revision12 checked manually"
  - cmd: "delivery.py prepare/measure target/delivery and target/delivery_cli (--cli); report.py"
    result: "pass"
    note: "96 builds/384 positives/96 mutations,384 stock timings,224 CLI observations+14warmups; raw first cohort preserved"
  - cmd: "python reports/native-aggregate-54/prepare_optimized.py; python reports/native-aggregate-54/independent_delivery_verify.py"
    result: "pass"
    note: "24 post-measurement optimized modules; independent offline source/hash/oracle/count/order/median/control/CFG audit PASS, no independent execution"
metrics_exceeded:
  - rule_id: "ENG-3.4"
    value: "closed leaf validation exceeds80-line review target; existing emit_stmt already exceeds target"
    justification: "One bounded exhaustive non-exposure check; transfer fast path is scoped to an existing proof rather than a new pass"
open_risks: ["closed leaf family excludes transitive/native-address cases", "broader aggregate/native-memory conversions remain excluded", "debug CLI costs are not release compiler throughput", "artifact review is not independent execution"]
```
