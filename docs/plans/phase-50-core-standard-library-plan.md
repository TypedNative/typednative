# Phase 50 Feature Plan — Core Standard Library

**Status:** PARTIALLY READY for Specification drafting; draft feature, not a frozen phase.

**Source:** `docs/design/typednative_phase_50_core_standard_library.md`, Draft Design Revision 1, §§1–37. The `(1)` copy has identical normalized content.

**Role:** Design-to-Specification decision and rule inventory under `docs/design/AUTHORING.md`; no compiler implementation schedule.

## 1. Scope, dependencies, and terms

Specify `core` (allocation-free foundations), `alloc` (owning containers and allocation), and `std` (hosted facilities), their dependency graph, minimal prelude, protocol surfaces, ownership, failure, and module boundaries. `core` must not require heap, OS, or libc; `alloc` may use `core` but not `std`; imports must not cause hidden runtime initialization (Design §§2–5, 29–32). A library definition does not become a compiler primitive merely because the examples use familiar syntax.

Existing owners: Phase 24 interfaces/method lookup; Phase 37 lifecycle and relocation; Phase 40 pointers/trusted operations; Phase 45 initialization; Phase 46 `Result`/extraction; frozen Phase 47 concurrency; draft Phase 48 extensions; the adopted Phase 54 fixed-arrays/const-generics specification draft. Phase 51 owns OS and I/O APIs and proposes `core.io`/`core.encoding`, which must be reconciled before freezing those module names. The Design's §33 calls fixed arrays “Phase 47”; that is a historical draft number, not the frozen async Phase 47.

**Non-goals:** OS/filesystem/process APIs in `core` or `alloc`; implicit C ABI for rich library types; compiler hardcoding for each smart pointer; mandatory libc or `no_std` source mode; automatic activation of arbitrary extension packs (Design §§4–5, 20, 29–31, 33).

## 2. Decision Matrix

All Design decisions below are proposals until adopted. A `CLOSED` row means its stated semantic direction is clear enough to draft; it does not override an older frozen rule.

| ID | Decision or question; source | State | Prospective Specification rule and reason |
|---|---|---|---|
| P50-01 | `core → alloc → std`, with no reverse dependency or hidden libc/OS/heap dependency in `core` (§§2–4, 29–31, 35.1–5, 35.26). | CLOSED | 50-R1: module capability/dependency graph and import side-effect boundary. |
| P50-02 | `Result<T,E>` is a library enum; native optional remains `T?` (§§6, 35.8–9). | CLOSED | 50-R2: source identity and extraction behavior must align with Phase 46. |
| P50-03 | Iterator cursor uses `next(write self) -> T?`; `Slice<T>` is non-owning (§§9, 24–25, 35.10, 35.23). | CLOSED | 50-R2/4: iteration/access and borrowed-view lifetime; coordinate the frozen `for` protocol. |
| P50-04 | `Ptr<T>`/`NonNull<T>` are core; smart pointers are not pointer subtypes and use composition/protocols (§§11–20, 35.11–21). | CLOSED | 50-R3/4: access, dereference, lifetime, drop, and alias rules; Phase 40 retains raw-pointer authority. |
| P50-05 | `UniquePtr`, `Rc`/`Weak`, `Arc`/weak companion, `Array<T>`, and owning UTF-8 `String` belong to `alloc` (§§14–27, 35.16–25). | **CLOSED (spec rev 6)** | Resolved in `docs/plans/phase-50-core-standard-library.md` rev 6 and Design rev 4: type placement and layer ownership are fixed, the P50-08 names (`Weak<T>`/`ArcWeak<T>`, `StringSlice`, `Map`/`Set`) are fixed, and the previously open copy/allocator/failure rules are now fixed by **P50-07** (§5.1–§5.4, §5.7, §5.9). Residual implementation mechanisms remain P50-07-R1…R6. |
| P50-06 | Exact prelude, comparison/hash/operator protocols, `Deref` associated type syntax, and range family (§§5, 7–8, 13, 36). | CLOSED (spec rev 2) | Resolved in `docs/plans/phase-50-core-standard-library.md` rev 2 and Design rev 2: fixed prelude `Result`/`Ordering`/`Iterator` + the single `Result.map_error` exemption; exact `Equatable`/`Comparable` and no operator overloading in v1; `Deref<T>` generic-parameter spelling with target uniqueness; full `Range` family + Phase 01 sugar. Residual sub-points P50-06-R1…R5 recorded. **Maintainer acknowledgment:** P50-06's "hash protocols" scope was resolved here only at the shape/invariant level (no global algorithm; external `Hasher` sink; `equals`⇒`hash` agreement; no `core` allocation); the exact `Hashable`/`Hasher` declarations, mechanism, and names were carried to **P50-08** as **P50-06-R3** and are now **closed by spec rev 4** (§3.5). |
| P50-07 | Allocator interface, capability/identity storage, OOM policy, `Rc`/`Arc` copy semantics and mutable access (§§21–23, 36). | **CLOSED (spec rev 6)** | Resolved in `docs/plans/phase-50-core-standard-library.md` rev 6 and Design rev 4: exact `Allocator`/`ThreadSafeAllocator`/`DefaultAllocator` + `Layout`/`AllocError` (`Layout`'s shape is Phase 40 §3; its aggregate is the frozen Phase-41 deferral not implemented in Phase 40, supplied by `alloc.allocator`); a runtime-carried non-owning allocator capability stored in the owning value and deallocated exactly through it, with the allocation/deallocation provenance truth table; the `try_*` fallible vs infallible-abort OOM boundary with partial-construction cleanup; owning handles not `Copyable` with explicit `clone` and uniqueness-gated `get_mut`; `Rc` never thread-safe and `Arc` transferable/shareable iff `T` is both, requiring `ThreadSafeAllocator`; failure/alias/lifecycle truth tables in §5.9. Residual sub-points **P50-07-R1…R6** recorded. No frozen-phase edit and no new diagnostic code. |
| P50-08 | `StringSlice` versus `StringView`, `Weak<T>` versus `ArcWeak<T>`, initial Map/Set/Deque set, `Hashable`/`Hasher`, interior mutability, formatting and panic policy (§§16–17, 26–28, 36). | CLOSED (spec rev 4) | Resolved in `docs/plans/phase-50-core-standard-library.md` rev 4 and Design rev 3: `StringSlice` is the single canonical view name (`StringView` undefined); `Weak<T>` (`Rc`) and `ArcWeak<T>` (`Arc`); v1 collections `Map<K,V>`/`Set<T>` with `Deque<T>` and the other collections explicitly deferred; exact `Hashable extends Equatable` + `Hasher` + concrete `DefaultHasher` in `core.hash` (closing **P50-06-R3**); interior mutability a v1 non-goal; formatting = the frozen interpolation/`print` surface (Phase 07 §4.8 / Phase 08 §5.10); `panic` aborts without unwinding. Residual sub-points P50-08-R1…R9 recorded. No frozen-phase edit and no new diagnostic code. |
| P50-09 | Exact `core.io`/`core.encoding` ownership and associated error types proposed by Phase 51 (Design rev 5 §§2, 6, 8, 16). | **CLOSED (spec rev 8)** | Resolved in `docs/plans/phase-50-core-standard-library.md` rev 8 and Design rev 5: `core.io`/`core.encoding` own the allocation-free borrowed protocols and codec engines; `alloc.io`/`alloc.encoding` own the owning wrappers (`IoBuffer`/`IoBufferMut`/`IoWriteRegion`, `BufReader`/`BufWriter`, `read_to_end`, `copy_to`, `Decoder`/`Encoder`); `std` providers consume, never fork, the surface; associated errors use the interface-type-parameter spelling (`Reader<E>`, `DecodeCodec<E,D>`) with canonical `IoError`/`DecodeError`/`EncodeError`, composed via `Result`/`Result.map_error`; residual sub-points P50-09-R1…R6. No OPEN decision remains. |
| P50-10 | Choice of allocator data structures, atomic implementation, container growth algorithm, and internal smart-pointer representation (§§18, 20–27). | INTERNAL | Equivalent mechanisms may differ if observable ownership, OOM, ordering, and ABI rules are met. |

## 3. Rule inventory and Specification slices

| Slice | Rules to write | Gate |
|---|---|---|
| 50-R1 layers and bootstrap | Import/module graph; prohibited dependencies; prelude membership/activation; no hidden initialization, allocator, OS or libc dependency; target availability (§§2–5, 29–32). | Layer graph ready; exact prelude blocked by P50-06. |
| 50-R2 values and protocols | `Result` variants and `try … else`/`@must_handle`; equality/ordering/hash semantics; range endpoint and overflow behavior; iterator receiver/evaluation/termination (§§6–9). | `Result` direction ready; comparison, range, and hash declarations resolved (P50-06 rev 2, P50-08 rev 4). |
| 50-R3 memory foundations | `core.mem`, `Ptr`, `NonNull`, `Deref`/`DerefWrite`/`AsPtr`; trusted operations, provenance, access and lifetime (§§10–13). | Pointer boundary ready; protocol signatures blocked by P50-06. |
| 50-R4 owning storage | Unique/refcounted pointers, weak upgrade, thread-transfer/share conditions, atomics, allocator identity, array/slice/string validity, drop and failure (§§14–27). | Type placement ready; names/scope/hash/formatting resolved (P50-08 rev 4); ownership/failure contracts resolved (P50-07 rev 6; implementation residuals P50-07-R1/R2/R4/R6). |
| 50-R5 hosted boundary | `std` errors/panic and future I/O/OS attachment; no import-time work (§§28–32; Phase 51). | No-hidden-init ready; detailed hosted APIs belong to Phase 51. |

For every slice, specify lookup and generic constraints, borrowing/ownership, evaluation order, construction/destruction, compile-time availability, and target limits. ABI/FFI is **not applicable as a direct representation rule**: Phase 49 must reject or explicitly project rich library types; Phase 53 proposes a distinct Public ABI projection.

## 4. Invalid cases and diagnostics

| Failure condition | Stage and subject | Required outcome |
|---|---|---|
| `core` import requires allocator, OS, libc, or `std`; `alloc` imports `std` | package/module graph; offending dependency edge | Reject with a diagnostic identifying the edge. |
| Unactivated extension or ambiguous method from prelude/extension packs | name/method lookup; call and candidate set | Apply Phase 24/48 lookup rules; no silent activation. |
| Invalid dereference, stale borrow, ownership duplication, or double drop | type/access/lifecycle; expression or resource | Reuse owning phase diagnostics and reject before codegen. |
| Invalid UTF-8 view or failed allocation | library API result; input/resource | Do not silently manufacture a valid string or proceed after allocation failure; invalid UTF-8 is `Result<StringSlice, Utf8Error>` (P50-08) and allocation failure is `Result<_, AllocError>` on the `try_*` surface or an abort on the infallible surface (P50-07, spec rev 6). |
| Unsupported target facility requested through `std` | module availability or API call | Defined rejection/result, never a hidden `core` dependency. |

Exact diagnostic wording and codes are not yet a compatibility contract; the Specification must assign the owning phase/code before freezing.

## 5. Cross-feature compatibility and migration

| Existing owner | Retained or proposed change |
|---|---|
| Phase 24 interfaces/method lookup | Retain receiver and activation rules; specify any protocol/extension additions without changing lookup precedence silently. |
| Phase 37 drop/relocation | Retain ordinary lifecycle for `UniquePtr`, `Rc`, `Arc`, `String`, and `Array`; resolve copy semantics before adoption. |
| Phase 40 trusted/raw pointers | Retain raw-pointer safety boundary; `Deref` does not make `Ptr<T>` safe implicitly. |
| Phase 45 globals | Retain no hidden runtime module initialization. |
| Phase 46 enums/extraction | Use its `Result` and `@must_handle` contract; revise that frozen phase first if library definition changes observable behavior. |
| Frozen Phase 47 / draft Phase 48 | Thread properties of `Arc` and extension activation require explicit alignment; historical fixed-array draft numbering must not overwrite async Phase 47. |
| Phases 49, 51, 53 | Rich types have no implicit C ABI; I/O protocols need one owner; Public ABI projections are separate decisions. |

## 6. Invariants and implementation freedom

Language-visible layer dependencies, names, access/ownership, UTF-8 validity, failure behavior, thread properties, and public ABI eligibility require normative rules. The compiler may choose allocator internals, pointer layout, atomic lowering, container growth, and module packaging if those rules remain true. A claimed `core` that links OS/libc indirectly violates 50-R1 regardless of packaging.

## 7. Cases and counterexamples

- Accept: a `core`-only program uses `Result`, a borrowed `Slice<T>`, and `Ptr<T>` without allocator/OS startup; an `alloc` program moves `UniquePtr<T>` and drops it once; a validated `String` view preserves UTF-8.
- Reject: import of an extension pack without activation changes method lookup; two owners both free a `UniquePtr`; a `core` module relies on `std.fs` transitively; an invalid byte slice becomes a `String` without validation.
- Boundary probes: failed `Weak.upgrade`; `Arc<T>` when `T` is not thread-shareable; allocator mismatch on deallocation; empty/nonempty range endpoints; OOM and partial container construction. P50-06/07/08 must settle the exact outcomes.

## 8. Traceability, readiness, and closure order

| Design source | Plan rule | Prospective Specification evidence | Readiness |
|---|---|---|---|
| §§2–4, 29–31, 35.1–5/26 | 50-R1 | dependency-graph and import-side-effect tests | READY to draft |
| §§6–9, 35.8–10 | 50-R2 | `Result`/iterator positive, negative, boundary tests | READY (P50-06 rev 2, P50-08 rev 4) |
| §§10–13, 35.11–15 | 50-R3 | pointer/protocol access and lifetime tests | PARTIAL: P50-06 |
| §§14–27, 35.16–25 | 50-R4 | drop, weak, threading, allocation, UTF-8 tests | READY: P50-08 (rev 4) and P50-07 (rev 6) resolved; implementation residuals P50-07-R1/R2/R4/R6 |
| §§28–33; Phase 51 §§6/8 | 50-R5 | hosted availability and I/O protocol conformance | READY: P50-09 resolved (spec rev 8); 51C signatures remain P51-11/P50-09-R2/R3 |

Readiness checklist (`AUTHORING.md`): source trace **pass**; deferred boundaries **pass** for libc/`no_std` and later collections (now explicit: `Deque` and the other collections are deferred by P50-08); syntax/lookup **unblocked** (P50-06 closed at spec rev 2 and P50-08 at rev 4); ownership/failure **unblocked** (P50-07 closed at spec rev 6, with implementation residuals P50-07-R1/R2/R4/R6); cross-feature conflicts **unblocked** (P50-09 closed at spec rev 8; Phase 24/46 review remains as ordinary conformance); positive/negative/boundary cases **partial** (allocator/OOM/`Rc`/`Arc`/I/O/codec cases now added, §9); independent-author agreement **closed** for prelude (P50-06), naming/hash/formatting/panic (P50-08), allocator/smart-pointer copy semantics (P50-07), and I/O/codec ownership and error types (P50-09).

**READY.** Draft 50-R1, the already determined parts of `Result`/iterator/protocol/`Deref`/range (P50-06), naming/collection/hash/formatting/panic (P50-08), the allocator/capability/OOM/`Rc`/`Arc` rules (P50-07), and the `core.io`/`core.encoding` + `alloc.io`/`alloc.encoding` ownership/error contract (P50-09). No OPEN decision remains; review affected frozen rules, then freeze each API slice with its diagnostics and conformance cases. The P50-07 implementation mechanisms (P50-07-R1/R2/R4/R6), the `Arc` thread-property assertion (P50-07-R3), and the P50-09 implementation/spelling residuals (P50-09-R1…R6) remain code/runtime/cross-phase follow-ups, not spec blockers.

## 9. Self-hosting S2/S5 consumption (G15)

The self-hosting **S2 Dynamic Collections** and **S5 Compiler Runtime Utilities**
stages consume this Design's `core`/`alloc`/`std` layering and collection
surface. Their execution DAG, per-node acceptance evidence, and the blockers
that keep S2 non-normative until this Plan's OPEN decisions close are recorded
in `docs/plans/self-hosting-s2-s6-subplan.md` (G15). In particular, S2.1 is
gated on **P50-07** (now resolved at spec rev 6; implementation residuals R1/R2/R4/R6), S2.3–S2.7 on **P50-08** and the Phase 54 C3/P54-11
owning-sequence migration, and S2.2 on the Phase 41 `RawColumn` library-source
deferral. This Plan remains a Plan; the sub-plan does not freeze any slice
(P50-06 is resolved at spec rev 2).
