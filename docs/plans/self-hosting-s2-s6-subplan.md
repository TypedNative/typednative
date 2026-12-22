# Self-Hosting Track S2–S6 — Execution Sub-Plan

**Status:** Planning artifact (execution DAG). Not a frozen phase and not a
feature Design.
**Gap-closure package:** **G15** (milestone M4), dependencies G07 (done),
G11 (done), G14 (done).
**Sources:** `docs/design/design-alignment.md` §23–§26 (self-hosting track);
`docs/design/typednative_phase_50_core_standard_library.md` (Draft Design
Revision 1) and `docs/plans/phase-50-core-standard-library-plan.md`;
`docs/design/typednative_phase_49_ffi_native_abi_linkage_rev2.md` and
`docs/plans/phase-49-ffi-native-abi-plan.md`;
`docs/design/typednative_phase_51_os_filesystem_process_library_rev5.md` and
`docs/plans/phase-51-os-filesystem-process-library-plan.md`;
`docs/plans/README.md` (Self-Hosting track); `docs/IMPLEMENTATION_PLAN.md`
(Self-Hosting Track); `docs/projects/archetype-ecs.md`;
`docs/plans/phase-41-generic-storage-utilities.md` (frozen deferrals);
`docs/plans/phase-46-patterns-enums.md` (S3 carrier); `docs/DESIGN.md`
DESIGN-3.9; `docs/ENGINEERING.md` (ENG-1.3, ENG-4.4, ENG-5.1).

> **Authority.** This sub-plan does not create, freeze, or promote any language
> or library rule. Each node is owned by an existing frozen phase or a draft
> feature; a node is executable only when its owning specification is frozen and
> its listed blockers are closed. Where the surface is unsettled the node records
> the blocker and owner/trigger instead of inventing an API (ENG-1.3). This
> document changes no phase banner, revision, or status.

---

## 1. Purpose and how to read the DAG

The self-hosting track is a **parallel, non-phase-numbered** roadmap track
(`docs/IMPLEMENTATION_PLAN.md`). Its stages are ordered S1 → S6:

| Stage | Deliverable | Carrier |
|---|---|---|
| S1 | Modules / Packages | Phase 43 (module half) + Phase 44 (package half) — **Done** |
| S2 | Dynamic Collections (`Vec`/`Array`, `Map`, `Set`, `StringBuilder`, `ByteBuffer`, `String`) | Draft Phase 50 / S2 |
| S3 | Full Pattern Matching | Phase 46 (deepening) — **Partial** |
| S4 | FFI / OS Interop (`extern "C"`, filesystem, process, env, linkage) | Draft Phase 49 + Phase 51 |
| S5 | Compiler Runtime Utilities (arenas, index vectors, diagnostics buffers, path handling, source maps) | Draft Phase 50 / S5 |
| S6 | Bootstrap Pipeline (stage0 → stage1 → stage2 + equivalence) | (needs S1–S5, 42) |

Each node below has an **id**, **deliverable**, **depends** (other node ids,
frozen phases, or Plan decisions), **acceptance evidence** (observable, runnable),
and **owner/trigger**. A node with no frozen owner stays *blocked*.

**Global gates (apply to every node).**

- **G-DIFF:** end-to-end behavior is validated on **both backends** with a C/LLVM
  differential for every new observable path (`docs/ENGINEERING.md` ENG-1.5).
- **G-NO-ECS:** no compiler branch may reference ECS/domain concepts
  (`docs/projects/archetype-ecs.md` §1; design §49).
- **G-MECH:** the compiler supplies mechanisms, the library supplies policy
  (Phase 50 §1, §4, §37). A library type does not become compiler-special
  because it is common.
- **G-AUTH:** OS/filesystem/process authority is explicit, obtained at a
  bootstrap boundary and captured by the narrowest consuming subsystem
  (`docs/DESIGN.md` DESIGN-3.9).
- **G-NOINIT:** importing `core`/`alloc`/`std` performs no hidden runtime
  initialization (Phase 50 §29, Phase 45).
- **G-TEST:** no existing test is weakened or removed without an ENG-4.4
  justification; every new observable rule gets positive, negative, and (where
  applicable) backend-parity evidence.

---

## 2. Baseline and current evidence (2026-09-25)

| Fact | Evidence |
|---|---|
| S1 landed: module discovery + namespace roots + `tn.lock` writing | Phase 43 rev 7 / Phase 44 rev 11 (G11, merge `060e82b`) |
| Package/action execution, local cache, `GenerationState`, generated-root spelling | Phase 44 rev 10 (G11, merge `b4c355a`) |
| Generics monomorphization usable | Phase 22 rev 4 (G05) |
| `RawColumn<T>` typed storage + functional `push` | Phase 41 rev 6 (frozen; deferrals recorded) |
| Enum construction/layout, `match`, guards, or-patterns, `else`, conditional extraction, drop glue, pattern-level `move` | Phase 46 (G07; rev 16 delta) |
| `for (a, b) of` tuple destructuring | Phase 39; `tests/typepack/for_destructure.tn` |
| Phase 50 standard-library Design is a **draft** with OPEN decisions | P50-06/07/08/09 (Plan §2) |
| Phase 49 FFI Design is a **draft**; 49C execution unblocked by G11, but freeze gate P49-14 open | Phase 49 Plan §2, §8 |
| Phase 51 OS/I/O Design is a **draft** (rev 5); public capability names/ownership and the secure-root target gate OPEN | P51-08/09/10/11/12/13/16 (Plan §2) |
| Phase 44 foundations are **not** S5 | G15 row; Phase 44 banner (build/package executor, not library utilities) |

**Feasibility probe (recorded evidence, not committed).** A generic
`struct List<T> { data: RawColumn<T>, count: i64 }` with a functional
`append<T>` and a `get<T>` read compiles and runs with identical output (`23`)
on the C and LLVM backends. This shows the *mechanism* for a growable list
exists, but it is **not** a library surface: `RawColumn<T>` is `Copyable`
(`crates/ty/src/meta.rs:300`) and is a **non-owning** heap handle with no drop,
deallocation, `get_mut`, or in-place growth (Phase 41 frozen deferrals). The
probe therefore does not close S2 and is not promoted to a committed fixture
(see §7).

---

## 3. DAG

**Update after Phase 50 revision 135.** The diagram below records the
original dependency proposal. S2.2 is independent of the shipped S2.3
implementation. In [alloc.array](../../crates/resolve/src/stdlib.rs),
`Array<T>` owns a `NonNull<T>`, length, capacity and allocator handle.
Growth relocates the initialized prefix and destruction drops that prefix
once. Map, Set and Deque can use the owning storage today. The compiler
still treats `RawColumn<T>` as a copyable handle in
[meta.rs](../../crates/ty/src/meta.rs). Reference returns and mutable
receivers now exist. BLK-3 and BLK-4 below describe the historical baseline.

Keep the Phase 41 fixtures compatible. Any internal storage migration must
first demonstrate an ownership contract for allocation failure, relocation
and drop, pass `array_operations.tn`, `array_ownership.tn` and
`array_comparator.tn`, and improve measured costs. No public alias change
or new builder type follows from this dependency update. See the
[workspace measurements](../status/stdlib-integration.md#p2--medições-e-espera-assíncrona).

```text
S2.1 Allocator interface + policy ─┬─> S2.2 RawColumn library realization ─┬─> S2.3 Array<T> ─┬─> S2.5 Map/Set (Deque deferred)
                                   │                                        ├─> S2.4 String ───┼─> S2.6 StringBuilder/ByteBuffer
                                   │                                        │                  └─> S2.7 iterator packs
                                   │                                        │
                                   └────────────────────────────────────────┴─> S5.1 arenas ─┬─> S5.2 index vectors
                                                                                              ├─> S5.3 diagnostics buffers
                                                                                              ├─> S5.4 path handling
                                                                                              └─> S5.5 source maps

S3.1 nested struct patterns ──┐
S3.2 consuming `for move` ────┴─> S3.3 S3 conformance close

S4.1 Phase 49A freeze ─┬─> S4.2 49B translate-c
                       ├─> S4.3 49C `import c`  (G11 done)
                       ├─> S4.4 49D header gen
                       └─> S4.5 Phase 51A authority ─┬─> S4.6 51B filesystem
                                                     ├─> S4.7 51C I/O + codecs
                                                     └─> S4.8 51D process
S4.2..S4.8 ─> S4.9 `std` layer wiring + conformance

S2.8 / S3.3 / S4.9 / S5.6 ─> S6.1 stage0 oracle ─> S6.2 stage1 ─> S6.3 stage2 ─> S6.4 equivalence
                                                                   └─> S6.5 trusted-code report

S2 + S5 + Phase 36/37/38/41 + Phase 28/47 ─> V1 Archetype ECS
S6 + Phase 42 ─────────────────────────────> V2 Self-Hosted Compiler Prototype
```

---

## 4. Stage nodes

### S2 — Dynamic Collections

| Id | Deliverable | Depends | Acceptance evidence | Owner / trigger |
|---|---|---|---|---|
| S2.1 | Allocator interface, default-allocator capability, allocator identity, OOM/failure policy | P50-07 **resolved (spec rev 6)**; Phase 50 50-R1; Phase 37 lifecycle | Allocation/deallocation provenance truth table; custom-arena and freestanding allocator tests; OOM/partial-construction cases; `core` links no allocator/libc | Phase 50 Design (P50-07 resolved; implementation residuals R1/R2/R4/R6) with Phases 37/47 |
| S2.2 | `RawColumn<T>` realized as TypedNative library source (Phase 41 §11 deferral) | S2.1; `read T`/`write T` reference returns; `write self` receiver; Phase 28 per-element move/drop glue | `get_mut`/in-place growth differential; per-element move/drop exactly-once; existing `RawColumn` fixtures unchanged | Phase 41 owner + module system (S1, done) + Phase 50 contract |
| S2.3 | Dynamic owning sequence (`Array<T>` per Phase 50 §24; name fixed by P50-06/P50-08, representation/migration gated by Phase 54 C3/P54-11) | S2.1, S2.2; Phase 50 freeze; Phase 54 C3/P54-11 migration | `len/capacity/is_empty/push/pop/reserve/resize/clear/get/slice/iter` differential; drop exactly once; migration from slice-producing `ExprKind::Array` recorded | Phase 50/S2; trigger: Phase 50 freeze + migration plan |
| S2.4 | Owning UTF-8 `String` + validated non-owning view (`StringSlice`, P50-08 resolved) | S2.1, S2.2; P50-08 resolved | UTF-8 construction; invalid-byte rejection; trusted validated construction; view lifetime differential | Phase 50 Design (P50-08) |
| S2.5 | `Map<K,V>`, `Set<T>` (P50-08 v1 set; `Deque<T>` explicitly deferred) | S2.3, S2.4; `Hashable`/`Hasher` protocol (P50-08 resolved) | Insert/remove/lookup differential; iteration determinism; `Deque` deferred | Phase 50 Design (P50-08) |
| S2.6 | `StringBuilder`, `ByteBuffer` (design-alignment §24) reconciled with `String`/`Slice<u8>` | S2.3, S2.4 | Append/build/clear differential; name reconciliation recorded against Phase 50 §24–26 | Phase 50/S2; trigger: S2.3/S2.4 freeze |
| S2.7 | `core.iter` protocol + optional extension packs (`map`/`filter`/`fold`/`enumerate`/`take`/`skip`) | S2.3; Phase 48 freeze; P50-06 | `Iterator<T>::next(write self) -> T?` composes with `while (let …)`; explicit activation (no prelude bypass); overload-ambiguity counterexamples | Phase 50 (P50-06) + Phase 48/G14 |
| S2.8 | S2 conformance close | S2.1–S2.7 | Every S2 type has positive/negative/boundary tests on both backends; `core`-only freestanding build; layering tests (`core` no allocator/libc; `alloc` no `std`) | Phase 50 spec |

**S2 blocker (ENG-1.3).** The public surface is **not settled**: prelude and
operator/comparison protocols (P50-06 **resolved**), allocator/OOM (P50-07
**resolved at spec rev 6**; implementation residuals R1/R2/R4/R6), and
collection names/initial set (P50-08 **resolved**: `Map`/`Set` ship, `Deque`
deferred), plus a name conflict between `Vec<T>`
(design-alignment §24) and `Array<T>` (Phase 50 §24) and the existing
slice-producing array literal (Phase 54 C3/P54-11). No library API is invented
here.

### S3 — Full Pattern Matching

| Id | Deliverable | Depends | Acceptance evidence | Owner / trigger |
|---|---|---|---|---|
| S3.1 | Nested struct patterns (currently `E0401`) and any remaining pattern-position gaps | Phase 46 spec; Phase 4/28 | Positive nested-struct pattern differential; negative E0401/E0311/E4602/E4611 cases retained | Phase 46 |
| S3.2 | Consuming `for move` / consuming iteration | G06 I6; Phase 47 consuming iteration | Move-out-of-collection differential; use-after-move rejected; no implicit move | Phase 28/47 |
| S3.3 | S3 conformance close | S3.1, S3.2 | `match` expression/statement, guards, exhaustiveness, or-patterns, `else`, literals, tuple destructuring all covered; deferred surfaces explicit | Phase 46 |

S3 is **Partial** and tracks Phase 46; most of the surface (match
expression, guards, exhaustiveness `E0311`, unreachable `E4602`,
binding-consistency `E4611`, or-patterns, `else`, conditional extraction, drop
glue, `for (a,b) of` destructuring) has landed.

### S4 — FFI / OS Interop

| Id | Deliverable | Depends | Acceptance evidence | Owner / trigger |
|---|---|---|---|---|
| S4.1 | Phase 49A freeze: ABI domains, `@repr(C)`/`CReprEligible`, `@symbol`, function pointers, foreign globals/effects, `NativeAbiKey`; complete target×type×position×direction table | P49-14; Phase 54 freeze | Accepted/rejected signature matrix; `NeedsDrop`/fixed-array-field/`NonNull` cases; native-key match/mismatch before execution | Language/spec maintainers (P49-14); trigger: Phase 54 freeze |
| S4.2 | 49B C translation (`typednative translate-c`) | S4.1 | Selected-plus-required reachability; union/bitfield/variadic/anonymous-struct rejection; generated output passes 49A validation | 49B |
| S4.3 | 49C integrated `import c "…" as name` via Layer C | S4.1; **G11 done** | Same-build generated root visible at the pre-discovery stage; stale/failed/cycle/collision deterministic; clean == incremental | G11 + Phases 42/43/44 + 49C |
| S4.4 | 49D C header generation | S4.1 | Target-correct signatures; ineligible declarations rejected; validator symmetry | 49D |
| S4.5 | Phase 51A explicit authority, `ProcessContext`, runtime provider, effects | S4.1; Phase 50 layer graph; Phase 47 effects; DESIGN-3.9 | No ambient provider; authority captured in owned resource; capability splitting; no hidden import side effect | Phase 51 (P51-08/09/12) |
| S4.6 | 51B confined filesystem (`FsRoot`/`Dir`/`File`, one-shot helpers) | S4.5; P51-10/11 | `..`/symlink/reparse/race confinement rejection; target capability matrix; redeployment mapping | Phase 51 (P51-10/11) |
| S4.7 | 51C byte `Reader`/`Writer` + positional + codecs | S4.5; P51-11/12 | Short I/O/EOF/partial progress; completion helpers; codec finish obligation; task-safe disjoint slices | Phase 51/47 (P51-11/12) |
| S4.8 | 51D process creation, stdio, wait/cancel/cleanup | S4.5; P51-13 | Explicit spawn authority; bounded capture; child drop/wait/kill state machine; no leaked child/pipe | Phase 51 (P51-13) |
| S4.9 | `std` layer wiring + S4 conformance | S4.2–S4.8; Phase 50 50-R5 | `core`/`alloc` do not link OS/libc; unsupported-target diagnostics; imports perform no hidden work | Phase 50/51 specs |

**S4 blocker.** 49A/49B/49D are draftable from resolved decisions, but 49C and
the Phase 51 slices cannot freeze before P49-14 (trigger: Phase 54 freeze) and
P51-08→P51-13. G11 is no longer the blocker for 49C execution.

### S5 — Compiler Runtime Utilities

| Id | Deliverable | Depends | Acceptance evidence | Owner / trigger |
|---|---|---|---|---|
| S5.1 | Arenas (region-style allocator over S2.1) | S2.1; Phase 21 regions | Arena alloc/reset/scope differential; no leak/double-free; region thread-locality where hosted | Phase 50/S5 + Phase 21 |
| S5.2 | Index vectors (dense integer-keyed storage over `RawColumn`/`Array`) | S2.2, S2.3 | Index-vector differential; tombstone/compaction invariants; deterministic iteration | Phase 50/S5 |
| S5.3 | Diagnostics buffers | S2.3, S2.4 | Deterministic message ordering; span/source-id retention; no allocation failure masking | Phase 50/S5 |
| S5.4 | Path handling (core-level path bytes/joining, no authority) | S2.4; S4.6 for FS-backed operations | Pure path differential; no authority granted by a path value (DESIGN-3.9) | Phase 50/S5 + Phase 51 |
| S5.5 | Source maps | S2.3, S2.4 | Byte/line/column round-trip differential; multi-file module identity | Phase 50/S5 |
| S5.6 | S5 conformance close | S5.1–S5.5 | Utilities are library-only (no compiler special case); consumed by the compiler prototype without new compiler branches | Phase 50/S5 |

**S5 blocker.** Phase 44's executor/cache/`GenerationState` are **build/package**
foundations, not the compiler runtime utilities named by design-alignment §24;
Phase 44 completion does not close S5. S5 also depends on S2, whose public
surface is blocked.

### S6 — Bootstrap Pipeline

| Id | Deliverable | Depends | Acceptance evidence | Owner / trigger |
|---|---|---|---|---|
| S6.1 | stage0 = current Rust compiler as the reference oracle; pinned artifact + diagnostic baseline | S1 (done) | Baseline artifact hashes and diagnostic records captured for a fixed corpus | S6 |
| S6.2 | stage1 = TypedNative front-end prototype (lexer → parser → resolver → type checker → HIR/MIR → codegen) compiled by stage0 | S6.1, S3.3, S5.6 | stage1 compiles the fixed corpus; its diagnostics/artifacts recorded | V2/S6 |
| S6.3 | stage2 = stage1 compiling itself | S6.2, S2.8, S4.9 | stage2 build completes on both backends | S6 |
| S6.4 | Artifact + diagnostic equivalence harness (stage1 vs stage2) | S6.2, S6.3 | Byte-identical artifacts (or recorded canonical projection) and identical diagnostics for the corpus; deterministic rebuild | S6 |
| S6.5 | Trusted-code report over the bootstrapped source | S6.3; Phase 40 tooling | All `trusted`/raw boundaries enumerated and justified | S6/Phase 40 |

**S6 blocker.** No stage equivalence may be claimed until S2–S5 land and the
harness exists. No `stage0/1/2` equivalence evidence exists today.

---

## 5. Validation projects

| Id | Project | Depends | Acceptance evidence | Constraint |
|---|---|---|---|---|
| V1 | Archetype ECS reference library | Phase 36/37/38/41; S2; S5; Phase 28/47 for parallel systems | `docs/projects/archetype-ecs.md` §7 (registry, migration, metadata cost, movement system end-to-end, read-only systems parallel, conflicting systems serialized, ZST tags) | **No ECS-specific compiler branches**; library-only `SystemAccess`/scheduling |
| V2 | Self-Hosted Compiler Prototype | S1–S6, Phase 42 | Front-end prototype bootstrapped through S6; stage1/stage2 equivalence; trusted-code report | No compiler feature beyond the frozen spec; any gap is a spec/library gap |

---

## 6. Sequencing and milestone mapping

| Order | Nodes | Rationale |
|---|---|---|
| 1 | S3.1, S3.2 | S3 is nearly complete and independent of the S2 blocker |
| 2 | S2.1 → S2.2 | Allocator + `RawColumn` library realization unblock every collection |
| 3 | S2.3 → S2.4 → S2.5/S2.6/S2.7 | Collection surface, gated on Phase 50 freeze |
| 4 | S5.1/S5.2 → S5.3/S5.4/S5.5 | Compiler utilities consume S2 |
| 5 | S4.1 → S4.2–S4.8 → S4.9 | FFI/OS freeze, then slices, then `std` |
| 6 | S6.1 → S6.2 → S6.3 → S6.4/S6.5 | Bootstrap after S2–S5 |
| 7 | V1 (after S2/S5), V2 (after S6) | Validation projects |

Maps to `docs/GAP_CLOSURE_PLAN.md` milestone **M4** ("S2–S6 and both validation
projects run with recorded stage equivalence"). The M4 exit condition cannot be
met while S2's public surface and S4's freeze gates are open.

---

## 7. Blockers, open decisions, and recorded gaps (ENG-1.3)

| Id | Gap | Marker | Resolution chosen | Owner / trigger |
|---|---|---|---|---|
| BLK-1 | Phase 50 public surface: prelude/protocols (P50-06 **resolved**), allocator/OOM (P50-07 **resolved at spec rev 6**; implementation residuals R1/R2/R4/R6), names/initial collection set (P50-08 **resolved**: `Map`/`Set` ship, `Deque` deferred), `core.io`/`encoding` (P50-09 **resolved at spec rev 8**; residuals R1…R6) | `SPEC-GAP: G15/S2 Phase 50 draft` | Do not invent a collection API; land the plan only | Phase 50 Design; trigger: land P50-07 implementation residuals (P50-09 no longer blocks) |
| BLK-2 | Dynamic owning sequence name/representation: `Array<T>` fixed as the v1 name (P50-06/P50-08); representation/migration vs `Vec<T>` (design-alignment §24) and the slice-producing literal (Phase 54 C3/P54-11) remain | `SPEC-GAP: G15/S2 collection identity` | Record both spellings; no source migration invented | Phase 50/S2 + Phase 54; trigger: Phase 50 freeze |
| BLK-3 | Phase 41 `RawColumn` library-source realization blocked: no `read T`/`write T` reference returns, no `write self` receiver, `get_mut`/in-place growth deferred; per-element move/drop glue owned by Phase 28 | `SPEC-GAP: G15/S2 RawColumn realization` | Keep `RawColumn` as the compiler builtin; do not wrap it as a frozen collection | Phase 41 owner + Phase 50 contract; trigger: reference-return/`write self` design |
| BLK-4 | `RawColumn<T>` is `Copyable` (`crates/ty/src/meta.rs:300`) — a non-owning handle with no drop/deallocation contract; an owning collection needs S2.1 (P50-07 now fixes the allocator/capability/OOM model; the `Copyable`-override mechanism is P50-07-R4) | `SPEC-GAP: G15/S2 ownership` | Do not build an owning collection on the non-owning handle | Phase 50 (P50-07 resolved; residual R4) |
| BLK-5 | S4 49C execution direction resolved but 49A freeze gate P49-14 open (trigger: Phase 54 freeze) | `SPEC-GAP: G15/S4 ABI freeze` | 49C stays non-normative until 49A freezes; G11 no longer blocks execution | Language/spec maintainers; trigger: Phase 54 freeze |
| BLK-6 | S6 cannot be attempted before S2–S5; no stage-equivalence evidence exists | `SPEC-GAP: G15/S6 bootstrap` | No equivalence claim; record the dependency chain | S6; trigger: S2.8/S3.3/S4.9/S5.6 |
| BLK-7 | Phase 44 foundations are not S5 | `SPEC-GAP: G15/S5 scope` | State explicitly; S5 requires the library utilities above | Phase 50/S5 |
| BLK-8 | S5.4 path handling and S4.6 filesystem overlap; ownership must be split by authority vs pure path value | `SPEC-GAP: G15/S4-S5 boundary` | Keep pure path handling in S5; FS-backed operations in S4.6 | Phase 50/51 |

No frozen phase document is changed by this sub-plan. No existing test is
weakened. No self-hosting/stage-equivalence claim is made.

---

## 8. Explicit non-goals (v1)

- Compiler special cases for collections, smart pointers, strings, FFI, or ECS.
- Mandatory libc or a Rust-style `no_std` source annotation (Phase 50 §30–31).
- A mandatory hidden global allocator, or an allocator parameter on every
  collection method (Phase 50 §22).
- C++ ABI, C variadics, aggregate-by-value C calls/returns, cross-FFI unwind
  (Phase 49 §1).
- Ambient I/O authority or `scope_path` as a capability (Phase 51 §1).
- Any stage1/stage2 equivalence claim without the S6.4 harness.

---

## 9. Change log of this sub-plan

- **2026-09-25 — created (G15).** Records the S2–S6 execution DAG, the
  per-node acceptance evidence and owners/triggers, the ENG-1.3 blocker table,
  and the feasibility-probe evidence. No phase status, revision, or frozen rule
  changed.
