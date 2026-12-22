# Phase 34 — Auto-Vectorization & Advanced SIMD

> **Revision:** 12 · **Spec:** frozen
> **Implementation status:** Partial — bounded readonly effects/check reuse and float-helper loop permission implemented/verified/measured; bounds/dynamic remain opt-in; caller-proven0/1 scalar routing implemented/verified/measured; explicit experimental selection implemented;  rev9 bounded guarded dynamic slices implemented/verified/measured, default off (short/fallback regressions);  detalhes e histórico: [`docs/status/phase-34.md`](../status/phase-34.md)

> **Revision:** 9 (frozen,2026-11-27): guarded runtime slice-loop contract in section5.4; original verdicts and strict semantics retained.

<!-- revision-notes -->
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 8 (frozen) — rev 8 aligns the text with the implementation; no behaviour changed (A34-10, A34-11). (1) §2: of the "advanced SIMD" list, **masked memory operations** are not implemented (no builtin, no source form; using one is an ordinary unknown-name error), in addition to half precision/`bfloat16` already deferred in rev 4. (2) §3: the realized `VectorizationVerdict` has unit variants (`Vectorize`/`Skip`) and carries no `width` or `reason`; `--emit-loops` prints `Skip` without a reason. Carrying the reason is part of the open remark decision P34.12.1, together with the deferred W3401/E3401. CHANGELOG 2026-11-06.
>
> **Revision:** 7 (frozen) — rev 7 marks **W3401** and **E3401** as deferred in the §7 table (CR-analyses-14): neither has an emitter. W3401 is the "verdict as a remark" surface whose exposure is the open decision P34.12.1 (the verdict is observable through `--emit-loops`/`--explain-parallel`), and E3401 is an ICE for a contradiction the analysis has no check for (a real inconsistency surfaces as E9000). No analysis, gating or output changed.
>
> **Revision:** 5 (frozen) — rev 5 bounds `simd<T,N>`: `N` a power of two in
> `1..=64` and the total size at most 512 bytes (**E3003** otherwise, never a
> truncation). D2/RC-11. Recorded in `docs/plans/CHANGELOG.md`.
> **Revision:** 4 (frozen) — rev 4 records the half/bfloat16 deferral explicitly
> as owner + dependency + trigger (G09 disposition; no strategy invented).
> rev 2 records that the LLVM loop/SLP vectorizers
> are gated from the `mir_loops` verdict: every latch branch carries
> `!llvm.loop` metadata with `llvm.loop.vectorize.enable = i1 true|false`, so no
> transformation is applied without a `Vectorize` verdict (design §5.3). rev 3
> implements **native SIMD width**: `simd<T, native>` / `vec<T, native>` resolve
> `native` to a concrete lane count derived from the target CPU/triple (4 for
> SSE/NEON, 8 for AVX2, 16 for AVX-512), scaled by the element size (so
> `simd<f64, native>` is half the `f32` lane count). The width is passed into
> `ty::check_configured` from the driver (`native_simd_lanes`); `native` is no
> longer treated as an unknown `const` by resolution. Pending: half/bfloat16.

</details>
> **Dependencies:** Phase 30, Phase 31, Phase 32, Phase 33, Phase 12 (access),
> Phase 23 (alias), Phase 14 (escape), Phase 15 (storage)
> **Inputs:** loop-carrying MIR, access/alias/escape/storage results, LLVM
> **Outputs:** Loop Analysis; vectorization legality queries; LLVM loop/SLP
> vectorizer integration; advanced SIMD (gather/scatter, native width,
> saturating, widen/narrow, half/bfloat16).
> **Estimate:** 8–12 weeks

> **Notas de revisão (normativas)** — texto do histórico de revisões do cabeçalho original (verbatim em [`docs/status/phase-34.md`](../status/phase-34.md), §8) que não consta do corpo da spec:
>
> - rev 4 records the half/bfloat16 deferral explicitly
> as owner + dependency + trigger (G09 disposition; no strategy invented).
> - rev 3 implements **native SIMD width**: `simd<T, native>` / `vec<T, native>` resolve
> `native` to a concrete lane count derived from the target CPU/triple (4 for
> SSE/NEON, 8 for AVX2, 16 for AVX-512), scaled by the element size (so
> `simd<f64, native>` is half the `f32` lane count).
> - half/bfloat16 is **deferred with a recorded
> disposition (rev 4)**: **owner** Phase 34 (with Phase 33 for the
> target-feature interaction); **dependency** a software-emulation strategy
> (`i16` storage plus generated conversion/arithmetic helpers) or a target/
> toolchain that links the soft-float compiler-rt builtins (`__extendhfsf2`,
> `__addhf3`, `__truncsfhf2`, …); **trigger** that strategy or the §12
> feature-guard decision. LLVM `half`/`bfloat` lowering and the C backend's
> `_Float16` both fail today with undefined builtins, so no half/bfloat16
> source form is accepted as supported (there is no accepted-but-unsupported
> path to diagnose). The §2 in-scope listing vs. this deferred status is a
> recorded source conflict; no strategy is invented here.

---

## 1. Objective

Let ordinary scalar loops (`output[i] = a[i] + b[i]`) be vectorized when legality
can be **proven**, and add the remaining low-level SIMD features that depend on a
stable core model. Legality must come from existing `read`/`write`, access, and
alias information — never from type shape alone (design §40).

This phase's first deliverable is **Loop Analysis**, which does not exist today:
within MIR, loops survive only as basic blocks plus a `loop_carried` liveness set.

---

## 2. Scope

**In scope**
<a id="P34.2.1"></a>

- **Loop Analysis**: identify loops, preheaders, exits, induction variables,
  strides, and (best-effort) trip counts on the MIR CFG.
<a id="P34.2.2"></a>

- **Vectorization legality query**: given a loop, decide whether iterations are
  independent, using access analysis (read/write regions), alias analysis
  (non-overlap), escape and storage results.
<a id="P34.2.3"></a>

- **LLVM integration**: run the Loop Vectorizer and SLP Vectorizer at the
  configured optimization level; validate with the O0-vs-O2 differential.
<a id="P34.2.4"></a>
<a id="P34.2.4b"></a>
<a id="P34.2.4c"></a>
<a id="P34.2.4d"></a>
<a id="P34.2.5"></a>
<a id="P34.2.6"></a>
<a id="P34.2.7"></a>
<a id="P34.2.8"></a>
<a id="P34.2.9"></a>

- **Advanced SIMD** (design stage 8), as far as the core model supports:
  - gather/scatter (bounds-safe by default; design §36),
  - masked memory operations,
  - native SIMD width `simd<T, native>` (design §38),
  - saturating arithmetic, widen/narrow conversions,
  - half precision / `bfloat16`.
<a id="P34.2.10"></a>

- **`simd<T,N>` bounds (rev 5).** `N` is a power of two in `1..=64` and the total
  size (`sizeof(T) · N`) is at most 512 bytes; a violation is **E3003**, never a
  silent truncation. (`simd<i32, 3>` and `simd<i32, 100000>` — the latter
  previously OOM'd the C backend — are rejected before codegen.)
<a id="P34.2.11"></a>

- Interaction with `@align` (Phase 32) and FP mode (Phase 33): aligned vector
  accesses only when alignment is proven; strict FP respected unless
  `@fast_math`.

**Out of scope**
- GPU/SPIR-V/WGSL lowering (design §50 — future work).
- Target-specific intrinsic modules (design §52).
- Speculative vectorization without a legality proof.

---

## 3. Data model

<a id="P34.3.1"></a>
<a id="P34.3.2"></a>
<a id="P34.3.3"></a>

```text
// New Loop Analysis result
LoopInfo {
    header: BlockId,
    preheader: Option<BlockId>,
    body: Set<BlockId>,
    exits: List<BlockId>,
    induction: Option<InductionVar>,
    trip_count: Option<u64>,
}
InductionVar { local: LocalId, init: Operand, stride: Operand, bound: Operand }

VectorizationVerdict = sum {
    Vectorize { width: u32 },
    Skip      { reason: String },   // not provably legal
}
```

---

## 4. Interfaces

<a id="P34.4.1"></a>
<a id="P34.4.2"></a>
<a id="P34.5.8"></a>

```text
analyze_loops(mir) -> Vec<LoopInfo>
vectorize_legal(loop, access, alias, escape, storage) -> VectorizationVerdict
    // Legal only if: no loop-carried dependence, all memory accesses
    // field-sensitively non-overlapping or provably ordered, and alignment
    // requirements satisfied (if aligned accesses are selected).
```

**Postconditions**
<a id="P34.4.3"></a>

- No transformation is applied without a `Vectorize` verdict.
- Aligned accesses are emitted only when alignment is proven (design §59.4).
<a id="P34.4.4"></a>

- Vectorization never violates `read`/`write` access rules or alias assumptions
  (design §59.6–7).
<a id="P34.4.5"></a>

- Strict FP is preserved unless fast math is enabled (design §59.8).

---

## 5. Algorithm

### 5.1 Loop Analysis
<a id="P34.5.1"></a>

1. Build a dominator tree over the MIR CFG; a loop header dominates its body.
<a id="P34.5.2"></a>

2. Identify natural loops and preheaders; classify induction variables from loop
   PHIs/locals and `loop_carried` liveness.
<a id="P34.5.3"></a>

3. Record exits and trip counts where statically known.

### 5.2 Legality
<a id="P34.5.4"></a>

1. Collect memory accesses in the loop via access analysis (`AbstractLoc`s).
<a id="P34.5.5"></a>

2. Query alias analysis for pairwise overlap; a loop-carried dependence where a
   write overlaps a read/write across iterations blocks vectorization.
<a id="P34.5.6"></a>

3. Consult escape/storage: storage that cannot alias (distinct proven bases) may
   be vectorized; unknowns are `Skip`.
<a id="P34.5.7"></a>

4. If the loop carries FP operations, require either strict-legal vectorization
   (no reassociation) or `@fast_math`.

### 5.3 Lowering
- Emit LLVM `loop-vectorize`/`slp-vectorize` passes at the configured `-O` and
  let LLVM perform the transform; the compiler's own verdict gates whether the
  loop is marked/eligible.
<a id="P34.5.11"></a>

- Differential O0-vs-O2 must match for the run-pass corpus.

### 5.4 Advanced SIMD
<a id="P34.5.9"></a>

- Gather/scatter lower to scalar loops when no native support; always
  bounds-checked.
<a id="P34.5.10"></a>

- `native` width is resolved per target (SSE 4, AVX2 8, AVX-512 16, NEON 4) at
  type-lowering time so type identity stays concrete.

### 5.5 LLVM vectorization reference (frozen)

Pinned to LLVM 22.1.0 (`Auto-Vectorization in LLVM`).

LLVM ships three vectorizers; this phase targets the first two (the third is
experimental and not relied upon):

| Vectorizer | Scope | Our use |
|---|---|---|
| Loop Vectorizer | innermost loops; per-iteration parallelism | primary autovec target |
| SLP Vectorizer | straight-line code; combines isomorphic scalars | secondary (AoS→vector) |
| Sandbox Vectorizer | experimental, region-based | **not** relied upon |

Relevant behaviour and controls from the reference:

- The Loop Vectorizer uses a **cost model** to pick vectorization/unroll factors.
- **Runtime pointer checks**: it can emit runtime alias/overlap checks (matches
  our legality query — we prefer to prove non-overlap via Access/Alias analysis).
- Supported features called out by the reference that we must be able to feed:
  reductions, inductions (incl. pointer induction), if-conversion,
  reverse iterators, scatter/gather, mixed types, epilogue vectorization,
  early-exit vectorization.
- **Scatter/gather** (`A[i] += B[i * 4]`) is only vectorized when the cost model
  agrees, or when forced.
- Forcing flags (test-only): `clang -mllvm -force-vector-width=8`,
  `-mllvm -force-vector-interleave=2`.
- The pass is `-loop-vectorize`; SLP is `-slp-vectorize`.

Our stance:

- We gate LLVM's vectorizers with our own proof: a loop is only marked eligible
  when `vectorize_legal` returns `Vectorize`.
- Scalable vectors are out of scope (see Phases 30–31).
- O0 and O2 must be observationally identical (design §59); the differential
  suite is the gate.

---

### 5.4 Guarded dynamic slice loops (rev9)
<a id="P34.5.12"></a>

`@experimental_opt(dynamic_loop)` requests additional LLVM x86_64 executable
loop copies in the annotated definition and its instances (Phase32 §5.9).
`TN_EXPERIMENTAL_DYNAMIC_LOOPS=1` selects all definitions;0 disables the feature,
including annotations. Otherwise only annotated definitions are considered. Original unknown loops remain Skip. A session-local final-MIR plan
may carry a conditional Vectorize permission for its fast copy only; no blanket
permission is added to the original body. Debug, shared and other targets keep
the original path. Persisted code identity includes experiment revision/mode.

The first family requires a single linear cycle, a stable usize bound, zero
start, unit increment after accesses, no reductions or other carried dependence,
and f32/f64 pointwise checked Slice loads/stores/arithmetic. Calls other than the bounded float-value helpers below, capture,
address exposure, raw memory, resource/drop/synchronization and checked element
integer arithmetic stay excluded. Statements/body/local identity must match the
final immutable MIR; proofs are neither persisted nor generation-refreshed.

A nontrapping predicate proves requested counts fit every slice length,
count*element-size and pointer ends do not overflow, and every distinct pair
with a writer has disjoint accessed byte ranges. Same-header pointwise accesses
may share their own range. Writable payloads must also exclude the physical
storage of every reused sequence header. No new noalias, parallel_accesses or
wide alignment may be inferred. Scalar invariant/counter storage must remain
unexposed. Zero trips branch to the original loop without guard header loads.

Only after the predicate succeeds may the copy omit its proven element guards
and carry Vectorize permission. Failed/unknown predicates execute the original
scalar path with its checks, order, partial writes and traps intact. The guard
must never eagerly report a bounds error. Strict FP order within each element
is retained; no reduction/reassociation/FMA permission is added. GC, ownership,
public ABI and abort policy remain unchanged. Legality does not promise LLVM
will vectorize on every target; native fields/traps and actual O2 vector IR must
be verified, retaining small-case overhead and scalar controls.


#### Caller-proven scalar routing (rev11)

For bounded single-loop kernels selected by the existing experimental gate,
final-MIR facts may route exact direct calls with a `usize` count proven in
`0..=1` to a private copy of the original scalar MIR. This bound is a cardinality
fact (no inter-iteration vector work), not a portable performance threshold.
The copy retains ordinary argument evaluation, checked operations, order, traps,
returns and cleanup, original vectorization verdicts and target/FP settings.
No legality predicate is weakened. Unknown/larger/indirect calls and the original
function symbol retain the existing guarded implementation. Copies are created
only when selected calls exist; immutable-MIR identity and exact call points
must agree at emission. Exposed, indirect or ambiguously mutated scalar facts
must not select a copy. Persisted code identity includes this lowering revision.


#### Read-only call preservation and pointwise helpers (rev12)

An opt-in successful-check consumer may preserve identical base/index read facts
across closed direct read-only numeric/view calls and internal scalar storage
reads using transitive effects. Writes, moves, retention, unlocalized effects,
cancellation and unknown representations remain barriers. A checked ordinary
IndexSet may consume an earlier identical successful read; its payload write
invalidates all following facts. Never infer header/index preservation merely
because an operation writes an element, nor move or remove the first check.

Static or guarded dynamic memory-loop permission may additionally admit exact
bounded nontrapping float-value helper calls. All inputs and results are floats
by value; bodies contain only local Use/FP Add/Sub/Mul and transitively admitted
helpers with finite acyclic control. Read-only views and storage reads are not
sufficient for this nontrapping vector-helper permission. No memory access,
resource, recursion, indirect dispatch, checked integer operation or added FP
reassociation is admitted. Existing origin/index/range/independence and runtime
predicates remain mandatory. No inlining or speedup is promised by legality.


## 6. Invariants

<a id="P34.6.1"></a>

1. No vectorization without a proof of legality.
<a id="P34.6.2"></a>

2. Aligned accesses only with proven alignment.
<a id="P34.6.3"></a>

3. `read`/`write` and alias assumptions are never violated.
<a id="P34.6.4"></a>

4. Strict FP preserved unless `@fast_math`.
<a id="P34.6.5"></a>

5. O0 and O2 produce identical observable behavior. This includes the **scalar
   integer arithmetic traps** (Phase 03 rev 17, D3/RC-10): a runtime overflow,
   `/`/`%` by zero, `MIN / -1`, or a wide shift aborts identically at `-O0` and
   `-O2`, on both backends.
<a id="P34.6.6"></a>

6. Gather/scatter are bounds-safe by default.
<a id="P34.6.7"></a>

7. AoS→SoA is never applied silently (design §42).

---

## 7. Diagnostics

| Code | Meaning |
|---|---|
| W3401 | loop not vectorized (informational, with reason). **Not emitted (deferred, rev 7):** exposing the verdict as a user-facing remark is the open decision P34.12.1; the analysis' verdict is observable through `--emit-loops` (and `--explain-parallel` for parallel regions) instead |
| E3401 | internal contradiction in loop/vectorization analysis (ICE). **Not emitted (deferred, rev 7):** `assess` has no contradiction check to fire it; a genuine internal inconsistency surfaces as the compiler ICE (**E9000**) |
| E3003 | invalid native width resolution |

---

## 8. Test plan

| Category | Cases |
|---|---|
| run-pass | `output[i] = a[i] + b[i]` vectorizes and matches scalar; aliasing loop is not miscompiled |
| differential | O0-vs-O2 stdout equality across the run-pass corpus |
| unit | loop discovery, induction/strides, legality verdicts |
| codegen-check | aligned vs unaligned access selection; gather/scatter bounds |

---

## 9. Acceptance (DoD)

<a id="P34.9.1"></a>

1. Loop Analysis exists and is unit-tested.
<a id="P34.9.2"></a>

2. Vectorization is applied only with a legality proof; aliasing cases are left
   scalar and still correct.
<a id="P34.9.3"></a>

3. O0-vs-O2 differential is green.
<a id="P34.9.4"></a>

4. Documented advanced SIMD subset works on both backends.
5. `fmt`/`clippy` clean.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Legality unsoundness (miscompiles) | Conservative verdicts; require alias proofs; differential O0/O2 gate. |
| LLVM version flags | Detect supported pass flags; run differential to validate. |
| `native` width type identity | Resolve to a concrete lane count before type identity is formed. |
| Gather/scatter memory safety | Reuse bounds checks; default-safe. |

---

## 11. Frozen decisions

1. Auto-vectorization coexists with explicit SIMD (design §61.15).
<a id="P34.11.2"></a>

2. `read`/`write` and alias analysis gate vectorization legality (design §61.16).
3. Strict FP is preserved unless fast math is enabled (design §59.8).
4. Gather/scatter are bounds-safe by default and deferred until the core SIMD
   model is stable (design §36).
5. Native SIMD width comes after fixed lane counts (design §61.14).
6. AoS→SoA is never silent (design §42).

---

## 12. Open decisions

<a id="P34.12.1"></a>

- Whether to expose the vectorization verdict to users (remarks) and how.
<a id="P34.12.2"></a>

- Exact native-width abstraction and whether non-power-of-two widths exist.
- Gather/scatter surface API.
<a id="P34.12.3"></a>

- Whether half/bfloat16 require a feature guard (the recorded trigger for the
  deferred half/bfloat16 support; owner Phase 34/33).
- Loop interchange/blocking beyond LLVM's default passes.

## Explicit experimental attributes (2026-11-28)

Phase32rev14 defines `@group_attr` expansion and `@experimental_opt` validation.
The feature names are `dynamic_loop` (Phase34) and `owner_return_slots` (Phase15).
Only selected function definitions and their generic instances request a feature.
Owner slots apply to call-result destinations WITHIN an annotated caller; marking
a factory never opts in its unmarked callers. Environment override1 selects all,
0 selects none, otherwise annotations select definitions. Unsupported backend,
target/debug/shared profiles remain inactive. All existing bounded proof, scalar
fallback, GC/root/Drop/ABI requirements are unchanged. Cache keys distinguish
revision and disabled/selective/global modes. No annotation forces eligibility.
