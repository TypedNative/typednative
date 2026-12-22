# Phase 15 — Storage Analysis

> **Revision:** 12 · **Spec:** frozen
> **Implementation status:** Done (with recorded deferrals) — rev11 native leaf-call placement and rev12 two-level scalar-array destinations implemented, verified and measured (bounded families; I4 opt-in); explicit experimental selection implemented;  bounded experimental private destinations rev9 implemented, verified and measured; default off; general stage2 deferred; bounded owner returns verified with controlled small-factory gains; native Copy returns verified; detalhes e histórico: [`docs/status/phase-15.md`](../status/phase-15.md)

> **Revision:** 9 (frozen) - rev9 (2026-11-27): experimental private destination clones, default off; root/cleanup and versioned cache contract in section5.1d.

> **Revision:** 8 (frozen) - rev 8 (2026-11-26): section 5.1c specifies bounded fresh Array/POD owner-value return placement with source provenance, without changing the value-return ABI. Controlled batches confirm small-factory gains; original clock/layout and prepared-state confounds are isolated. Broader caller-destination construction remains separate.

> **Revision:** 7 (frozen) - rev 7 (2026-11-26): section 5.1b extends bounded Copy placement to native vec/mat/simd/mask and inline aggregates with all rev 6 fences retained. No owner return ABI change.

> **Revision:** 6 (frozen) - rev 6 (2026-11-25): section 5.1b adds bounded stack-copy placement for concrete pointer-free fixed-array owned-value returns. Generic owner return slots, native allocator growth and I3 remain separate work.

> **Revision:** 5 (frozen) - rev 5 (2026-11-20, spec change): the *Copy value* rule of the decision procedure (an escaping `Copy` value is copied out of the frame instead of promoted to `Heap + Owned`) covers a **plain `Copy` aggregate** - a tuple, struct or enum whose every leaf is a scalar or a `string` - and not only a scalar (§5.1a). Before, a `Copy` enum returned or moved into a returned aggregate (the `Err(e)` of a `Result`, hence every `Array<T>.push`) cost one `tn_alloc` per call. No other rule changes.
>
> **Revision:** 4 (frozen) — rev 4 (A15-05, A15-07): the decision order in code is `explicit` -> handle-owner (the Phase 27 carve-out) -> non-escaping stack -> escaping closure traced -> Owned; the carve-out is not a deviation from §11.1 but an additional first-class rule. `Static` is a `StorageLocation` value that no decision selects: program storage (Phase 45) is outside this decision procedure. No behaviour change.
> **Dependencies:** Phase 10 (liveness), Phase 12 (access), Phase 13 (loops), Phase 14 (escape)
> **Inputs:** MIR bodies + all analyses
> **Outputs:** storage decisions written into MIR; `--explain-memory` reports
> **Estimate:** 3 weeks

> **Revision:** 3 (frozen) — rev 3 corrects §7 to the codes actually emitted (CR-analyses-14/A15-06): `N1500` is retired (never emitted; the selected storage is reported by `--explain-memory`, §5.5) and the promotion perf note is **P1900** (Phase 19's "requires managed storage; reason + selected strategy"), not the `P1500` this phase listed. No analysis or output changed.

---

## 1. Objective

Choose a **storage strategy** for every value: `Stack + Local` where provably frame-bounded, `Heap + Owned` where a single owner is deterministically responsible, and (later phases) region/traced. Storage is a compiler-chosen property, not a user obligation, but it must be **explainable**.

---

## 2. Scope

**In scope**
- Storage classification for locals and allocations.
- `Stack + Local` fully implemented.
- `Heap + Owned` classification prepared (codegen wired in Phase 16).
- Managed → local boundary validation (reject initially).
- `--explain-memory` output.

**Out of scope**
- Actual heap allocation/drop (Phase 16).
- Region/traced selection (Phases 19, 21).
- Precise alias-driven classification (Phase 23).

---

## 3. Data model

<a id="P15.3.1"></a>
<a id="P15.3.2"></a>
<a id="P15.3.3"></a>
```text
StorageLocation = Stack | Heap | Static
LifetimeStrategy = Local | Owned | Region(RegionId) | Traced
StorageDecision = { location: StorageLocation, lifetime: LifetimeStrategy }
StorageReason =
  | FrameBounded
  | SingleOwner
  | EscapesThrough(kind: EscapeKind)
  | RegionBounded(RegionId)
  | RequiresTracing
  | ManagedRequested
  | Unprovable

StorageReport = {
  local: LocalId,
  ty: TyId,
  access: Access,
  decision: StorageDecision,
  reason: StorageReason,
  span: Span
}
```

<a id="P15.3.4"></a>
MIR is rewritten so that `Alloc{place, storage=Unresolved}` becomes `ResolveStorage(place, kind)` followed by codegen-appropriate `Alloc`.

---

## 4. Interfaces

<a id="P15.4.1"></a>
<a id="P15.4.2"></a>
```text
decide_storage(body, liveness, access, escape, alias) -> { rewrites: List<Rewrite>, reports: List<StorageReport> }
apply_storage(body, rewrites) -> body'
explain_memory(reports) -> string
```

**Postconditions**
- Every allocation/local with dynamic storage has a decision.
<a id="P15.4.3"></a>
- Reports cover every user-visible binding.
- Decisions are deterministic.

---

## 5. Algorithm

### 5.1 Decision procedure (order matters)
<a id="P15.5.1a"></a>
<a id="P15.5.1b"></a>
<a id="P15.5.1c"></a>
<a id="P15.5.1d"></a>
<a id="P15.5.1e"></a>
<a id="P15.5.1f"></a>
```text
for each local/alloc l:
    if l has explicit storage intent Managed:
        decision = Heap + Traced (or error in strict mode, Phase 20)
    elif escape[l] == NoEscape and size(l) is statically known:
        decision = Stack + Local, reason FrameBounded
    elif is_single_owner(l) and deterministic_drop(l):
        decision = Heap + Owned, reason SingleOwner
    elif region_analysis(l) yields a region (Phase 21):
        decision = Heap + Region(r), reason RegionBounded(r)
    else:
        decision = Heap + Traced, reason RequiresTracing      // Phase 19
```
`size(l)` is statically known for non-generic concrete types now; generics resolve in Phase 22.

<a id="P15.5.1g"></a>
### 5.1a Copy values (rev 5)

A local whose type is a **plain `Copy` value** is `Stack + Local`, reason `frame-bounded (Copy value)`, whether or not it escapes, unless an earlier step of the decision order applies (`managed`, a class/interface handle, the frame bound of P15.5.1b) or an escaping closure captures it (P14.5.1h). Copying it out of the frame is enough, because a `Copy` value owns no storage that a promotion would have to keep alive.

A type is a plain `Copy` value when it is `Copyable`, needs no drop, and is one of:
- a scalar: integer, float, `bool`, `char`, `Ptr<T>`, `NonNull<T>`, `AlignedPtr<T, A>`, the unit type;
- `string` (an immutable handle to a buffer the allocator owns; Phase 03 rev 32);
- a tuple, a struct or an enum whose every field or payload is a plain `Copy` value.

Arrays, slices, optionals, `Result`s, function values, vectors and class handles are **not** covered here; they keep the decision order of §5.1. The rule never makes a decision less safe than the scalar one: the value is copied, so no reference to the frame survives, and the borrowed-slice boundary (§5.3, E1501) is unchanged because a slice is not a plain `Copy` value.

<a id="P15.5.1h"></a>
### 5.1b Bounded fixed-array and native value returns (rev 7)

This is an additional placement rule, not a change to `plain Copy` or ownership.
A concrete fixed array `[T; N]`, native `vec<T,N>`, `mat<T,R,C>`, `simd<T,N>` or
`mask<N>`, or a tuple/struct/enum containing one, MAY use
`Stack + Local`, reason `frame-bounded (fixed-array Copy value)`, despite return
or inline-aggregate escape, when all of these conditions hold:

1. It is `Copyable`, pointer-free, movable, needs no Drop, and is neither
   FixedAddress nor FixedAfterPin. Its leaves are scalar plain Copy values or
   recursively eligible fixed arrays/native values/inline aggregates. Every
   array length and native dimension is concrete. Dynamic owning `[T]`, `Array<T>`, slices, optionals, Results and
   callable values are outside this extension.
2. The enclosing non-closure function returns an eligible fixed-array/native-containing
   value by ownership, not a `read`/`write` result or place. The local owns its
   value; it does not escape through a closure, global or retaining parameter.
3. The body exposes no local/projected/indexed address, pin, view or closure.
   Conservatively, a direct call boundary is admitted only with known scalar
   value arguments and no `write` parameter. Revision11 additionally permits
   concrete pointer-free Copy vec/mat/simd/mask arguments passed by value to an
   exact internal closed leaf helper. Its inputs, locals and owned result contain
   only scalar values (numeric/bool/char/unit) or eligible native values; no write formal, explicit storage, borrowed
   result, address/view/pin/capture/global/raw/memory operation or further call.
   A derived exact-instance MIR certificate establishes this non-exposure fence;
   parameter mode or type spelling alone is not proof. Indirect/virtual/interface
   calls disable this extension for the body. This body-wide fence deliberately
   avoids inventing an address-alias proof or changing the trusted raw contract.
4. The earlier explicit-managed/traced decisions and existing **64 KiB per-local
   frame bound** retain precedence. The complete inline value is copied before
   the callee frame ends. No reference to that frame is returned by this rule.

Other locals retain their existing decision. I1/I2 loan checking, element
initialization, pinning, public ABI, and destructor points are unchanged. In
particular this rule does not eliminate owner resources or authorize free in a
collecting runtime. Construction in caller-owned destination storage for owners
is a separate I4 design; it is not implemented by treating an owner as Copy.

<a id="P15.5.1i"></a>
### 5.1c Bounded owner-value returns (rev8, I4 stage1)

A concrete stdlib `alloc.array.Array<POD>` handle, or inline tuple/struct
containing one and numeric POD values, MAY remain Stack+Local on owned
return/inline embedding. It is not Copy: existing ownership transfer clears the
callee Drop flag and preserves the caller obligation. Only the record's backing
allocation is removed; the payload/allocator/lifecycle remain unchanged.

- POD leaves are numeric scalars/bool/char/unit and recursively concrete fixed
  arrays/native numeric values/inline tuples/structs, with no Drop or pointer.
  Class/interface/function/raw-pointer/string/view/Result/optional leaves are
  outside this first family. Owners must be movable, not fixed-address/pinned,
  and have no custom user destructor (stdlib Array's destructor is retained).
- The non-stdlib non-closure factory returns by ownership, has only scalar
  parameters, and uses fresh stdlib Array.new/with_capacity construction,
  numeric work, scalar print primitives and value moves/aggregate embedding. Array push/try_push,
  reserve/try_reserve and len/capacity/is_empty use only a direct unprojected
  Array receiver and POD value/scalar arguments; their existing non-retaining
  receiver contracts are used, never inferred from a matching user type name.
- Raw/projected/indexed addresses, access/view construction, pinning, closures,
  indirect/virtual/interface/foreign calls, owner arguments to other functions,
  global/static access, partial moves and nonlocal stores disable the body.
  Numeric helpers must be known internal direct calls, with scalar arguments
  and results, without recursive call cycles. Undefined owner initializers are excluded. The bounded rule does not extend an allocator capability's life.
- Parameters/borrowed locals, captures and escapes other than Return/HeapStore
  are not granted this rule. Explicit managed/traced and the64KiB bound keep
  precedence. Public/foreign ABI bodies are excluded; no signature changes.
- Complete ownership transfers before frame exit; drop/partial-init/error/old
  assignment destruction order, raw lifetime obligations and safepoint rooting
  retain the existing rules. Body/source-aware storage is used consistently by
  compiler and semantic analysis. Without provenance context the legacy query
  remains conservative. Explain reason: frame-bounded (owned value return).

This is the first separate I4 experiment: stack-local owner with the existing
value return. It adds no sret/destination construction, RC policy, GC external
registry or I3 free. Broader owners/loans/call families require separate proofs.

<a id="P15.5.1j"></a>
### 5.1d Experimental private destination construction (rev9)

The LLVM x86_64 experiment is requested on callers by
`@experimental_opt(owner_return_slots)` (Phase32 §5.9, rev10 selection).
`TN_EXPERIMENTAL_OWNER_SLOTS=1` selects all callers;0 disables the feature,
including annotations. Otherwise only annotated callers are considered.
It adds an internal `tn_i4_slot_v1_<original>` clone returning void with a leading
aligned destination pointer; all original value-return definitions and function
values retain their ABI. Debug, shared and other-target builds use the old path.
Foreign/public ABI exclusions of5.1c remain. Scalar read/owned parameters are
passed by value; write parameters are excluded.

Redirect only after caller lifetime, callee provenance, unique constructor/POD
use, direct stack destination and canonical bounded layout proofs succeed. The
target is the call result temporary, never the final named owner. Initial or
renewed lexical lifetime must be proved. Existing overwrite/Drop commit stays.

The driver may replay canonical Drop/storage on a private MIR copy. Final caller
and callee must exactly match expected body/local/CFG contents, and generation
must include exactly the subsequent no-GC check. Changed bodies, extra passes or
ambiguous identity disable that candidate. The receipt is session-local, never
persisted or accepted by merely updating its generation.

The first emitter accepts scalar fields, canonical stdlib Array headers and
redirected fixed arrays of scalar numeric/bool/char elements. Revision12 also
admits exactly two concrete positive array dimensions with those scalar leaves.
Only the uniquely defined/used outer ArrayRepeat receives the existing disjoint
output alias; its row value/temporary remains separate. Existing layout,64KiB,
publication, GC root, generation and cleanup proofs are unchanged. Other native,
mask, tuple and nested-record field representations remain on the value ABI.

Only unique nonzero pointer-free no-Drop ArrayRepeat sources may alias proven
disjoint output ranges. Preserve numeric evaluation/initialization order. Retain
resource source locals, flags and their existing stack/register roots. Only the
returned aggregate itself binds the output slot; other resource locals are not
coalesced. The returned constructor stores other fields in original order,
then original transfer flags execute. The sole normal return publishes a complete
result; caller move/overwrite/drop remains unchanged. Unsupported Result/error,
early-return and custom-Drop families are excluded, and abort retains its existing
policy. Preserve GC roots at allocation safepoints, even with only POD ranges
initialized. Infer no new noalias attribute.

LLVM cache identity includes the private ABI revision and effective mode. Require
clean/cache and mode-switch parity. Opt-in stays experimental until correctness
and serial stock gates justify promotion; retain ABI-only losses and allocation
budgets. This adds no I3 reclamation, RC or class policy.

### 5.2 Single-owner test
A local is single-owner if:
- it is not captured by an escaping closure (Phase 14), and
- it is not reachable from more than one owner (Level 1 alias, Phase 12), and
- its lifetime is deterministically scoped (no tracing needed).

### 5.3 Managed → local boundary (design §19)
<a id="P15.5.3"></a>
For a `Heap + Traced` object `A` that references a `Stack + Local` value `B`:
```text
if lifetime(B) is shorter than lifetime(A):
    option 1: promote B to a longer storage (Phase 19)
    option 2: copy B if it is a value type
    option 3: reject (E1501)
```
**Frozen for this phase:** reject with E1501. Promotion/copy are Phase 19.

<a id="P15.5.4"></a>
### 5.4 Applying decisions
```text
for loc in Stack+Local:   Alloc -> stack slot (no runtime call)
for loc in Heap+Owned:    Alloc -> tn_alloc(...); insert Drop at scope end (Phase 16)
for loc in Heap+Traced:   Alloc -> tn_gc_alloc(...) (Phase 18)
for loc in Heap+Region:   Alloc -> region_alloc(...) (Phase 21)
```
Emit `ResolveStorage(place, kind)` before the allocation for traceability.

### 5.5 `--explain-memory`
<a id="P15.5.5"></a>
Produce the design §39 format:
```text
<name>:
  type: <ty>
  access: <access>
  location: <stack|heap|static>
  lifetime: <local|owned|region|traced>
  reason: <human-readable reason>
```
Output is stable and sorted by `DefId`/`LocalId`.

---

## 6. Invariants

<a id="P15.6.1"></a>
1. Every value has exactly one storage decision.
2. `Stack + Local` is chosen only when `NoEscape` and static size hold.
3. A managed object never retains a reference to shorter-lived storage (E1501 or promotion later). *Reference* means a `read`/`write` access, a `Slice` view or a closure capture; a raw integer address (`address_of`, `Ptr<T>`) is a Phase 40 `trusted` obligation and is not tracked (rev 2).
<a id="P15.6.4"></a>
4. Storage choices never alter access/ownership semantics.
5. Reports exist for every user binding.
6. Deterministic.

---

## 7. Diagnostics

<a id="P15.7.1"></a>
<a id="P15.7.2"></a>
<a id="P15.7.3"></a>
| Code | Meaning |
|---|---|
| E1501 | a managed object would reference shorter-lived storage (rejected) |
| — | **N1500 is retired (rev 3, CR-analyses-14/A15-06):** it was never emitted. The selected storage for a value is reported by the `--explain-memory` report (§5.5), one row per decision, not by a note diagnostic |
| P1900 | `PerfNote`: a value requires managed/traced storage, with the reason and the selected strategy — **Phase 19's code**; the P1500 this table used to list is retired (rev 3, A15-06) and the promotion is reported as P1900 (`analyses::report`) |

---

## 8. Test plan

<a id="P15.8.1"></a>
<a id="P15.8.2"></a>
<a id="P15.8.3"></a>
| Category | Cases |
|---|---|
| unit | frame-bounded local → Stack+Local |
| unit | returned owned value → Heap+Owned classification |
| snapshot | `--explain-memory` for representative programs |
| invariant | Stack+Local only for NoEscape + static size |
| compile-fail | managed→local boundary → E1501 |
| deterministic | two runs yield identical reports |

---

## 9. Acceptance (DoD)

1. `Stack + Local` implemented end-to-end (codegen already handles stack locals).
2. `Heap + Owned` classification is produced (codegen completes in Phase 16).
3. `--explain-memory` matches the design format and is snapshot-tested.
4. E1501 enforced for the boundary case.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Conservative escape over-promotes to traced | Documented; Phase 23 sharpens; traced is correct, just slower. |
| Explanation quality drifts | Snapshot-tested report format. |
| Storage semantics leaking into access | Explicit invariant; review checklist. |

---

## 11. Frozen decisions

1. Decision order: managed → no-escape stack → single-owner owned → region → traced.
2. `Stack + Local` requires `NoEscape` + static size.
3. Managed→local boundary is rejected in this phase.
4. `--explain-memory` format is frozen.
5. Storage never changes access semantics.

## 12. Open decisions

- Auto-promotion/copy policy (Phase 19).
- Region inference (Phase 21).
- Generic sizes (Phase 22).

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
