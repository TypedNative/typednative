# Native materialization then aggregate destinations implementation plan

> For agentic workers: execute inline with superpowers:executing-plans; final independent code/artifact review. Local commit subsequently authorized by the user after delivery.

**Goal:** implement the user's general compiler optimization order5→4, with
same-source native evidence, retaining unsupported cases and measured costs.

**Architecture:** reuse canonical storage/type/layout facts and existing private
owner-slot receipts. No global SSA rewrite or competing ownership/effect model.
LLVM-only development; preserve ABI, strict arithmetic, layout, lifetimes and Drop.

**Spec:** Phase15 §5.1b/5.1d; Phase30 rev8; Phase31 rev3; Phase33 strict FP;
docs/design/native-vector-matrix-simd.md and address-pinning-relocation.md.

## Approach and constraints

Simple matrix×vector and vector helper chains already lose their intermediate
loads/stores under O2. Broad SSA machinery would duplicate LLVM work. A named
matrix/fixed-array return after a vector-argument call instead retains a heap
allocation, even under O2 (`reports/native-aggregate-54/named-opt.ll`). Address
exposure prevents blindly allowing every pointer-free argument call: existing
`addr(read vec)` negative must remain excluded.

Use a bounded exact internal leaf-call certificate for native arguments. Callers
retain every existing exposure/capture/pin/managed/frame-size fence. Callee inputs,
locals and result are numeric scalars/native values; no borrowed result, write
formal, closure, storage, raw/global/indirect/foreign/recursive call. Permit only
closed local numeric/native operations; keep evaluation and traps in place. This
is a derived non-exposure certificate, not LLVM purity or an alias-effect producer.

Also canonicalize broadcasts with one lane insertion plus a zero-mask shuffle,
sharing the existing splat helper with constructors; one lane stays one insertion.
No padding lane, additional scalar evaluation, FP flags or public layout changes.

For4, extend only an existing final-MIR receipt/layout family after a separate
admission review. Prefer nested POD source construction into disjoint result
ranges over new owner lifetime/Drop/return control-flow families. Record the exact
chosen extension and a normative update before implementing it. I3 remains out.

## Review focus

- Native callee taking/retaining addresses: reject; by-value ABI alone is not proof.
- Generic instance identity, shadowed names and methods: exact MIR identity/types.
- Partial output, later allocation, overwritten owners: preserve roots and Drop.
- Mask, vec3 and row-major storage: no logical/physical layout conflation.
- Strict FP/NaN/signed-zero/trapping integer lanes: no new arithmetic permissions.

## Tasks

- [x] Build immutable baseline, full ledger, record AGENTS (OPEN3/DRIFT0/REGRESSION0/ok210).
- [x] Inspect optimized simple matrix/vector chains; reproduce named result heap allocations.
- [x] CHANGELOG first, Phase15 rev11 §5.1b exact native leaf-call contract, synchronized status.
- [x] RED storage/native allocation and broadcast-shape tests; add deterministic probe for named native return churn.
- [x] Minimal leaf certificate in mir_storage/array_copy.rs and demand-driven orchestration in mir_storage.rs; no unrelated passes.
- [x] Canonical broadcast in codegen-llvm/types.rs and body.rs; cache version invalidation.
- [x] GREEN positive and negative storage/LLVM/native tests O0/O2 GC/noGC, exact fields, counts and side effects.
- [x] Stage4 receipt/layout review, concrete bounded extension and RED test before implementation; normative revision first.
- [x] Native same-source preparation/mutations then serial balanced timings; general compile-cost and unchanged-output controls separate.
- [x] Independent code/artifact reconciliation: no material issue, offline audit PASS including24 optimized CFGs; full gates/corpus/ledger/status and382 frozen source hashes pass.
- [x] Structured ENG-6.1 delivery with independent reconciliation; all measured costs retained; local commit subsequently authorized by the user.

## Measured refinement ruling

Initial candidate ed8d9c4c passed2417 tests and211 ledger guards but its4KiB
nested owner case regressed4.5–6.3x. Preserve all initial observations. Actual
O2/no-SLP IR shows the retained caller result-to-binding aggregate load/store
scalarizing into hundreds of accesses. An IR-only paired control changes only
that complete transfer to memmove: fields/mutations pass; two-block diagnosis
improves initial SSA transfer13.6xGC/16.3xnoGC. This is not final timing evidence.

Ruling: use canonical TriviallyRelocatable and the existing slot receipt to emit
bulk transfer only for completed I4 result Move into another direct same-type
stack local; original flags, cleanup and named-destination behavior stay. No new
type/alias/lifetime family or FP rule. Cache i4v4. Keep direct value ABI controls.

Initial debug compiler emission costs also require retention. Refine native-call
discovery to inspect native-argument sites before deriving return properties;
memoize canonical eligible native types once per analysis. This changes query
cost, not admission. Archive initial source/pins; repeat all gates, preparation
and serial timings with a new delivery pin/wrapper, never overwrite first cohort.


## Final validation checkpoint

Delivery pin70a37916 passes2418/2418 nextest,2310/2310 experimental corpus,
workspace build/check/clippy/fmt/frozen-C/doctests, ledger211/DRIFT0/REGRESSION0
and status/self-test. Final same-source stock cohort384observations favors named
mat4 returns8.59–80.16x and nested owner4/16KiB2.04–2.52x, all8blocks each.
Direct returns have identical O2 linked .text; CLI debug costs remain mixed and
fully retained (named+5.37%, owner_on+5.59%). Independent final reconciliation
passes, including24 raw/24 optimized CFGs; no further compiler mutation after the frozen382-input snapshot.
