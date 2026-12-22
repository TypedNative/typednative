# Owner return slots — separate I4 research stage

Status: **Research rationale; stage1 verified; bounded stage2 private LLVM experiment implemented/verified/measured, default off; general stage2 deferred.**
Owner authorization: 2026-11-25, after bounded fixed-array stack placement.

2026-11-26 update: the first experiment has an isolated implementation under normative
Phase 15 rev 8 section 5.1c, limited to fresh stdlib Array/POD owners. This
research document remains the rationale for the separate destination-construction
stage, not a claim that stage 2 is delivered. Churn counts from the actual ECS
show 528-byte world and 40-byte query owner temporaries, rather than per-entity
heap objects. Pooling is not justified for that workload; see
[ECS counts](../../projects/performance/ecs_churn/COUNTS.md).

Phase 15 rev 6 copies small inline, pointer-free, no-Drop values out of a frame.
An owning Array record is not such a value. Its payload, allocator provenance,
move/Drop flags and any carried loans must survive through ownership transfer.
I3 physical reclamation and external tracing registries are separate again.

## First experiment

Use the existing `projects/performance` factory/caller-storage pair: a fresh
owned record containing an Array, internal direct calls only. The old factory
creates a 40-byte handle temporary per cycle. Verify that Phase 15 rev 6 leaves
this owner path unchanged before claiming a distinct return-slot improvement.

First compare two lowering approaches without changing the public language ABI:

1. A stack-local owner whose fields move to the existing owned-value return,
   eliminating only its temporary heap block. Existing moved/drop flags must
   prove that the callee does not destroy the transferred payload.
2. Construction into a fresh, uninitialized caller result slot, potentially
   eliminating intermediate copies as well. This requires an explicit internal
   destination convention and corresponding call/return lowering.

Do not introduce a hidden sret ABI merely because it is a familiar solution;
first establish whether approach 1 removes the measured allocation already.

## Required proof and exclusions

- The destination is fresh storage. Assignment to an existing owner constructs
  a separate result and commits at the existing assignment/destruction point;
  it must not advance the old destination's Drop before the call completes.
- Preserve left-to-right construction, partial-initialization flags, reverse
  cleanup and early-return/`try` paths. Abort keeps the existing abort policy.
- Transfer each resource once. No hidden cloning, duplicate cleanup or leak of
  moved fields. Allocation capability and exact layout travel with the payload.
- Prove no observable address/borrow of the old owner record survives the move.
  A pointer-free payload alone does not prove this. Keep A41-15 conservative.
- Exclude borrowed/place returns, views in results, pinned/address-sensitive
  storage, captures, unknown/indirect calls, recursive cycles without a summary,
  foreign calls and public ABI thunks from the first prototype.
- Preserve tracing/root publication across all observable safepoints and caller
  destruction. Do not infer a new free policy from eliminating record storage.
- If internal signatures change, include them in dependency/cache identity;
  verify incremental and clean builds agree. Public boundary signatures remain
  unchanged, and the frozen C backend gains no new feature.

## Acceptance before implementation is committed

Specify the bounded rule through CHANGELOG/revision/status synchronization first.
Measure stock throughput separately from counters. Require an owner-allocation
reduction, complete value checks, one Drop at the existing point, partial/error
cleanup, independent caller results, address/loan negatives and alias unions.
Use a disabled-optimization control that restores the old allocation count.
Run LLVM/native regressions, I1/I2 guards, full ENG-5 gates and ledger revalidation.
Expand beyond the direct fresh-owner case only after these checks pass.

This document defines no normative return-slot lowering, owner lifetime change
or implicit I3 free. Stage1's executable investigation is recorded below;
construction into a caller destination remains a separate future stage.

## Stage 1 initial measurement boundary (2026-11-26)

The isolated candidate eliminates one 40-byte Array-handle allocation per direct
factory call: three frames at n17 change 6 total allocation events to 3 while
keeping three 544-byte payload requests. The native ownership tests separately
exercise named aggregates, overwrite ordering, exactly-once payload cleanup and
default-GC rooting. Existing value-return signatures remain unchanged.

The stock trial does not justify a throughput claim or automatic promotion to
stage 2: no-GC candidate timings regress materially in both factory and unchanged
caller-fill controls. The common cause is unresolved; collection-mode samples
also do not isolate a factory-specific gain. Retain this candidate as an isolated
experiment and diagnose optimized code/layout and timer sensitivity before
recommending integration on performance grounds. True destination construction
and broader ECS owner families remain deferred. Full evidence:
[owner-return results](../../projects/performance/owner_returns/RESULTS.md).

## Controlled follow-up decision (2026-11-26)

The follow-up reproduced the old negative, then isolated two measurement
conditions: a48-byte code-layout shift in the segmented clock path, and a
factory-dependent validation prelude before the GC fill control. Relocation-only
prelude removal restored parity while preserving the measured loop and layout.
The final benchmark times whole batches and executes the prelude only during
functional checks. The original data remains unchanged.

Corrected n1 factory gains are1.753x noGC/2.028x GC; n17 gains are1.330x/1.612x,
all8blocks. This supports retaining the bounded first family for integration
review, independently of the required Drop correction. No production padding
or runtime change was introduced. Large-buffer gains and the exact hardware/GC
prepared-state mechanisms are not established; these are not universal speedups.
True destination construction remains deferred until remaining copies are
measured as important. See [isolation delivery](../status/owner-return-isolation-delivery.md).


## Remaining-copy investigation (2026-11-26)

[Owner-copy results](../../projects/performance/owner_copies/RESULTS.md) distinguish
explicit return convention from construction into the destination. Normal LLVM O2
keeps private factory calls across48–16384-byte numeric-owner fixtures; noinline
stock .text is identical. The ABI-only IR prototype regresses48-byte no-GC time
16.6% in all8blocks. A separate IR prototype also coalesces the unexposed POD array
field into its fresh output:4/16KiB cases improve1.16–1.26x in all8blocks, factory
stack allocations drop8104/32248 to88bytes, and allocation/release counts stay
unchanged. Prior negatives and all samples remain.

This supports investigating bounded destination-aware aggregate construction,
not adopting sret globally or marking production stage2 implemented. Freshness
before publication, overwrite commit points, partial/error cleanup, root
publication and private ABI/cache/debug identity still need a normative design
and compiler regressions. Sizes are measured points, not a selected policy cutoff.
A deterministic indexed-address LLVM defect was separately recorded as untriaged
PERF-OWNER-COPY-INDEX; the whole-field benchmark workaround is not a fix.


## Caller freshness evidence (2026-11-27)

`analyses::fresh_result::first_call_initialization` is a read-only MIR query,
not an ABI authorization. It proves that a direct call is the first observable
operation on an owned, non-parameter, implicit-storage local on every incoming
reachable path. Canonical complete operand walking catches address/view/value
uses before the call. Reachable predecessor traversal unions branch histories;
a backedge through the call sees its earlier assignment and rejects it.

Cleanup, scope and other non-assignment operations are conservative barriers;
they cannot erase a previously published address. Unknown closures, borrowed
locals and explicit storage are excluded. The query has no codegen consumer yet.
It deliberately does not accept loop reuse based merely on a cleared Drop flag.
Callee eligibility, destination layout, root publication, partial cleanup and
private ABI/cache/debug compatibility remain separate required proofs. No frozen
Phase15 placement rule is changed by adding this analysis-only query.


## Joint construction candidates (2026-11-27)

`mir_storage::construction::candidate` now combines caller first-initialization
evidence with the existing source-aware fresh stdlib Array/POD factory fence.
It matches the exact monomorphized callee symbol and return type, rejects explicit
storage/alignment/parallel locals and owners above64KiB, and requires one local
return with one struct-constructor definition. A field can be proposed only for a
concrete no-Drop pointer-free ArrayRepeat local defined earlier in that same
block, with one operand use and no terminator use. A temporary reused for two
fields is not redirected. Field indices come from the typed constructor.

The candidate names the **call result temporary**, not an existing named owner
assigned after the call. It cannot authorize advancing destruction of that named
owner. Input MIR is before storage/drop rewriting. This is an analysis planner
with real frontend/stdlib tests, not a rooting certificate or a codegen consumer.
The initial caller proof excluded loop lifetime reuse. The bounded renewal query
below now covers compiler temporaries; this does not activate production lowering.
Root publication, field alignment/layout, partial cleanup and private ABI/cache
identity remain required consumer obligations. Phase15rev8 is unchanged.

The constructor destination also uses the first-assignment proof, and construction
must dominate the sole return. Candidate records identify the caller/callee and
MIR generation; they are ephemeral and must not be reused across sessions or
mutations. These checks still do not certify root publication or activate codegen.

## Bounded lifetime renewal and root stress (2026-11-27)

`fresh_result::call_result_lifetime` additionally accepts a call temporary with
one static definition and one immediate ownership move to another owned local.
Every incoming backedge must cross that temporary's `ScopeEnd` before any prior
use or assignment. Address publication, borrowing, projected reads, additional
uses and unmodelled statements reject renewal. An unrelated scope ending does
not clear its history. This proves reuse of the call temporary only; forwarding
the final named owner and advancing its Drop remain unauthorized.

Candidates list resource-bearing `source_owners` using canonical needs-Drop
classification. A future consumer must preserve their original initialization,
transfer and physical stack/register rooting. The list is a preservation
obligation for this bounded family, not a general inventory of all GC pointers.
Phase18 section5.4's conservative stack/register scanning contract still applies.
No assumption that every LLVM stack local starts zeroed is made.

The existing pinned IR construction prototype separately passed24 verification
executions:4/16KiB, O0/O2, stock/counted GC, n0/1/17. Diagnostic collections were
inserted after calls, at return and periodically at branch sites during partial
initialization; original cleanup and resource storage were preserved. Original
fixtures verify two independently live factory results. Hashes and allocation
budgets were checked. This is single-threaded IR evidence, without timing, not
current-compiler codegen or a universal rooting proof.

Before an LLVM consumer, translate or revalidate facts across storage/Drop MIR
rewriting and its generation changes, prove destination physical storage and
field alignment, partial cleanup, and private ABI/cache/debug compatibility.
Never ignore generation mismatches or persist this query as an ABI certificate.
See [validation delivery](../status/owner-lifetime-root-validation.md).

## Canonical-pass proof transport (2026-11-27)

The research `construction::transport` adapter now owns exclusive MIR access
while running the canonical Drop/storage path and relocating candidate program
points. It retains body/local identities, verifies unique instructions, rejects
ambiguous or already elaborated input, and binds validated facts to an immutable
MIR borrow. It checks actual generation advances instead of accepting a stale
generation. Exact session-local equality guards are never persisted as cache/ABI
certificates. This covers only these two passes, not arbitrary later rewriting.

Real frontend tests cover straight calls and loops, shifted instruction indices,
constructor/POD initializer relocation and ambiguity/refusal boundaries. This
adapter is not installed in the driver and does not activate LLVM coalescing.
Physical destination storage/alignment, further-pass transport, root publication,
partial cleanup and private ABI/cache/debug contracts remain required before a
production consumer. See [transport delivery](../status/owner-proof-transport.md).

## Direct stack destination requirements (2026-11-27)

Transported candidates now derive immutable stack-slot and POD range requirements
using canonical type-layout queries. Both explicit StackLocal and the constrained
implicit compiler temporary are recognized; heap/address-backed/multiply-defined
destinations are excluded. Concrete field offsets, bounds, type agreement,
alignment and non-overlap are checked, without coalescing any resource owner.

Real LLVM tests locate the exact alloca receiving each factory return, separately
from native final-owner address checks. Eight O0/O2 GC/noGC runs cover natural and
32-byte type alignment, full POD contents, independent payloads and safe negative
address controls. These checks do not activate a destination ABI or certify future
root publication/partial cleanup. Frozen placement rules remain unchanged.
See [layout delivery](../status/owner-destination-layout.md).


## 2026-11-27: real opt-in LLVM specialization

Phase15rev9 now defines a bounded internal void+out clone experiment, selected
by TN_EXPERIMENTAL_OWNER_SLOTS=1. Exact canonical-pass replay receipts bind caller
and callee to the final MIR generation. The emitter redirects only primitive
POD array writes into proven output ranges, retaining other source resources,
flags and existing GC roots. Original definitions/ABI remain available; debug,
shared and other-target builds retain the old path. No new noalias or I3 free.

Actual final compiler25004d88 passes2345 workspace tests and2302 experimental
corpus fixtures, plus both-mode ledger. A1280-sample same-compiler stock study
shows consistent4/16KiB factory gains1.156–1.232x, mixed128byte outcomes and
substantial control variation; heap budgets stay3 allocations per3frames.
Default promotion and broader layout/return families remain deferred. The
previous stage2 research-only statements above describe earlier checkpoints.
See [delivery](../status/owner-i4-llvm.md) and
[complete results](../../projects/performance/owner_slots/RESULTS.md).


## 2026-11-28: bounded two-level scalar-array destinations

Phase15rev12 extends only the existing experimental scalar construction family
with exactly two concrete positive scalar-array dimensions. The outer repeat
aliases its proved output range; the inner row remains independent. Completed
I4 result Moves into direct same-type stack locals use canonical trivial
relocation and bulk transfer, retaining ownership/cleanup points. No new alias,
root, partial initialization, error-return or Drop permission; I4 stays opt-in.
The first4KiB regression is retained alongside the refined2.04–2.52x owner
microbenchmark results and unchanged owner allocation budgets. Broader research
above remains separate. See [delivery](../status/native-materialization-aggregate-delivery.md).
