# Scoped owner integration

2026-11-26, `codex/borrow-safety-no-gc`, base `be60071d`.

The selected change preserves returned owners through scope cleanup and removes
bounded frame-local backing allocations from native Copy values and fresh
Array/POD owner returns. Three local commit groups separate the safety fix,
Phase15rev7/rev8 placement, and reproducible studies. Pending auto-vectorization,
SIMD checks, interface coercion and local-allocator work remain outside this
selection. The historical delivery reports describe their own compiler snapshots;
the source, tests and measurements below are the scoped integration evidence.

## Selection and provenance

The reviewed code/test source is Git tree `43b57c05b51af23e8fc3502e7a7e2eaf52361bd8` (4414 files), extracted
byte-for-byte with `git -c core.autocrlf=false archive` to `reports/i`.
`reports/owner-integration/short-source-check.json` records every input hash.
Only documentation/reporting changes follow the gates. The selected Git index,
trees, initial failures, logs and immutable binaries remain under
`reports/owner-integration/`; generated binaries/caches are excluded from commits.

Both benchmark arms contain the corrected return Drop flags. The ablation
baseline changes only `mir_storage.rs`: force `owner_return_body` false and
remove the native Vector/Simd/Matrix/Mask branches from the bounded Copy family.
The compiled baseline source is retained as `baseline-selected-storage.rs`;
`build_short_selection.py` records construction/restoration of the isolated
source. The candidate uses the reviewed source unchanged. No stale HEAD-based
Drop negative control is used: the historical variant builder pins `be60071d`
and checks its Drop-source hash explicitly.

| Compiler | SHA256 |
|---|---|
| Baseline, Drop fixed / placement disabled | `bcbe8f8cc3f45e88ce66363c0fa31e6ea410335246b96d3038c6eb1b63f834d6` |
| Candidate | `97fb01593033d28de3100ec1e35c09311336c26595e72ea8d9b07a3d0a692060` |

Toolchain/host metadata is in `environment.json`. Both programs use LLVM generic
O2, GC and no-GC, the same default allocator and shared C helper compiled at O2.
These are paired local comparisons, not new C/Rust language rankings.

## Measured result

Fresh evidence: `reports/owner-integration/bench-selected/`. Build/verification
passes **104 positive executions and 8 deliberately corrupted-field controls**.
**384 stock samples** cover12 groups, eight alternating ABBA/BAAB blocks/group,
16 observations/arm/group. Full-value validation and allocation/release counters
run separately; stock IR has no allocation-counter calls. The cached clock times
complete lifecycle batches. The independent-owner prelude is verification-only.
All compiler/helper/generated-source/executable hashes and every reported median
and block ratio were recomputed after timing. The preflight found no active
compiler/test processes among the checked names; no builds/tests from this task
ran during timing. This is not a claim of continuously monitored system-wide idle.

Ratio is baseline/candidate; values above1 favor the candidate. Block ranges are
descriptive observed ratios, not confidence intervals.

| Mode | Case | Elements | Baseline ns/frame | Candidate ns/frame | Ratio | Block range | Favorable blocks |
|---|---|---:|---:|---:|---:|---:|---:|
| gc | Owner factory | 1 | 495.37 | 253.98 | 1.950 | 1.810–2.111 | 8/8 |
| gc | Owner factory | 17 | 642.51 | 415.03 | 1.548 | 1.428–1.632 | 8/8 |
| gc | Owner factory | 4096 | 49906.64 | 50879.30 | 0.981 | 0.894–1.078 | 3/8 |
| gc | Fresh fill control | 17 | 434.03 | 415.66 | 1.044 | 0.899–1.091 | 5/8 |
| gc | Reuse control | 17 | 44.11 | 41.94 | 1.052 | 0.851–1.227 | 4/8 |
| gc | Tiny native vec4 factory | n/a | 261.27 | 4.11 | 63.510 | 53.132–67.072 | 8/8 |
| no_gc | Owner factory | 1 | 79.91 | 46.40 | 1.722 | 1.577–1.846 | 8/8 |
| no_gc | Owner factory | 17 | 131.31 | 92.93 | 1.413 | 1.203–1.737 | 8/8 |
| no_gc | Owner factory | 4096 | 11975.60 | 10977.87 | 1.091 | 0.899–1.126 | 6/8 |
| no_gc | Fresh fill control | 17 | 84.62 | 84.02 | 1.007 | 0.844–1.215 | 5/8 |
| no_gc | Reuse control | 17 | 39.92 | 38.47 | 1.038 | 0.828–1.137 | 5/8 |
| no_gc | Tiny native vec4 factory | n/a | 36.90 | 3.69 | 9.990 | 9.189–10.566 | 8/8 |

Small owner factories favor the candidate in all eight blocks in both modes.
The4096-element factories and fresh-fill/reuse controls have mixed block signs:
there is no stable large-buffer or control gain claim. The GC4096 median is
about1.9% slower and is retained. The native vec4 control deliberately isolates
a tiny opaque-call factory whose allocation disappears; its63.5x/9.99x ratios
are not a prediction for numerical kernels, SIMD throughput or an ECS.

Separate counters confirm one fewer allocation per owner factory (2 to1 per
frame here), native tiny-factory1 to0, and unchanged control budgets. No-GC
release counts balance the expected allocation budgets; GC free_count stays0
by contract and is not used as a leak measure. Payload allocator policy is
unchanged. No component pool is justified by the earlier ECS churn study; its
public/raw-pointer factories remain outside the bounded owner proof.

The earlier selected-code round remains in `bench/` with384 samples, including
no-GC fresh-fill/reuse ratios0.963/0.968 and mixed block ranges. It was repeated
because canonical source extraction and final compiler pins changed, not to
remove losses. The earlier historical unfavorable clock/layout/prelude studies
also remain linked from `owner_isolation/RESULTS.md`.

Manifest SHA256: `1b1a34c55302a3186db7651cee40c6e0359e940fe19c8a5fba7960aeb14304ba`.
Stock samples SHA256: `5ca43b7f8e5911507440de4785b64966d35ae1741f6a47043e5b1c0d1fe8e847`.

## Validation and preparation failures

Final gates on the exact selected code/test input:

- Workspace build, check/all-targets, clippy/all-targets/all-features with
  `-D warnings`, fmt check and frozen C build: exit0.
- Full nextest: **2283/2283**,0 skipped,439.951s; workspace doctests pass.
- Direct candidate `test tests`: **2297 passed,0 failed**.
- Targeted native Drop/native Copy/owner tests pass at O0/O2, GC/no-GC, including
  exactly-once cleanup, bounds/fences, budgets and forced-GC rooting.
- Gap re-verification: exit0, **OPEN2 (A41-15,A54-19), DRIFT0, REGRESSION0, ok206**.
  Audit exit0:61 phases,753 gaps,153 high,185 RC mappings.
- Status/self-test exit0:1036 asserted,74 documented check-only,0 pending;
  banners/index/roadmap agree. Seventeen selected Python scripts compile;
  oracle/parser/balance self-test and selected whitespace checks pass.
- Independent read-only review found no remaining actionable code/integration
  issue. It did not execute builds or timings itself.

Initial preparation lost a diff-hunk newline, and the private baseline writer
introduced CRCRLF; both were corrected before the final source was frozen.
Expected owner-fixture output is normalized for CRLF without weakening its
value/count assertions. Initial full nextest2279/2283 failed on host junction
setup, ABI sidecar literal conversion and an overlong executable path. The
canonical long-path rerun was2282/2283: only the265-character codegen path failed.
That harness uses CARGO_MANIFEST_DIR/target and ignores TN_TEST_SCRATCH. Extracting
the identical source to reports/i yields242 characters for that case. The final
full run passes with unchanged assertions and host junctions. These failures and
logs are retained; no failed run is represented as a clean gate.

## Reproduction and scope

Use the immutable compiler paths with the commands in
[owner_isolation/README.md](../../projects/performance/owner_isolation/README.md).
`--stage build` prepares checked stock/counter binaries in a new output directory;
run `--stage measure` only after other builds/tests finish. Existing outputs are
not overwritten. Source/body/address/capture/unknown-call/managed fences and the
64KiB bound stay active. Owners are never treated as Copy. Existing payload
allocation, Drop obligations, safepoint roots and public ABI are preserved.

The next investigation is measured remaining return copies or another frequent
small-owner family with its own proof. True caller-destination construction is
I4 stage2 and needs that evidence. I3 still needs an exclusivity/alias proof;
no collecting-runtime free path or external-owned registry is introduced.

```yaml
spec_ref: "Phase15 rev8 frozen (including rev7); Phase16 rev15 existing Drop contract"
files_changed:
  - path: "crates/analyses/src/mir_drops.rs"
    why: "Preserve return transfer before final returned-local scope cleanup."
  - path: "crates/analyses/src/mir_storage.rs; mir_storage/owner_return.rs"
    why: "Bounded native Copy and proven Array/POD owner-record placement."
  - path: "crates/analysis/src/semantic.rs; crates/driver/src/pipeline.rs"
    why: "Use source-aware storage consistently; retain conservative legacy queries."
  - path: "crates/driver/tests; tests/storage"
    why: "Native values, allocation budgets, exposure fences, rooting and Drop regressions."
  - path: "docs/plans; docs/status; docs/ledger; projects/performance"
    why: "Normative synchronization, safety evidence and reproducible studies."
invariants_preserved: [ownership transfer, exactly-once Drop, payload allocator provenance, GC rooting, public ABI, 64KiB bound]
spec_gaps_found: []
tests_added: [MIR return-scope regression, native_copy_returns, owner_value_returns, return_scope_drop, full-field negative controls]
commands_run:
  - cmd: "cargo build --workspace; cargo check --workspace --all-targets; cargo clippy --workspace --all-targets --all-features -- -D warnings; cargo fmt --all -- --check; cargo build -p codegen-c"
    result: pass
    note: "Each command exit0 on selected source; LLVM development gate."
  - cmd: "cargo nextest run --workspace --no-fail-fast; cargo test --workspace --doc"
    result: pass
    note: "2283/2283 plus doctests; initial environment/preparation failures retained separately."
  - cmd: "candidate-selected.exe test tests"
    result: pass
    note: "2297 passed,0 failed."
  - cmd: "reverify_gaps.py; audit_consolidate.py; check_status.py --self-test; check_status.py"
    result: pass
    note: "OPEN2,DRIFT0,REGRESSION0,ok206; synchronized status."
  - cmd: "integration_bench.py --stage build; integration_bench.py --stage measure"
    result: pass
    note: "104 positive,8 negative,384 stock samples; hashes/oracles/budgets checked."
metrics_exceeded:
  - rule_id: ENG-3.1
    value: "Manual review: explicit type/call whitelists have more than10 decision alternatives."
    justification: "Keep the fail-closed proof surface visible rather than hide variants behind dispatch."
  - rule_id: ENG-3.3
    value: "Acyclic proof traversal and fixed benchmark build matrix reach five nested control levels."
    justification: "Cohesive bounded traversal/protocol, independently reviewed; no general framework added."
  - rule_id: ENG-3.5
    value: "Historical measurement execute helper has8 explicit parameters."
    justification: "Inputs and timing controls remain visible; its delivery records the same exception."
open_risks:
  - "Large-buffer/control measurements vary by block; old losses remain evidence."
  - "Tiny native-factory ratios do not predict application/SIMD throughput."
  - "I3 alias proof and I4 caller-destination construction remain separate research."
  - "Existing A41-15 and A54-19 remain open; public/raw-pointer ECS factories excluded."
```
