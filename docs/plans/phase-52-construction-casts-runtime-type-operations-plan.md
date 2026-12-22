# Phase 52 Feature Plan — Construction, Conversions, and Runtime Type Operations

**Status:** PARTIALLY READY for Specification drafting; not a frozen phase. The Specification of the adopted slices is [`phase-52-construction-casts-runtime-type-operations.md`](phase-52-construction-casts-runtime-type-operations.md) (rev 1, A52-02); this Plan keeps the decision rows and the open slices.

**Adopted slices:** 52B's exact `try_cast<T>` over the integer pairs (2026-09-28 and
2026-09-30; see `docs/plans/CHANGELOG.md`): `some` exactly when the value is representable
in `T`, `none` otherwise — never a truncation. A wider target is exact by construction and a
**narrower** one is a runtime range test on the target's `MIN`/`MAX` (Design §19:
`try_cast<i16>(100_000_i64)` is `none`), so 52B-R2's *width* matrix is closed. What stays
open: the *implicit* narrowing Design §20–22 permits after a proof (whose strength
P52-09 owns), the checked float conversions of §19 (52B-R3/**P52-10**), and the
intentional-lossy policies of §23–33 — of which §24's `wrapping_cast<T>` is adopted
too (the value modulo `T`'s width, total and integer-only), the named policy a lossy
narrowing uses, since §25 has no `truncating_cast<T>`; §29's `saturating_cast<T>` is
adopted as well (the value pinned to `T`'s nearest bound, equally total and integer-only); and §19's float *source* half is adopted (a float operand converts exactly where an integer target holds an integral, in-range value or a float target holds a round-tripping resize).
§37's integer *source* half is adopted too (2026-09-30: a float target is `some` exactly where the
converted value converts back to the same integer, which is the same round-tripping test the float
half uses — `phase52_try_cast_int_to_float_differential`), so §37 keeps only its *implicit* half.

**Source:** `docs/design/typednative_phase_52_construction_casts_runtime_type_operations_rev3.md`, Draft Design Revision 3, §§1–89.

**Role:** Decision and rule inventory under `docs/design/AUTHORING.md`; no implementation algorithm is frozen here.

## 1. Scope, dependencies, and terms

Plan four separable contracts: **52A** direct/partial construction and lifecycle (§§4–9); **52B** lossless coercion, arithmetic, exact checked and intentional lossy conversions (§§10–41); **52C** nominal/interface downcast, enum representation, runtime identity (§§42–57); **52D** closed/open heterogeneous values and optional representation specialization (§§58–84). `try_cast<T>` means a value checked for exact representability or runtime type membership; `wrapping_cast`, `saturating_cast`, and `round_cast` carry distinct numeric policies. `ConcreteTypeSet` is a conceptual proof, not automatically a public metaprogramming API.

Dependencies and owners: frozen Phase 03 type/numeric rules; Phase 24 interfaces; Phases 28/37/40 moves, lifecycle, pinning and raw pointers; Phase 38 `TypeId`/`TypeInfo`; Phase 42 structural generation; Phase 44 compilation identity; Phase 46 enums/patterns; frozen Phase 47 async; draft Phase 48 generic methods; Phases 49/50/53 ABI and library rules. The source §88 calls const-generics “Phase 47”; this is the adopted Phase 54 fixed-array/const-generics draft, not frozen async Phase 47.

**Non-goals:** general `as` operator, `truncating_cast`, raw-pointer invariant creation by ordinary cast, universal empty `Any` interface, mandatory `AnyValue`, automatic stable C/native/Public ABI for existential values, and a mandated optimizer layout (§§3, 23–25, 40–41, 80–84).

## 2. Decision Matrix

| ID | Decision or exact question; source | State | Affected prospective rule / reason or closure criterion |
|---|---|---|---|
| P52-01 | Construction may occur directly in final storage; failed partial construction drops exactly initialized owned components (§§4–9, 85.1). | CLOSED | 52A-R1: value/identity, order, failure and exactly-once cleanup; syntax/default protocol remains open. |
| P52-02 | No general `as`; lossless coercion is exact and respects nominal barriers; promotion is local to each arithmetic operation (§§3, 10–17, 85.2–6). | OPEN | 52B-R1 conflicts with frozen Phase 03 §5.3 and frozen decision 3 (“no implicit numeric conversion”). Owner: Phase 03/52 Specifications. Close with a type-pair/operator/target matrix and recorded Phase 03 revision before adoption. |
| P52-03 | `try_cast<T>` is exact; range proofs may justify narrowing; destination type does not retroactively widen subexpressions (§§18–22, 34–39, 85.7–9/17–19). | CONSTRAINED | 52B-R2's *width* matrix is adopted (2026-09-30: a narrower target is the checked runtime range test, so an out-of-range value is `none`, and the `try_cast` **E3003** trigger is retired) on top of the same-width and widening halves adopted earlier. Still open: §19's float *source* half is adopted too (2026-09-30: an integer target needs an integral, in-range value, a float target needs a round-tripping resize, and NaN/infinity are `none` — `phase52_try_cast_float_differential`); the §20–22 implicit proof-based narrowing (**P52-09**, proof strength), §37's integer *source* half is adopted (2026-09-30: a float target is `some` exactly where the converted float converts back to the same integer, with one strict guard for the source `MAX` rounding up to its own power-of-two limit — `phase52_try_cast_int_to_float_differential`); and the overflow/evaluator boundaries stay open. |
| P52-04 | `wrapping_cast`, `saturating_cast`, `round_cast` have separate intent; no `truncating_cast`; fraction operations are separate (§§23–33, 85.10–16). | CONSTRAINED | The integer halves of `wrapping_cast<T>` (§24: modulo `T`'s width) and `saturating_cast<T>` (§29: pinned to `T`'s nearest bound) are adopted (2026-09-30), both total and integer-only, with §24's and §29's own examples locked by the `tn_wrapping_cast` and `tn_saturating_cast` both-backend differentials, and §25's "no `truncating_cast`" realized by the former. §26's fraction family is complete (2026-09-30: `trunc`, toward zero, alongside the existing `floor`/`ceil`/`round`, pinned by `phase52_float_trunc_differential`). §27–30's float-to-int compositions are landed (2026-09-30): §19's float half makes `try_cast<i32>(value.trunc())` exact, and the clamping route `saturating_cast<i32>(value.trunc())` takes a float source as well, with §31's infinity/unsigned clamps and the recorded NaN policy (`0`) pinned by `phase52_saturating_cast_float_differential`. `round_cast` lands with §32's recommended default mode (2026-09-30: ties-to-even, the one the hardware conversions already perform, locked by `phase52_round_cast_differential`), so §23's named-policy trio is complete and §33's separation of rounding from destination conversion is locked as **E0302**; §32's other modes stay open (**P52-10**). |
| P52-05 | Raw-pointer reinterpretation remains `trusted`; nominal upcast and interface coercion preserve semantics; checked downcast preserves access/ownership (§§40–49, 85.20–23). | CLOSED | 52C-R1: accepted source/destination pairs, failure and lifetime; Phase 24/40 rules retained. |
| P52-06 | Fieldless `@repr` enum → representation is explicit; representation → enum is checked; payload enums are excluded (§§50–53, 85.24–25). | CONSTRAINED | The **representation → enum** half is adopted (2026-09-30: `try_cast<Enum>(integer)` over a fieldless `@repr` enum, each discriminant one membership test, an unnamed integer `none`, and a payload-carrying or non-`@repr` target **E0302** — §53 — pinned by `phase52_enum_repr_differential`, with the stored payload being the representation itself). The opposite direction is adopted too (2026-09-30: the accessor is `underlying()`, matching the `distinct` retag the language already spells that way, and eligibility is the same `ty::enum_repr`, so 52C-R2's two questions are settled). |
| P52-07 | Runtime `TypeId` is neither package nor persistent ABI identity; `TypeInfo` is controlled (§§54–57, 85.26). | CLOSED | 52C-R3: no accidental use as Phase 44/53 compatibility key. |
| P52-08 | Finite proven type sets may specialize; open sets use existential representation; layout respects ownership and `FixedAddress`; source semantics independent of representation (§§58–84, 85.27–37). | CONSTRAINED | 52D-R1: optimization is optional, but proof/rejection and lifecycle invariants must be specified. |
| P52-09 | Exact named construction/default syntax, integer overflow policy, and range-analysis proof strength (§§4–9, 20–22, 39, 86). | OPEN | Blocks 52A public syntax and 52B overflow cases. Owner: Phase 52 Design + Phase 03/37. Close with grammar, default trait rule, checked/folded overflow examples and safe proof baseline. §21's *second* proof source, the integer form `iN.contains(v)`, is named here rather than reused from anywhere: the only `contains` in the tree is Phase 41's compile-time `TypeSet<…>.contains(TypeId)` membership test, so the integer spelling is a form this row must decide — and §20's own example needs that form to feed a narrowing, which stays with **P52-02**'s Phase 03 conflict. |
| P52-10 | NaN saturation, `round_cast` modes, enum accessor, class dynamic `TypeId`, and interface-existential ownership/layout (§§31–32, 50–56, 61–70, 86). | OPEN | Blocks the affected 52B/52C/52D rules. Owner: Phase 52 Design + Phases 24/38/46. Close with numeric bit-pattern and ownership/layout matrices. The **NaN-saturation** sub-question is answered by a recorded assumption (2026-09-30: `0`, the total choice §31 notes, since §23 makes the cast total — see `docs/plans/CHANGELOG.md`); the **`round_cast` mode** sub-question takes §32's recommended default (2026-09-30: ties-to-even, recorded in the same change set), leaving the row's other items open. |
| P52-11 | Meta syntax/visibility of generated closed enums, Layer B `ConcreteTypeSet`, marker interfaces, descriptor format, erased-container API (§§60–84, 86). | OPEN | Public surface may be deferred only if 52D works without it. Owner: Phase 42/52. Close by defining an observable API or explicitly excluding it while retaining optimization invariants. |
| P52-12 | Exact MIR representation, union/tag layout, dispatch strategy, range-analysis algorithm, descriptor storage (§§63–84). | INTERNAL | Multiple equivalent implementations are permitted; do not turn an illustrative lowering into a source/ABI rule. |

## 3. Rule inventory and Specification slices

| Slice | Normative questions to answer | Gate |
|---|---|---|
| 52A construction | Grammar and lookup for named/default/factory construction; evaluation order; destination placement; partial-init state; failure and destructor order; `FixedAddress` and container emplacement (§§4–9). | P52-09 and Phase 37/28 alignment. |
| 52B numeric conversion | Pairwise implicit lossless conversion; common-type uniqueness; local promotion; exact `try_cast`; range-refinement facts; wrapping/saturation/rounding; float NaN/infinity/subnormal/negative zero; compile-time evaluation and overflow (§§10–39). | P52-02/03/04/09/10; frozen Phase 03 conflict. |
| 52C runtime type operations | Pointer/nominal/interface conversion, `is`, downcast ownership, enum representation, `TypeId`/`TypeInfo` boundaries (\u00a7\u00a740\u201357). | **Complete as specified.** The design's runtime-type checklist is landed: class upcast, interface upcast, the **`is` test** (from class and interface values, a struct target as its own identity, interface-to-interface at runtime, and the same-interface case decided statically), **`try_cast<Derived>(Base)`** and the interface-backed downcast (class and copy-eligible struct targets, a failed downcast `none`, a borrowed downcast staying borrowed), plus the enum representation pair with `underlying()` (P52-06) and the \u00a7\u00a744\u2013\u00a745 interface-validation rule (**E2405**, Phase 24 rev 12). The checklist's **true-branch refinement** is satisfied by \u00a747's binding form (\u00a746 says the true branch *may* receive a refined type; `if (let dog = try_cast<Dog>(x))` is that form, landed under Phase 46 rev 9), so only the *permissive* extension \u2014 narrowing a variable across the branch \u2014 remains, which is a refinement feature of **P52-09**'s family and not required here. `try_cast<Interface>(value)` stays outside the surface (\u00a747's examples take a class target; \u00a743's coercion and \u00a746's `is` cover interface targets). |
| 52D heterogeneity | Closed-set proof, identity, tag/inline/indirect eligibility, drop/move/relocation, open-set fallback, diagnostics/reflection, no observable optimizer choice (§§58–84). | P52-10/11; Phase 24/37/42 review. |

Across slices, specify syntax/ambiguity, lookup and generics, compile-time versus runtime behavior, evaluation order, access/ownership, failure/destruction, and diagnostics. Public ABI is **not applicable as a representation guarantee**: Phase 53 independently decides projection; Phase 49 governs `@repr(C)`/FFI. An optimizer may not change `is`, downcast, method dispatch, or drop outcomes.

## 4. Invalid cases and diagnostics

| Invalid case | Stage and diagnostic subject | Required outcome |
|---|---|---|
| Coercion loses a value or crosses a nominal barrier; common numeric type ambiguous/absent | type checking; source and target/operator operands | Reject unless an explicit conversion with defined policy is used. |
| `try_cast<T>` value not exactly representable | runtime result or constant evaluation; input value | Return `none`, never truncate; a statically impossible conversion may be rejected if specified. |
| Ordinary cast used to forge `NonNull`, pointer provenance, or pinned identity | type/trust checking; conversion expression | Reject; Phase 40 trusted boundary remains. |
| Enum integer not a valid fieldless `@repr` variant, or payload enum used | compile-time eligibility or runtime `try_cast` result | Reject the operation or return `none` as assigned by 52C-R2. |
| Partial construction fails after some fields initialized | runtime construction path; constructed fields | Drop exactly those fields once, in specified order. |
| Closed-set optimization would relocate `FixedAddress` or duplicate owned state | analysis/codegen verifier; candidate type set | Use a semantically valid representation or reject an otherwise invalid source program; never silently violate lifecycle. |

Exact diagnostic codes and wording remain a Specification decision. `UNSPECIFIED` numeric results are not an acceptable substitute for a missing overflow or NaN policy.

## 5. Cross-feature compatibility and migration

| Frozen/current owner | Rule retained or proposed amendment |
|---|---|
| Phase 03 §5.3 and frozen decisions | **Proposed change:** implicit exact numeric coercion/common types conflict with “no implicit numeric conversion.” Decide and revise Phase 03 through `CHANGELOG.md`, revision, index and roadmap before 52B can freeze. Preserve E0314 range guarantees meanwhile. |
| Phase 24 interfaces | Retain behavioral contracts; examine empty-interface rejection and existential downcast against current object-safety/dispatch rules before adoption. |
| Phases 28/37/40 | Retain move/drop/pinning/trusted pointer constraints; construction and closed layout must honor them. |
| Phase 38 / Phase 44 | Retain runtime `TypeId`/`TypeInfo`; distinguish from compilation/package identity and Public ABI family. |
| Phase 42 / Phase 54 (const generics) | Generated finite enums and constant exactness need explicit ownership; do not cite the historical “Phase 47” as frozen const generics. |
| Phase 46 / Phase 48 | Enum `@repr` and `if let` checked casts need alignment; generic helpers must not imply a universal erased type. |
| Phases 49/50/53 | No automatic FFI/public ABI for existential storage; `Result`, collections and public projections retain their own contract. |

## 6. Semantic invariants and implementation freedom

Exactness and nominal boundaries, expression-local promotion, construction cleanup, downcast ownership, enum validity, and source-observable behavior of closed/open polymorphism require normative rules. Range analysis strength may be bounded (accepted proofs must be sound; additional proofs can be permitted only if diagnostic stability allows). Tagged-union layout, object representation, descriptor storage, and optimizer pass order are internal unless exposed through a chosen ABI or reflection contract.

## 7. Cases and counterexamples

- Accept candidate: a value known within `u8` range narrows exactly; `f32 + f64` selects the approved common type; `try_cast<i8>(100_i16)` succeeds; a failed factory drops only initialized fields; a checked downcast retains `read`/`write`/`move` mode.
- Reject candidate: implicit `u64 → f32` for arbitrary values, `as` bypassing `NonNull`, integer `try_cast` that truncates, empty interface as universal type, payload enum cast from raw integer, or a closed-set inline layout that moves `FixedAddress` state.
- Boundary probes: `i64`/`u64` extremes, `f32` rounding, NaN and infinities, signed zero, overflow inside a subexpression before assignment, range proof invalidated by mutation, `none` downcast, type set becoming open after external insertion, partial construction failure at each field.

## 8. Traceability, readiness, and closure order

| Design source | Plan rule | Conformance evidence | Readiness |
|---|---|---|---|
| §§4–9, 85.1 | 52A-R1 | direct/failed construction and exactly-once drop | PARTIAL: P52-09 |
| §§10–22, 34–39, 85.2–9/17–19 | 52B-R1/2 | numeric pair matrix, overflow/range/constant tests | LANDED (checked width matrix, int↔float exact, `IntToFloat`/`FloatToInt`/`FloatResize` lowerings + differentials); implicit narrowing still BLOCKED: P52-02/09 and Phase 03 revision; implicit lossless widening and arithmetic promotion (§§11-17, P52-02) do not exist either: operands of different widths are E0301 in Phase 03 (A52-01) |
| §§23–33, 85.10–16 | 52B-R3 | wrap/saturating/round/NaN table + differentials | LANDED (wrapping/saturating/round-default + float-source saturating); open: non-default round modes (P52-10: needs mode-spelling design) |
| §§40–57, 85.20–26 | 52C-R1/2/3 | pointer rejection, enum and ownership/downcast tests + E2405 | LANDED per the 2026-09-30 checklist (`try_cast<Interface>` outside specified surface) |
| §§58–84, 85.27–37 | 52D-R1 | closed/open equivalence, lifecycle, reflection tests | PARTIAL: P52-10/11 |

Readiness checklist: source trace **pass**; omitted `AnyValue`/`as` boundary **pass**; syntax/lookup **blocked** P52-09; numeric semantics **blocked** P52-02/09/10; lifecycle **partial** pending Phase 37; cross-phase conflict **blocked** Phase 03; cases **partial**; independent-author agreement **blocked** for common types, overflow, NaN and existential ownership.

**PARTIALLY READY.** Draft invariant sections for construction cleanup, checked cast exactness, pointer trust, runtime identity and representation-independent polymorphism. Resolve Phase 03 numeric conflict first, then P52-09/10/11 and affected frozen-phase revisions before freezing numeric or existential surfaces.

**Implementation note (2026-10-02).** Every adopted slice above is landed with both-backend differentials; the only code change outstanding from the 52B verification was a stale `try_cast` comment in `crates/ty/src/check.rs` (corrected). Remaining work is design-owned: implicit narrowing + `is`-refinement (P52-09), non-default round modes + existential ownership/layout (P52-10/11), and the Phase 03 numeric-conflict revision (P52-02).
