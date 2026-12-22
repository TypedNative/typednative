# Phase 57 — Compiler Optimizations

> **Revision:** 1 · **Spec:** draft
> **Implementation status:** Partial — bounded implementations inherited from existing phases; experimental and proposed extensions remain separate; evidence and work queue: [phase-57.md](../status/phase-57.md).
> **Dependencies:** 8,15,18,20,23,29–34,37,41,49,50,53,54 and their semantic prerequisites.
> **Inputs:** checked program, canonical MIR/type/effect/layout facts, target configuration and reproducible evidence.
> **Outputs:** bounded optimization increments, adoption decisions and traceable evidence.
> **Delivery:** incremental; no blanket completion date or universal performance target.

## 1. Objective and authority

<a id="P57.1.1"></a>
Make this phase the dedicated entry point for general compiler optimization:
identify actual remaining costs, preserve defined behavior and adopt only
transformations supported by safety proofs and measurements. A phase number is
not a new executable pass or permission to reorder the compiler pipeline.

<a id="P57.1.2"></a>
This draft consolidates existing work and defines the proposed workstream
contract. Existing frozen phase rules remain authoritative. Registration does
not supersede them, freeze future transformations or imply a new implementation.
Any later migration must identify the exact superseded rules and update their
owning phases through the specification-change workflow.

| Subject | Existing authority retained |
|---|---|
| Storage, Copy placement and owner destinations | [Phase15](phase-15-storage-analysis.md), especially §5.1b–5.1d |
| Ownership, Drop, GC and no-GC validity | Phases9–20; [Phase20](phase-20-managed-strict-memory.md) |
| Canonical function effects and alias facts | [Phase23](phase-23-advanced-alias-analysis.md) |
| MIR/LLVM optimization framework; bounded helper linkage | [Phase29](phase-29-tooling-optimization-mlir.md), §5.5–5.7 and §5.6a |
| Native layout, target/FP permissions and vectorization | Phases30–34; [Phase33](phase-33-target-features-fp.md), [Phase34](phase-34-autovec-advanced-simd.md) |
| Construction, relocation and raw storage | [Phase37](phase-37-relocation-generated-type-ops.md), [Phase41](phase-41-generic-storage-utilities.md) |
| Experimental attributes | [Phase32](phase-32-alignment-repr-attributes.md), plus Phase15/34 selection rules |
| Foreign/public ABI and linker-visible symbols | [Phase49](phase-49-ffi-native-abi.md), [Phase53](phase-53-public-abi-dynamic-libraries.md) |
| Library allocators and fixed-array semantics | [Phase50](phase-50-core-standard-library.md), [Phase54](phase-54-fixed-arrays-const-generics.md) |

## 2. Scope

<a id="P57.2.1"></a>
Track these six stable families. Their numbers identify work areas, not six
fully implemented algorithms or six mutually exclusive optimization passes.

| ID | Family | Required basis |
|---|---|---|
| O1 | Redundant bounds checks | Origin, index/range and current effect/alias facts |
| O2 | Function-effect propagation | Canonical read/write/retention/size/storage/cancellation summaries |
| O3 | Auto-vectorization | Independence, bounds, trap/order permissions and profitable fallback |
| O4 | Aggregate temporaries and copies | Exact destination, lifetime, relocation, initialization, roots and Drop |
| O5 | Native vec/mat/SIMD materialization | Logical/physical representation, alignment, ABI and FP rules |
| O6 | Small-call specialization | Exact instance/call context, symbol exposure and bounded code/compile cost |

<a id="P57.2.2"></a>
Exclude application-specific ECS compiler branches, a new language surface,
implicit fast-math permissions, changes to class/RC/GC policy, early Drop, new
allocator routing and a production MLIR dependency. Such changes require their
own accepted contracts; they cannot be justified as invisible optimizations.

## 3. Data model and state

<a id="P57.3.1"></a>
Keep one record per bounded approach, allowing different states within a family:

```text
OptimizationRecord = {
    id, family, owning_rules, eligibility, proof_obligations,
    mode, fallback_or_rejection, evidence_reference,
    source_and_target_identity, limitations, next_gate
}
ApproachState = ImplementedBounded | Experimental | Research |
                Proposed | RejectedApproach
```

The record is a tracking shape, not a new compiler API or mandatory Rust type.
An experimental implementation is real code but is not generally enabled.
A rejected approach does not reject its entire family; pending work is not a
rejection. Detailed implementation state belongs in the status file.

## 4. Interfaces and proof ownership

<a id="P57.4.1"></a>
Consume canonical facts from the phase that owns them. Do not construct a
competing mutable effect, ownership, layout or initialization model. Facts must
identify the exact current instance, types, IR body/generation and relevant
layout. A stale or ambiguous proof is ineligible, not permission to optimize.

<a id="P57.4.2"></a>
Proofs have distinct purposes: read-only effects do not imply nontrapping code,
non-exposure does not imply LLVM purity, pointer-free does not imply exclusive
ownership, and a profitable native-value case does not validate owner lifetime.
Reusing a fact requires the consumer's actual obligation to be satisfied.

## 5. Optimization and adoption procedure

<a id="P57.5.1"></a>
For each increment: reproduce the cost in actual emitted/optimized/native code;
check whether LLVM already removes it; identify the owning rules; specify a
bounded candidate and counterexamples; establish failing regression evidence;
implement the smallest coherent transformation; verify positive, negative and
boundary cases; measure code size, runtime and compiler cost separately.

<a id="P57.5.2"></a>
Separate semantic legality from profitability. Missing optimization proof keeps
the original safe path or rejects the candidate. Invalid source programs still
receive their original semantic diagnostics. GC fallback must not hide an
invalid borrow. An IR mutation requires the applicable verifier/invalidation
workflow; LLVM-only emission changes do not invent a MIR rewrite.

<a id="P57.5.3"></a>
Use same-source paired measurements with immutable compiler/build inputs,
balanced ordering and retained negative/control results. Establish actual timed
work and appropriate full-field/bit/trap/evaluation oracles. Unused vector code
elsewhere in a module is not evidence of vectorized timed execution.

<a id="P57.5.4"></a>
Report experimental/default/scoped modes, target/optimization/runtime settings,
sample durations and limitations. Keep counted and stock timing builds separate
when counters change generated code. Distinguish TN/default-path, collector and
system allocation domains; a system-free count alone does not establish a leak.
Do not transfer a ratio across different sources, cohorts or targets.

<a id="P57.5.5"></a>
Adopt only the demonstrated benefit within its proven family. A code-size win
does not establish a throughput win; a debug-compiler timing does not establish
release compiler performance. Default promotion is a separate decision for an
experimental optimization. Retain rejected measurements and conditions for any
future reconsideration rather than silently replacing the original result.

## 6. Invariants

<a id="P57.6.1"></a>
Preserve defined outputs, evaluation order/count where observable, integer and
bounds traps, strict FP permissions, initialization, access, lifetime, roots,
Drop and public/native ABI. Preserve function-address identity where exposed.
Use only accepted alias/overlap assumptions and target permissions.

<a id="P57.6.2"></a>
Maintain checked fallbacks and original failure/partial-state behavior where
the owning contract requires them. Every store/resize/retaining/opaque operation
must invalidate facts as required by the current proof; copied handles are not
proof of exclusive storage.

<a id="P57.6.3"></a>
Keep selection deterministic and bounded. Identity, cache invalidation, debug
behavior and emitted clone/reference accounting are part of the implementation
proof. Preserve the frozen C backend policy; develop and gate new optimizations
on LLVM, with C buildability retained.

## 7. Diagnostics

<a id="P57.7.1"></a>
Reserve no new E57xx/W57xx codes in this consolidation. Ineligible candidates
are normal optimization outcomes, not new source errors. Existing owning-phase
diagnostics/ICE contracts remain; any future public optimization remark or
attribute needs its own accepted specification and tests.

| Condition | Diagnostic contract | Test / evidence |
|---|---|---|
| Invalid source, loan, access or ABI | Existing owning-phase diagnostic, unchanged | Existing semantic/ABI corpus; family map in status §5 |
| Missing or insufficient optimization proof | No new source error; retain safe path or skip candidate | Negative, alias, generic, cost and fallback regressions |
| Invalid IR or stale facts reaching a consumer | Existing verifier/backend ICE contract | Owning-phase verifier and stale-generation tests; no new Phase57 code |

## 8. Conformance and test plan

<a id="P57.8.1"></a>
For an affected family cover: valid optimized and fallback cases; invalid/stale
proofs; generic-instance separation; zero/one/boundary sizes; relevant alias,
header-overlap, mutation, resize and indirect-call cases; O0/O2 and GC/noGC where
applicable. Preserve reduction order/traps and exposed symbol/ABI/debug behavior.

Tests must substantiate the particular transformation. Existing coverage and
uncovered prospective families are mapped separately in the status file; this
test plan is not a claim that every possible combination has been executed.

## 9. Acceptance

<a id="P57.9.1"></a>
Each increment requires a closed/constrained decision set for its scope, owning
rule references, proof and cost boundaries, meaningful regression/native tests,
applicable ENG-5 gates, gap/status reconciliation and an ENG-6.1 record. Unresolved
broader families are deferred explicitly, not covered by the increment's claim.

The baseline inventory can be complete while this ongoing phase remains Partial.
Completing six initial increments is not proof that all six areas are exhausted.

## 10. Risks and mitigations

Avoid a second specification by linking adopted rules rather than copying their
thresholds. Avoid benchmark-specific transformations through general eligibility
proofs and unchanged controls. Avoid stale status by retaining pinned evidence,
mode distinctions and the synchronized banner/index/roadmap views.

## 11. Retained decisions and decision matrix

These decisions import accepted contracts or classify this registration; they
do not freeze undecided future transformations in a draft.

| ID | Decision | Class | Source / consequence |
|---|---|---|---|
| D57-01 | Preserve semantic facts and ABI owners | CLOSED | Existing phase contracts and ENG-2.1; §1/4/6 |
| D57-02 | Six-family optimization workstream | CLOSED for registration | User request; §2, no pipeline insertion |
| D57-03 | Algorithms/representations with identical behavior | INTERNAL | ENG-2.4; existing frozen budgets still apply |
| D57-04 | Measured bounded adoption, not global speed guarantees | CONSTRAINED | ENG-5.2; §5/9 |
| D57-05 | New alias, lifetime, FP or ABI permissions | DEFERRED | Owning-phase decisions required before extensions |
| D57-06 | General cloning, guard pruning and I3 owner frees | DEFERRED | Proof/profitability gates in status queue |
| D57-07 | New syntax/diagnostic/remark surface | DEFERRED | No public surface added by registration |

## 12. Open decisions and prospective work orders

<a id="P57.12.1"></a>
The [status queue](../status/phase-57.md#6-next-work-queue) records proposals,
dependencies, closure criteria and rejection history. It is not authorization
to implement undecided language semantics or raise existing safety/cost limits.
Before implementation, concretize one increment with exact owning rules, current
symbols, candidate/fallback, counterexamples, tests and measurement/adoption gate.
No unbounded implementation backlog or threshold is frozen by this draft.
