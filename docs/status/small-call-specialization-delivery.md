# Bounded small-call specialization

2026-11-28; user item6, existing worktree on161240dc. No new commit/merge.

## Scope and decision

Tiny calls already inline with the LLVM O2 cost model. Three initial IR-only
probes show their old external residual definitions remain; private linkage can
remove those definitions. A larger repeated-call loop instead outlined under
internal linkage, so that family was not adopted. No runtime gain is assumed.

Phase29rev9 §5.6a permits only ordinary scalar leaf helpers used at exactly one
static direct call site. This is single-use in the module, not once at runtime.
The compiler produces no specialization clone and forces no inline attribute;
LLVM can propagate known arguments, simplify, inline or retain the helper using
its own cost model. Original body, signature, symbol spelling, alignment, strict
FP, integer traps, storage/access and Drop semantics are unchanged.

The final immutable MIR and emitted LLVM module are inspected together. Exact
definition/name/return/argument types must match. Module inspection requires one
definition, one direct call and zero other symbol occurrences. Prefix matches,
arguments to other calls, indirect calls, globals, aliases, metadata and generated
tables/glue cannot establish that proof. Any quoted LLVM symbol reference rejects
the whole module, including escaped identifiers. This intentionally avoids a
second LLVM name decoder. No proof survives mutation or leaves this emission.

Bounds:32locals,4acyclic blocks,16substantive assignments per helper, at most64
candidates (1024assignments), module at most2MiB, deterministic MIR order. Only
numeric/bool local scalar Use/Binary/Unary and bookkeeping are admitted. Ordinary
Fn definitions only: exclude methods, entry, synthetic/stdlib, closure/env,
foreign/public, borrowed return, write binding, explicit storage and calls/memory/
cleanup. Rejected, O0, readable-debug and shared paths retain original linkage.
`build -O2 -g` is readable-debug and skips; `check -O2 -g --emit-llvm` does not
request readable executable symbols and may qualify. Phase49/53 exports remain
unchanged. Cache suffixsc1 prevents reuse of previous generated artifacts.

This is a bounded LLVM increment in otherwise deferred Phase29, not a new MIR
inliner, alias producer, whole-program visibility policy or completed MLIR phase.

## Verification checkpoint

Baseline immutable70a37916 from161240dc: full ledger OPEN3/DRIFT0/REGRESSION0/ok211.
Candidate `97bdcae161fdbe46d82ba7032e695d1ca81312cf36ee7f0f77d15c159235e1d7`;
384 production/test inputs frozen in reports/call-specialization/source-candidate.json.

Initial RED: two driver tests failed on the expected dso_local definitions. A
fixture expected bool i8 rather than the canonical i1 and was corrected. First
compile used unstable Rc<str>.as_str and was corrected to as_ref. Initial review
identified quoted symbol coverage: a new unit test failed before conservative
quoted-module rejection; GREEN then passed.

Seven driver tests pass: positive/aligned and exact generic instances, repeated/
unused/oversized/cyclic/transitive/foreign negatives, O0/shared/debug paths,
64helper/2MiB caps, and8 native O0/O2 GC/noGC positive/trapping executions with
independent literal outputs and trap/exit/stderr agreement. Unit symbol audit
covers prefixes, tables, pointer arguments, aliases, metadata and quoted escapes.
Workspace build/check/clippy/fmt/frozen-C/doctests pass at this checkpoint.
Full nextest2426/2426,0skipped,693.826s; experimental corpus2310/2310 and
ledgerOPEN3/DRIFT0/REGRESSION0/ok211 pass. Final check/clippy/fmt cover the added
cap test. Status/self-test1042asserted/74check-only/0pending agree; audit61phases /
755gaps /155high /187mapped. A fresh independent static review found no material
issue; independent artifact reconciliation passed (details below).

## Measured outcome and adoption

Adopt this bounded rule for code-size reduction. The O2 helper calls already
inline in these cases; the measured saving is removal of residual definitions,
not fewer hot-loop operations. Preserve all wider exclusions and LLVM's cost
model. No consistent native execution-throughput gain is established.

| Family | Residual helpers old→new | .text virtual saving (GC/noGC) |
|---|---:|---:|
| Single f32 affine helper |1→0|32 /32 bytes|
| Sixteen f64 leaves |16→0|512 /512 bytes|
| Eight u64 bitwise leaves |8→0|128 /128 bytes|

These savings are about0.02–0.32% of the complete linked .text including runtime.
PE raw-section padding is separate: some32/128-byte virtual reductions cross a
512-byte file-alignment boundary, others do not. Repeated-call/no-helper controls
retain exactly identical .text in all four O2 GC/noGC pairs. Do not attribute their
timing movements to the optimization or equate virtual saving with disk size.

Successful preparation:40stock binaries,160full-field functional executions,
40balanced corruption rejections,22,640field comparisons,20optimized modules.
Original preparation failed only in the harness lookup of quoted O0 readable
names; it remains under target/first and bench-prepare.log. Its parser-only fix
preceded final native/CLI manifests; no compiler workaround or test weakening.

The initial320native observations used4097elements×32rounds; clocks as short as
33–55microseconds gave large changes even in identical-code controls. Preserve
all initial observations, including apparent f32 noGC loss and A/A losses. A
separate long.py wrapper changes only opaque runtime rounds to4096, reuses the
same binaries, and binds its own plus origin-manifest hashes. Its320observations
have5–83ms median durations and mixed block directions. Long ratios: f32GC1.062
(5/8blocks),f32noGC1.003(3/8),f64GC1.001(3/8),f64noGC1.005(6/8),u64GC1.005(3/8),
u64noGC1.011(4/8); A/A controls1.006–1.031(4–5/8). These do not establish a
consistent execution gain or isolate a material optimization-specific loss.
All timed executions audit8,198input/output/tail fields after timing and exact
round-barrier counts; final fields alone do not prove each repeated overwrite.

Separate debug compiler CLI emission:160samples plus10warmups,5cases,8balanced
blocks each. Median costs: f32−1.54%,f64+2.21%,u64−2.47%,repeated-control+2.20%,
nohelper-control−0.30%; directions mixed. Retain costs, including the f64 loss;
no release compiler throughput claim. Unchanged CLI controls have identical LLVM
after explicit CRLF normalization. No ECS or competitive C/Rust speedup claim.

[Full tables, method and replay](../../projects/performance/small_calls/RESULTS.md).
Runners/oracle are frozen; report.py recomputes data without running a compiler
or binary. Compiled input/output setup buffers belong to C/system allocation,
not measured TN allocation counters; stock and metadata studies do not establish
a new allocation-count or GC-policy result.


## Independent final reconciliation

`reports/call-specialization/independent_verify.py` exited0 and its report.json
has statusPASS, errors[] and pending[]. A separate reviewer reconciled384source
hashes, frozen compiler/harness/manifest provenance,40binaries,160functional
positives,40mutations,20optimized CFGs,640native timing observations (short and
long kept separate),160CLI observations plus10warmups, balanced orders, all
medians/block ratios, helper retention and PE controls. The author-side
report.py pass is separate from this independent audit.

Saved optimized LLVM retains both opaque bounds, repeated work and barriers
between clocks; it is not disassembly of the linked executable. Neither reviewer
independently ran clang, tests, executables or timings. Producer exit markers,
wall-clock isolation and durations cannot be independently authenticated by
artifact inspection. Final-field audits alone do not prove every overwrite
round. These limits are retained in the independent report and results.

## ENG-6.1 record

```yaml
spec_ref: "Phase29rev9 frozen §5.6a; Phase08 debug/attributes; Phase49/53 ABI; Phase33 strict FP"
files_changed:
  - path: "crates/codegen-llvm/src/small_calls.rs; lib.rs; runtime.rs; body.rs"
    why: "Bounded final-module linkage decision and reuse canonical CFG cycle check"
  - path: "crates/driver/src/pipeline.rs"
    why: "sc1 generated-artifact cache invalidation"
  - path: "crates/driver/tests/small_calls.rs"
    why: "IR/admission/debug/cost/generic and native trap/result regressions"
  - path: "docs/plans/CHANGELOG.md; phase-29-tooling-optimization-mlir.md; README.md; docs/IMPLEMENTATION_PLAN.md; docs/status/phase-29.md; AGENTS.md"
    why: "CHANGELOG first, frozen contract/revision and synchronized status/evidence"
invariants_preserved: ["exact concrete instance", "original body/signature/symbol", "external/public ABI", "FP and trap semantics", "access/storage/Drop", "LLVM cost model", "frozen C backend"]
spec_gaps_found: []
tests_added: ["seven small-call driver tests", "complete-symbol audit unit regression"]
commands_run:
  - cmd: "cargo test -p driver --test small_calls; cargo test -p codegen-llvm small_calls"
    result: "pass"
    note: "seven driver tests and unit; RED/coverage corrections retained"
  - cmd: "cargo build --workspace; cargo check --workspace --all-targets; cargo clippy --workspace --all-targets --all-features -- -D warnings; cargo fmt --all -- --check; cargo build -p codegen-c; cargo test --workspace --doc"
    result: "pass"
    note: "matching candidate; existing incremental hard-link fallback warnings retained"
  - cmd: "cargo nextest run --workspace --no-fail-fast --test-threads 8 (TN_TEST_JOBS=8)"
    result: "pass"
    note: "2426/2426,0skipped,693.826s; nextest.exit0"
  - cmd: "tn-candidate.exe test tests (owner1/bounds1/dynamic1); python scripts/reverify_gaps.py --tn reports/call-specialization/tn-candidate.exe"
    result: "pass"
    note: "2310/2310; OPEN3/DRIFT0/REGRESSION0/ok211"
  - cmd: "python scripts/check_status.py --self-test; python scripts/check_status.py; python scripts/audit_consolidate.py"
    result: "pass"
    note: "1042asserted/74check-only/0pending; phase29rev9 manually synchronized; audit61/755/155/187"
  - cmd: "small_calls/run.py prepare/measure target/prepared; cli.py prepare/measure target/cli; long.py; report.py"
    result: "pass"
    note: "40bins/160positives/40mutations,640native samples (two cohorts),160CLI+10warmups; unchanged frozen binaries"
  - cmd: "python reports/call-specialization/independent_verify.py"
    result: "pass"
    note: "exit0; report.json PASS/errors[]/pending[]; source384/40bins/160positives/40mutations/20CFG/640native/160CLI+10warmups reconciled offline"
metrics_exceeded:
  - rule_id: "ENG-3.4"
    value: "apply exceeds80-line review target"
    justification: "One bounded exact final-module linkage operation; no new IR pass framework"
open_risks: ["runtime throughput gain not assumed", "debug CLI costs are not release compiler throughput", "offline artifact review is not independent execution"]
```

## Commit checkpoint (2026-11-28)

Fresh verification before the user-requested local commits: full nextest2428/2428,
0skipped,363.091s; full ledger OPEN3/DRIFT0/REGRESSION0/ok211; workspace
check/Clippy/fmt, frozen-C build, doctests and status/self-test pass. The two
additional tests are the new manual fixture/fence checks. Offline benchmark
reconciliation passes without collecting new timing samples. Prior384frozen
compiler inputs are unchanged. Logs use reports/premerge-*. Main integration
remains a separate reviewed task; no merge or push is implied by this checkpoint.
