# Proposed application to Phase 34 (research, not normative)

Baseline: be60071d, LLVM/clang 22.1.0, 2026-11-26. No production optimization is
implemented by this document. Existing phase specifications remain authoritative.

## 0. Correctness prerequisite: A34-15

The original compiler prints 3 at O0 and 6 at O2 for an ordered f32 cancellation
fold without fast_math. The emitted scalar fadd chain becomes multiple SIMD
accumulators after a forced vectorization hint. The probe is
`docs/ledger/probes/A34-15.tn`; original source/optimized IR and red logs remain
under `reports/autovec`. Merely disabling FMA or passing
`-force-ordered-reductions` did not repair this reproduction.

First production step should conservatively decline strict FP reductions unless
the chosen backend contract is verified to preserve their order. Integer
reductions, pointwise FP and explicitly opted-in fast_math require distinct
decisions. Never label a loop strict-legal solely because its carried value was
recognized as a reduction. Add cancellation, signed-zero, NaN/Inf and O0/O2
regressions before broadening the gate. This enforces the existing P33.2.9 and
P34.5.7 rules; changing the FP contract itself is not proposed.

## 1. Smallest positive memory-loop proof

Start with one canonical loop and one proven access family:

- One header, one preheader, one latch; induction starts at zero, advances by one
  on every back edge, has a loop-invariant exclusive upper bound.
- Scalar f32 element-wise arithmetic, no horizontal FP reduction, calls,
  allocation, Drop, cancellation, atomics, volatile access or descriptor rebinding.
- Contiguous read/write element accesses with affine index `i + constant`;
  the first slice can limit the constant to zero and the stride to one.
- Every accessed byte range is within a live allocation for all iterations.
  Bounds can be static or follow from an existing dominating source condition.
  Index increments/offset arithmetic must also be proven non-trapping.
- Payload identities are proven distinct, or all same-root read/write accesses
  refer to the same element in each iteration and writes are injective across
  iterations. Read/read overlap is harmless. Unknowns retain Skip.

A practical first fixture is distinct inline fixed arrays with concrete lengths,
known layouts, no Drop and no escaped/captured addresses. This removes mutable
view-descriptor uncertainty. Next, admit slices of fresh library owners when the
existing root and effect analyses prove the same facts. A type name or two
different local IDs are insufficient proof of separate payload allocations.

A41-15 is still open for loans carried through mutable view collections. Do not
turn acceptance by the frontend into a blanket exclusivity/noalias guarantee.
The initial proof must exclude views obtained through those containers, unknown
factories and raw boundaries. Direct inline arrays/direct slices of newly
allocated scalar owners can be admitted without assuming that every existing
loan-summary path is complete.

The certificate should record: source/monomorphic body identity, loop/latch,
induction start/step/bound, normalized memory accesses, root sets, element size,
affine offsets/strides, bound/overflow witnesses and excluded effects. Do not
store an independent mutable alias solution inside the vectorizer.

## 2. Reuse the existing authorities

| Existing symbol | Use | Limit to respect |
|---|---|---|
| `mir_loops::analyze_body`, `LoopInfo`, `recurrences` | CFG, natural loops, preheader and recurrence candidates | `InductionVar` currently contains only a local; it does not prove start/stride/trip count or overflow freedom |
| `view_roots::analyze_env`, `ViewRoots::state_before`, `defs`, `stores` | Flow-sensitive backing-root sets at each memory access | Join unions and unknown/captured/returned provenance must stay conservative; a view descriptor is not a fresh payload |
| `queries::return_alias_params`, `return_loan_params` and call summaries | Preserve I1/I2 origins/retention across calls and wrappers | Do not reimplement a second partial loan analysis; initial loop slice can reject all calls |
| `alias::AbstractLoc`, `paths_overlap`, `overlap`, `FnEffects`, `EffectMap` | Existing fields/effects, opaque and program-storage exclusions | Local/path overlap alone does not answer cross-iteration dependence or distinguish shared view payloads |
| `mir_escape`, `mir_storage` and type/layout facts | Lifetime, captures, address exposure, concrete widths | Heap+Owned or Stack+Local alone does not prove exclusivity of all aliases |
| `mir_loops::vectorize_legal`, `gating` | Single decision consumed by code generation and explanation | Gate currently treats every store as an effect; replace only the proven family, keep exhaustive rejection of other Rvalues |
| `driver/src/pipeline.rs` gating call sites and `BackendInputs.loop_gating` | Supply the same immutable analysis facts to normal/incremental emission and explanations | Existing `(DefId,latch)` decisions conjoin generic instances; do not accidentally let one legal instance authorize another |
| `codegen-llvm::BodyEmitter::loop_md` and latch emission | Emit the permitted loop hint | Hint is not proof, nor permission to assert parallel_accesses/noalias; preserve unaligned operations when alignment is unknown |

Any new query/cache identity must include the applicable MIR instance, target,
strict/fast FP mode and analysis revision. Test clean versus incremental builds.
Keep codegen inputs narrow, the driver orchestration-only, and the frozen C
backend buildable without developing new C backend features.

## 3. Cross-iteration rule

For contiguous f32 accesses, write at byte address `base + 4*i` is injective in
the admitted range. A read of the same address in iteration i is pointwise, not
a loop-carried dependence. In contrast, `data[i+1] = data[i] + k` reads a value
written by iteration i-1; grouping independent SIMD lanes changes the result.

Classify root/affine pairs, not merely whether a loop has both reads and writes:

| Access pair | Initial decision |
|---|---|
| Two reads, even from the same range | Compatible |
| Write/read from proven distinct payloads | Independent |
| Same root, same index, ordered within the iteration | Pointwise candidate after injectivity/bounds proof |
| Same root with a nonzero affine displacement | Skip in the first slice; dependence direction/distance needs separate proof |
| Unknown root, conditional union that may overlap, indirect index, non-injective scatter | Skip |

The experiment leaves LLVM's own memory checks enabled. Its raw adapters show
that LLVM can select vector/scalar versions for offset aliases; this does not
mean the production TypedNative proof is already implemented. Read/write
arguments must not acquire unconditional noalias metadata based on syntax.

## 4. Guards and observability

Scalar `tn_bounds_check` is **already** an alwaysinline LLVM helper. The opaque
range-check issue from the earlier explicit SIMD study is a different path.
Replacing the scalar helper with an equivalent helper is an identity control.

For dynamic bounds, an optional later versioning strategy is:

1. Check lengths and offset capacity with differences (`n <= len - offset` only
   after `offset <= len`), avoiding overflow in the guard itself.
2. On the valid path, attach only facts established by that predicate, then use
   a proven/vectorizable loop. LLVM may still need payload-disambiguation checks.
3. On failure, execute the original scalar loop with its original checks and
   statement order. Do not abort immediately at the entry.

The eager-abort negative control observes a different output hash: the original
program wrote a valid prefix before failing. Offset source/destination failures
must similarly preserve the six writes in the `len=10, offset=4, n=8` examples.
Zero-trip loops with out-of-range numeric offsets must remain no-ops.

The prefix observer is an instrumented diagnostic runtime, not an added public
language rule for abort. Keeping the fallback preserves this stronger property
without needing to declare those effects unobservable. Original trap diagnostics
and nonzero termination are checked too.

Runtime versioning is a proposed additional compiler strategy, not a delivered
new Verdict. Its policy and reporting should be specified explicitly before
implementing it. The existing strict/no-unproven-transformation rule remains.

Checked element arithmetic is another barrier: `dst[i] = src[i] + 1` on u32 may
trap midway. Wrapping SIMD arithmetic is not equivalent. First exclude it unless
value bounds prove no overflow; a future lane mask/first-failure scalar prefix
would need its own proof. Ordinary loop-index increment can be admitted only
after its induction/range proof succeeds.

## 5. Metadata and representation

The first experiment with forced noinline kernels failed to vectorize even its
guarded path: writes could alias a by-reference slice descriptor, so length and
pointer loads were reissued inside the loop. Normal inlining exposes the
adapter's fresh descriptor allocation and enables disambiguation. Final runs use
normal inlining, consistently for all variants. Preliminary noinline results are
retained, not mixed with final performance data.

For production, prove descriptor stability from the MIR and loan state. Do not
assume that a parameter's metadata and payload cannot alias merely from the
shape of its LLVM struct. Internal non-rebinding view specialization by value
could be explored separately, including ABI/cache effects; no public ABI change
is proposed here.

## 6. Required implementation checks

- Positive MIR/LLVM fixtures: fixed disjoint arrays, two read views of one owner,
  fresh distinct owner slices, exact same-element in-place, existing dominating
  bounds guard, empty loops and vector-width/tail boundaries.
- Negative gate fixtures: forward/backward shifted dependencies, conditional
  root joins, unknown/retaining calls, mutable descriptors, capture, Drop,
  scatter, atomics, cancellation, checked element overflow and strict reductions.
- Check frontend rejection of illegal simultaneous read/write loans without
  executing an invalid alias. Use valid single-write-view offset loops to test
  legitimate alias/dependence cases.
- Native tests compare full fields and bit patterns (NaNs classified rather than
  requiring a payload), trap kinds and the complete buffer prefix at failure.
  Test vector tails and unaligned offsets; never run an invalid memory access.
- Require actual optimized vector operations/remarks, not just a changed hint.
  Keep an optimization-disabled counter/control and compare equal work at O2.
- Preserve I1/I2/ledger regressions, generic-instance conjunction, clean/cache
  parity, status/spec workflow and applicable ENG-5 gates before delivery.

The measured experiments are evidence for these implementation steps, not a
reason to globally enable SLP, suppress bounds checks or relax FP semantics.
