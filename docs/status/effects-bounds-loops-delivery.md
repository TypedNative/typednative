# General effects → bounds → helper loops

Implementation in the existing isolated worktree; no commit or merge. The user
requested general compiler optimizations in order 2 → 1 → 3. Phase34 revision12
was recorded in CHANGELOG before implementation. Phase23 revision8 canonical
effects were reused without adding a competing effect producer.

## Scope

1. Bounds consumers preserve an already successful read across closed read-only
   numeric/view calls, including transitive calls and internal scalar storage
   reads. Every instance must pass the canonical effect summary and the structural
   fence. Writes, moves, retention, opaque/unlocalized work and cancellation remain
   barriers. A storage read does not imply LLVM purity or noalias.
2. A checked ordinary sequence store can consume a prior identical base/index
   read fact. Every payload store then invalidates all facts. The first read and
   a read after the store remain checked. No check hoisting or post-store proof
   is introduced; a raw payload may overlap its own header.
3. Static and experimental guarded dynamic memory loops admit exact closed
   nontrapping float-value helpers. Bodies are bounded to32 locals,4 blocks,
   64 statements and8 helper levels, with read float inputs, float output,
   local Use/Add/Sub/Mul and previously admitted direct helpers. Branches,
   cycles, memory/resources, foreign/indirect calls, integer traps and recursion
   reject. Both definition orders are tested. Original origin/index/range and
   independence proofs, dynamic length/overflow/payload/header guards and scalar
   fallback are retained. LLVM chooses inlining; no new fast-math permission.

`--emit-loops` uses the same full-MIR helper context as production gating. The
existing caller-proven0/1 checked scalar routing also admits these certified
helpers. Cache revisions are bcev2/dlv4. Public ABI, allocation/runtime policy,
source attributes and the frozen C backend implementation are unchanged.

Bounds reuse remains `TN_EXPERIMENTAL_BOUNDS_CHECKS=1`; guarded dynamic copies
remain explicitly selected/overridden under their existing experimental policy.
The narrow static family extends the ordinary typed vectorization gate.

## Correctness prerequisite

Review found ordinary sequence IndexSet extended narrow indices with a sign,
where reads used the canonical signed/unsigned conversion. On the old compiler,
u8 index200 in a256-element sequence read successfully, then the store checked
−56 and trapped. Removing that store check without fixing addressing would have
allowed an out-of-bounds write. Both checking and addressing now use the existing
`index_as_i64` helper. No unrelated legacy index lowering was refactored.

New deterministic ledger probe OPT-INDEXSET-UINT reproduces the old E0703 with
bounds reuse disabled and prints1 on the candidate. Native audits cover all256
elements for u8/u16/u32, O0/O2, GC/noGC and bounds0/1 (24 cases). Value200 crosses
the sign bit only for u8; u16/u32 widening also has explicit zero-extension IR
assertions. Header-overlapping stores have8 native trap/partial-state audits.

## Validation record

Pinned compiler:
`reports/effects-bounds-loops/tn-candidate.exe`, SHA256
`fff5b42099e32de9848113021703169aa03bef01cc6d4fc0aac756627ca0ce3d`.
The previous33a61363 delivery is the immutable baseline.

All logs below are in `reports/effects-bounds-loops/`. Initial RED/fixture failures
are retained. The first dynamic RED fixture incorrectly mixed fixed/dynamic array
forms and was corrected; the static RED was valid. The first u32 assertion wrongly
forbade a valid sign-extension for printing an i32 result; it now requires the two
unsigned index conversions. These corrections did not relax a production safety
contract. Existing revision-specific cache tests were updated to bcev2/dlv4.

The new13-test driver binary covers effects, store barriers, unsigned conversion,
effect/trap/recursion/memory rejection, helper depth/order, actual optimized vector
arithmetic and header aliasing. Mixed strict/fast helper/caller tests cover both
f32/f64, counts0/1/2 and24 O0/O2 GC/noGC native builds; original per-function flags
are asserted in unoptimized LLVM. Native benchmark preparation passed64 builds,
272 full-field functional cases and64 deliberate mutation rejections.

Full ledger with bounds1/dynamic1: `ledger.exit=0`,
`OPEN=3 DRIFT=0 REGRESSION=0 ok=210`. Existing open probes remain A41-15,
A54-19 and PERF-OWNER-COPY-INDEX. Audit:61 phases/755 gaps/155 high/187 RC mappings.
Workspace build/frozen-C/doctests passed. Final all-targets check, all-feature
clippy and fmt passed again after the test-only changes. Experimental corpus
2310/2310 passed. Final full nextest: **2404/2404,0 skipped,318.245s**, actual
`delivery-nextest.exit=0`.

First full nextest was2403/2404 in318.432s. Its sole failure was the old
unconditional Skip assertion for the now-admitted float-only helper. That exact
source and its full native field audit remain as a positive; a separate
global-reading helper retains the negative call case. No production code changed
for this test update. The entire affected binary passed4/4 in44.60s before the
successful full replay. The380-file source snapshot records that test-only delta;
the rebuilt driver remains byte-identical to the pinned candidate.
Final status checker and its self-test pass:1042 asserted/74 documented check-only/
0 pending; banners, index and roadmap agree. Revision12 was also checked manually.

## Measurement

Harness: `projects/performance/general_call_optimizations/`. Both pins build the
same generated TN sources and independent C oracle with the same flags. Workloads
are read/modify/store, repeated reads across view helpers, fixed independent arrays
through float helpers, and guarded dynamic helpers. Widths f32/f64, GC/noGC and
O0/O2 are functionally audited. Values are nonuniform; every field and tail is
checked. Reference work, setup and audit stay outside timed regions. Deliberate
balanced corruptions must fail, rather than merely preserving a checksum.

O2 timing uses eight balanced ABBA/BAAB blocks. Dynamic cases include0/1/17/4097
elements and forward overlap. Static opaque initialization prevents constant
folding; optimized LLVM must contain live vector fmul/fadd. No ECS throughput or
C/Rust competitive result is inferred from this before/after compiler study.

Final **1024 checked native observations**,32 comparisons; **192 CLI observations
and12 warmups**,6 comparisons. Separate independent artifact verification reports
PASS with no pending/error entries, recomputing hashes, matrices, fields, negative
controls, balanced block order and medians. It is artifact verification, not a
separate execution of the compiler or binaries.

| Large helper family,4097 elements | f32 GC | f32 noGC | f64 GC | f64 noGC |
|---|---:|---:|---:|---:|
| Static old/new time ratio | 3.648x | 2.414x | 1.563x | 1.711x |
| Guarded dynamic old/new time ratio | 4.028x | 4.017x | 2.065x | 1.775x |

Every large helper comparison favors the candidate in8/8 blocks. Dynamic17-element
cases have ratios0.702–0.732, approximately37–43% more time. Forward-overlap fallback
has ratios0.827–0.861, approximately16–21% more time. Empty/singleton results are
mixed. These costs remain visible; dynamic is not promoted to default.

All **eight O2 rw/views pairs have byte-identical linked `.text`**. Their timing
differences are A/A variation, so eliminating raw guards establishes no runtime
gain or regression here. Bounds reuse stays default off. The canonical effects
and unsigned correctness fix remain available independently of that experiment.

CLI emission costs range from−1.42% to+4.68% in this debug-compiler cohort;
static+4.68% and chain64+4.38% are retained (respectively2/8 and1/8 favorable
blocks). Unchanged LLVM controls also vary. There is no release-compiler throughput
claim. The narrow default static permission is retained because its bounded proof
cost accompanies demonstrated native gains; this does not justify expanding the
family or treating all scalar helper calls as pure. Sharing demand-driven helper
contexts is a possible later compile-cost investigation, not implemented here.

Detailed all32 rows, block ranges and CLI costs:
[RESULTS.md](../../projects/performance/general_call_optimizations/RESULTS.md).
The static optimized CFG independently retains vector arithmetic inside the timed
round loop; scalar tail work can be legally hoisted. Final fields alone do not
prove repetition counts. Whole-PE packed-opcode counts were rejected as an oracle
because runtime/support code also uses packed arithmetic. No exclusive native
disassembly attribution or universal speedup is claimed.

## Engineering record

```yaml
spec_ref: "Phase34 rev12 frozen; Phase23 rev8 frozen"
files_changed:
  - path: "crates/analyses/src/alias.rs, mir_bounds.rs"
    why: "Consume canonical read-only effects and prior read proofs; stores invalidate facts"
  - path: "crates/analyses/src/mir_loop_helpers.rs, mir_loop_memory.rs, mir_loops.rs, mir_loop_dynamic.rs, mir_loop_calls.rs"
    why: "Bounded exact nontrapping float-call certificates consumed by existing memory proofs"
  - path: "crates/codegen-llvm/src/body.rs"
    why: "Canonical index widening and statement-scoped proven ordinary store checks"
  - path: "crates/driver/src/pipeline.rs"
    why: "Shared helper-aware remarks and cache revision invalidation"
  - path: "crates/driver/tests/general_optimizations.rs; bounds_effects.rs; dynamic_loops.rs; experimental_attrs.rs; mir_memory_families.rs"
    why: "Positive/adversarial/native regressions; retain cache oracles with new revisions"
  - path: "docs/plans/CHANGELOG.md; phase-34-autovec-advanced-simd.md; README.md; docs/IMPLEMENTATION_PLAN.md"
    why: "Normative rev12 before implementation and synchronized status"
  - path: "docs/ledger/probes/OPT-INDEXSET-UINT.tn; probes.tsv; closed.tsv; AGENTS.md"
    why: "Deterministic reproduction and recorded ledger result"
invariants_preserved: ["first traps and partial state", "post-store invalidation", "strict FP order", "origin/range/dependence gates", "guarded scalar fallback", "public ABI/runtime", "frozen C implementation"]
spec_gaps_found: []
tests_added: ["13 general_optimizations tests", "OPT-INDEXSET-UINT ledger probe", "independent full-field native oracle with mutation controls"]
commands_run:
  - cmd: "cargo build --workspace; cargo check --workspace --all-targets; cargo clippy --workspace --all-targets --all-features -- -D warnings; cargo fmt --all -- --check; cargo build -p codegen-c; cargo test --workspace --doc"
    result: "pass"
    note: "final-*.exit=0; replay-check/clippy/fmt.exit=0 after last test-only change; host incremental-cache hard-link fallback warnings retained"
  - cmd: "cargo nextest run --workspace --no-fail-fast --test-threads 8 (TN_TEST_JOBS=8)"
    result: "pass"
    note: "2404/2404,0skipped,318.245s; initial obsolete helper-Skip assertion failure retained and resolved by positive+negative split with full native oracles"
  - cmd: "tn-candidate.exe test tests (bounds1/dynamic1)"
    result: "pass"
    note: "2310 passed,0 failed"
  - cmd: "python scripts/reverify_gaps.py --tn reports/effects-bounds-loops/tn-candidate.exe; python scripts/audit_consolidate.py"
    result: "pass"
    note: "OPEN3/DRIFT0/REGRESSION0/ok210; audit61/755/155/187"
  - cmd: "general_call_optimizations/run.py prepare/measure; cli.py prepare/measure; independent_verify.py"
    result: "pass"
    note: "64builds/272functional/64mutations;1024native+192CLI+12warmups; independent recorded-artifact verification PASS"
  - cmd: "python scripts/check_status.py --self-test; python scripts/check_status.py"
    result: "pass"
    note: "1042 asserted/74 documented check-only/0pending; revisions checked manually"
metrics_exceeded:
  - rule_id: "ENG-3.4"
    value: "new helper analyze about130 lines versus80-line review target"
    justification: "One cohesive bounded certificate fixed point; reviewed exact types, depth, exclusion paths and consumers rather than artificial splitting"
open_risks: ["readonly closure fixpoint has no general SCC acceleration", "LLVM may decline helper inlining/vectorization", "dynamic short/overlap losses retain default-off policy", "debug compiler emission costs up to4.68% retained; no release-built compiler measurement", "artifact review is not a separately executed performance cohort"]
```
