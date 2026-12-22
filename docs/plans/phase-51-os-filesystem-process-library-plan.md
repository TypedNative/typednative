# Phase 51 Feature Plan — OS, Filesystem, I/O, and Process Library

**Status:** PARTIALLY READY for Specification drafting; Design proposal, not a frozen phase.

**Source:** `docs/design/typednative_phase_51_os_filesystem_process_library_rev5.md`, **Revision 5**, §§1–18 (rev 5 = MVP freeze: explicit error composition, secure-`FsRoot` gate, one cancellation lifecycle, contents/quick-reference).

**Role:** Feature Plan under `docs/design/AUTHORING.md`, not an implementation plan.

## 1. Scope, dependency order, and terms

Plan four Specification slices from Design §14: **51A** explicit authority, `ProcessContext`, resource-bound `IoProvider` and effects; **51B** confined filesystem paths/roots, files and one-shot helpers; **51C** byte I/O (borrowed + owned completion), positional/vectored I/O, codecs; **51D** process creation, stdio, wait/cancel/cleanup. `FileSystem` is a provider, `FsRoot` an authority/confinement root, `Dir` a scoped descendant, `File` an owned resource, and `scope_path` a build-defined location with no authority (§§3–5). These distinct roles need exact public names before freeze.

Dependencies: Phase 50 `core → alloc → std` and the fixed `core.io`/`core.encoding` + `alloc.io`/`alloc.encoding` ownership (Phase 50 §6.3, P50-09 rev 8); **the Result/extraction and `try … else` surface and `Result.map_error`** (Phases 1/3/46, generic extension in Phase 24/48 — see Design §16 and the separate Option/Result/try design); Phase 24/48 interfaces and extensions; Phase 37/40 lifecycle and trusted raw handles; Phases 42–44 build inputs/product identity; Phase 45 no import-time initialization; frozen Phase 47 task/cancellation/effects and thread legality; Phase 49 OS FFI. Fixed-array references in the source are by **feature**, not the historical “Phase 47” label, which belongs to frozen async/parallel here.

**Non-goals for v1 (Design §1.2):** ambient `IoProvider.current()`; treating paths or `scope_path` as capabilities; hidden OS access on import; a second filesystem API for project paths; `AsyncReader`/`AsyncWriter` hierarchies; transactional/durable `write_all`; universal graceful child termination; mmap/watchers/ACLs/comprehensive sandbox in the MVP; a parallel/`task_scope` replacement; a second error-conversion mechanism beyond `Result.map_error`.

## 2. Decision Matrix

All Design decisions below are proposals until adopted. A `CLOSED` row means its stated semantic direction is clear enough to draft; it does not override an older frozen rule.

| ID | Decision or question; source | State | Affected rule / closure criterion |
|---|---|---|---|
| P51-01 | Resources retain the provider/authority chosen at creation; `ProcessContext` is bootstrap-only and reusable APIs receive sliced capabilities (§§3.1–3.4, 17.1.1–2). | CLOSED | 51A-R1: no ambient provider lookup; authority captured in the owned resource; provider outlives dependents. |
| P51-02 | `scope_path` denotes location, not authority; source location is a distinct compiler constant (§4, 17.1.3/16). | CLOSED | 51A-R2: path strings never grant I/O rights. |
| P51-03 | Every portable descendant `Dir` inherits `FsRoot` confinement through symlink/reparse resolution, fail-closed (§5.2, 17.1.4–5). | CLOSED | 51B-R1: confinement is mandatory; a provider that cannot implement it must report secure-root unavailable rather than weaken the rule. |
| P51-04 | Byte-only `Reader`/`Writer` are short, exclusive cursor operations; `ReadAt`/`WriteAt` are short position-preserving operations using a shared receiver only when safe (§6, 17.1.7–9). | CLOSED | 51C-R1: count/error/EOF/partial-progress semantics and completion helpers; no spurious zero-progress on the suspending surface. |
| P51-05 | Encoding is a separate, incremental library wrapper with explicit semantic input/output domains; no mandatory `TextReader`/`TextWriter` hierarchy (§8, 17.1.13–14/26–28). | CLOSED | 51C-R2: `DecodeCodec`/`EncodeCodec`, step/status, domain markers, finalization obligation. |
| P51-06 | `task_scope` owns asynchronous I/O concurrency, structured cancellation and settlement; `parallel` is CPU-only under static suspension/opaque-I/O effects (§§9–11, 17.1.10–12/24). | CONSTRAINED | 51A/51C-R3: exact result/cancellation surface must reconcile frozen Phase 47 with Design §3.4/§10. |
| P51-07 | Process spawn requires explicit authority; structured `run` is preferred; no universal graceful signal (§13, 17.1.25/30/34). | CONSTRAINED | 51D-R1: child drop/wait/force-stop/detach and bounded capture require precise platform/failure rules. |
| P51-08 | Exact capability names/ownership (`FileSystemAuthority`, `FsScope`, `IoProvider`, environment), provider specialization, target registry and effect spelling (§17.4). | OPEN | Blocks 51A public API. Owner: Phase 51 Design + Phase 47 effects. Close with signatures, dynamic/static provider equivalence and a per-target capability table. |
| P51-21 | Project JSON/build spelling and deployable resource-base mapping for `scope_path` (§§4, 16). | OPEN | Blocks the configured path surface. Owner: Phases 42–44/51. Close with one product-relative mapping and clean/incremental/redeployment examples. |
| P51-10 | Root-confinement availability under symlinks/reparse races on each supported target (§§5.2–5.4). | CONSTRAINED | Direction fixed by P51-16; per-target availability matrix still OPEN. A lexical path check alone is insufficient. |
| P51-11 | Associated error syntax (**resolved by Phase 50 §6.3.3, P50-09**), one-shot allocation budget/OOM, codec finish/typestate, lending iteration (§§6–8). | RESOLVED (error syntax) / OPEN (residuals R1–R3) | The associated-error-syntax subject is answered by Phase 50 §6.3.3: the v1 spelling is the **interface type parameter** — `Reader<E>`, `Writer<E>`, `ReadAt<E>`, `WriteAt<E>`, `Flush<E>`, `DecodeCodec<E,D>`, `EncodeCodec<E,D>` — with canonical `IoError`/`DecodeError`/`EncodeError` composed only via `Result.map_error`; associated types stay out of scope (frozen Phase 24/27). Remaining deferred sub-points are **P51-11-R1…R3** (§2.1). Owner: Phases 50/51. |
| P51-12 | Result-bearing `task_scope`/`join_all`, fail-fast cleanup, suspension/effect rule and frozen cancellation compatibility (§§10–11). | OPEN | Blocks async variants. Owner: Phase 47/51 Specifications. Close with source-level examples and a recorded Phase 47 revision if its frozen rule changes; must agree with the §3.4 lifecycle. |
| P51-13 | Child-process drop obligation, stdio-handle transfer and cleanup timeout across OS failures (§13). | OPEN | Blocks the 51D owned-child surface. Owner: Phase 51 Design. Close with state machine, ownership and timeout/error truth table. |
| P51-14 | Provider implementation, buffering, polling backend, path-handle representation, and scheduler design (§§3–6, 9–10). | INTERNAL | Keep internal if all authority, confinement, ordering, cancellation and effects remain equivalent. |
| P51-15 | `Result<T,E>.map_error<E2>(mapper)` is the explicit residual-type composition primitive; `else return` propagates the already-transformed residual and never searches for arbitrary conversions; contextual enum constructors (`.Fs`) are valid when they satisfy the mapper type (§2.1, 17.2). | CLOSED (cross-phase) | Depends on Phase 1/3/46 `try … else` and Phase 48 generic extensions; must be frozen with them (Design §16). |
| P51-16 | Secure `FsRoot` is a security gate: a provider may advertise `Target.has_secure_fs_root == true` only after a race-resistant strategy passes the confinement conformance suite; Linux reference is root-dirfd + `openat2` `RESOLVE_BENEATH` + magic-link restriction; Windows requires handle-relative reparse-aware traversal; otherwise secure-root is unavailable, never weakened (§§5.3–5.4, 17.3). | CLOSED direction | 51B-R-sec: no `realpath`/prefix-check fallback may be presented as confinement. |
| P51-17 | One I/O lifecycle governs every pending provider operation: `Submitted → Completed | Failed`, with non-terminal `CancelRequested`; cancellation is a request that may race ordinary completion; borrows/ownership/provider leases remain valid until terminal settlement (§3.4, §10, 17.1.14/41). | CLOSED | 51A/51C-R4: no local re-definition of cancellation; Phase 47 must adopt this or amend explicitly. |
| P51-18 | `ByteLimit` makes bounded vs deliberately-unlimited growth/transfer explicit; owned completion I/O uses `IoBuffer`/`IoBufferMut` with opaque `IoWriteRegion` and trusted `commit(written)`; `Slice<T>` always means initialized values (§6.1/6.3, 17.1.9–13/37–39). **Layer placement fixed by Phase 50 §6.3.1 (P50-09):** `IoBuffer`/`IoBufferMut`/`IoWriteRegion` and the owned-buffer completion pack live in **`alloc.io`**; `core.io` owns only the allocation-free borrowed protocols; `std` providers implement the shared protocols rather than forking them. | CLOSED | 51C-R5: no fake `write Slice<u8>` over uninitialized capacity; partial-progress invariants hold on success and error; the moved layer follows `core → alloc → std` (Phase 50 E5001). |
| P51-19 | Static/dynamic dispatch boundary: non-generic `Reader`/`Writer`/`ReadAt`/`WriteAt` methods may dynamically dispatch; generic owned-buffer methods (`read_buf<B>`, `write_at_buf<B>`, …) are static-only and do not remove the interface's dynamic surface (§6.8, 17.1.18). | CLOSED | 51C-R6: no erasure/`RawIoBuffer` needed for MVP dynamic use. |
| P51-20 | `Command.output()` is bounded concurrent settlement: drain stdout/stderr concurrently under explicit limits, preserve bounded partial output on limit failure, terminate per `ProcessLifetimePolicy`, settle pipes and reap the direct child; `ManagedGroup` cleans accessible descendants without promising hostile non-escape (§§13.4–13.6, 17.1.31–34). | CLOSED direction | 51D-R2: exact state machine remains P51-13. |

### 2.1 Resolved consumer-side decision and deferred residuals (P50-09)

The Phase 50 **P50-09** resolution (spec §6.3, consumer residual **P50-09-R6**) answers the P51-11 associated-error-syntax subject and moves `IoBuffer`/`IoBufferMut`/`IoWriteRegion` out of `core.io` into `alloc.io`. This Plan revision records that consumer-side alignment only; **no Phase 51 semantic rule changed** (the interface semantics were already the shared borrowed protocols — only the layer owner moved). The remaining P51-11 sub-points stay deferred with owners/triggers:

| ID | Deferred sub-point | Owner | Trigger |
|---|---|---|---|
| P51-11-R1 | One-shot allocating helpers' budget/OOM result forms (distinguish `ByteLimit` exhaustion from `AllocError`) — Phase 50 §6.3.3 leaves the exact shape to 51B/`alloc.io` (matches P50-09-R2). | Phase 51 51B + Phase 50 I5 | 51B one-shot helpers land. |
| P51-11-R2 | Codec `finish()`/typestate obligation and `Decoder`/`Encoder` finalization (matches Phase 50 residual P50-09-R2). | Phase 51 51C + Phase 50 I5 | 51C codec adapters land. |
| P51-11-R3 | Lending/buffer-reuse iteration surface for owned completion I/O (Design §6.10). | Phase 51 51C | 51C buffer reuse lands. |
| P51-18-R1 | Concrete `IoBuffer`/`IoBufferMut` implementations and the `trusted` `IoWriteRegion` lowering / `commit(written)` proof (matches Phase 50 residual P50-09-R4). | Phase 40/50 I5 (code) | I5 lands the owned-buffer adapters. |

Frozen Phase 50 §8.4 still lists **P50-09-R6** (this consumer-side revision) as an open residual; closing it in Phase 50 is that document's spec-change decision, not a Phase 51 edit. This Plan discharges the Phase 51 half of P50-09-R6.

## 3. Rule inventory and Specification slices

| Slice | Rules required | Gate |
|---|---|---|
| 51A authority/effects | Bootstrap acquisition, capability splitting, resource-bound provider, target capabilities, effects at call sites, the §3.4 lifecycle, runtime dispatch with no ambient fallback (§§3–4, 11). | P51-08/09/12/17. |
| 51B filesystem | Path bytes/encoding, `FsRoot` confinement + security gate, `Dir` inheritance, symlink/reparse traversal, `OpenOptions` validation, file properties, open/read/write/metadata, one-shot helpers and `ByteLimit` (§§4–5, 7). | P51-10/11/16. |
| 51C byte/codec I/O | `Reader`/`Writer` and positional contracts, `ByteLimit`, owned `IoBuffer`/`IoWriteRegion` completion, exact/all completion, partial progress, vectored defaults, static/dynamic boundary, codecs + finish obligation, task-safe disjoint slices, `copy_to`/`copy_into` (§6, 8–10). | P51-11/12/18/19 plus Phase 50 ownership. |
| 51D process | Explicit spawn authority, cwd semantics, stdio transfer, manual/structured lifetime, `ProcessLifetimePolicy`, exit status, bounded capture, teardown/reap (§13). | P51-13/20 and target matrix. |

For each slice, define lookup and generic/associated-error constraints, ownership of handles and buffers, evaluation and I/O ordering, initialization/drop, sync versus potentially suspending behavior, compile-time build path versus runtime authority, and ABI/FFI boundaries for raw OS handles. A `scope_path` expression does not perform runtime I/O merely by existing.

## 4. Invalid cases and diagnostics

| Failure | Stage and subject | Required behavior |
|---|---|---|
| Path escapes `FsRoot` via `..`, symlink, reparse point, or race | runtime filesystem operation and requested path/root | Reject within the capability boundary; never return an unconstrained `Dir`. |
| Provider cannot implement race-resistant confinement | target/provider capability check | Do not advertise `has_secure_fs_root`; do not silently weaken to a prefix check. |
| `scope_path` undeclared or resource missing from product | build/configuration and source use | Diagnose the missing declared input/product mapping, not a permission failure invented at runtime. |
| `parallel` body may suspend or perform opaque I/O | effect/access analysis and offending call | Reject before execution under Phase 47's static rule. |
| Two tasks write overlapping borrowed buffers | access/lifetime analysis and conflicting borrows | Reject; a runtime index intention is not proof of disjointness. |
| Short read/write, EOF, cancellation, allocation failure, codec incomplete sequence | library operation/result and partial progress | Preserve observable progress/error and cleanup; exact result forms remain P51-11/12. |
| Spurious zero-progress read on a nonempty buffer (nonblocking surface) | library operation/result | Zero must remain unambiguous EOF on the suspending surface; a true polling API needs a distinct contract. |
| `try … else` without `else`, or an `else (let e)` on an optional with no residual payload | type checking at the extraction | Reject; residual binding is only for `Result<T,E>` (cross-phase, Phases 1/3). |
| `WriteAt` on append-mode resource | file operation | Honor the absolute offset or return `InvalidMode`; never silently append. |
| Uninitialized spare capacity exposed as a `Slice<u8>`; `IoWriteRegion.commit` outside a trusted provider | type/lowering boundary | Reject; only provider-proven written bytes advance initialized length. |
| Spawn or child capture fails; inherited pipe keeps EOF open | process API result/resource | Bound cleanup and ownership; do not leak a child or promise an unsupported graceful signal; preserve bounded partial output. |

The Specification must assign exact error variants and diagnostic codes; wording is not yet frozen. Unsupported target facilities need an explicit compile-time rejection or typed runtime error, chosen per API.

## 5. Cross-feature compatibility and migration

| Owner | Retained or proposed change |
|---|---|
| Phase 50 | Preserve the layer graph; adopt one `core.io`/`core.encoding` contract and `alloc` wrappers without compiler-only codec primitives. Ownership is fixed by Phase 50 §6.3 (P50-09): `IoBuffer`/`IoBufferMut`/`IoWriteRegion` live in `alloc.io`; `std` providers implement (never fork) the shared protocols. |
| Result / extraction / `try … else` (Phases 1/3/46) | Freeze `try expression else …`, `else (let error)`, `else return`; keep `T?` for the optional type; postfix `?` propagation is removed. |
| Phases 24/48 | Reuse protocol/extension lookup; freeze `Result.map_error` as a generic extension; associate errors and optional codec extensions explicitly. |
| Phases 37/40 | Reuse drop, ownership, raw handle and trusted conversion boundaries; `IoWriteRegion.commit` is trusted provider-only; no implicit raw-to-safe authority. |
| Phases 42–44 | `scope_path` must use declared build inputs and product identity; any new generated resource-root rule needs its owning phase revision. |
| Phase 45 | Imports have no hidden provider creation or runtime initialization. |
| Frozen Phase 47 | Compare task-scope cancellation, effect and join behavior rule by rule with Design §3.4/§10; revise frozen text via `CHANGELOG.md` before adopting a changed observable rule. |
| Phase 49 | Raw OS calls are explicit foreign boundaries; public safe wrappers validate ownership and target assumptions. Secure `FsRoot` backends may use rooted-open facilities behind `trusted`, gated by the confinement suite. |

## 6. Semantic invariants and implementation freedom

Authority is explicit and resource-bound; confinement is inherited by *every* portable descendant and fails closed under a target conformance gate; short I/O reports actual progress and zero is unambiguous EOF; `Slice<T>` is always initialized; owned completion I/O keeps the caller's buffer inaccessible until terminal settlement; cancellation is a request that may race completion; `task_scope` settles every borrowed/owned obligation and child; error-domain composition is explicit via `Result.map_error`; `parallel` stays statically non-suspending. These are observable. Provider storage, syscall sequence, buffering, scheduler and codec internals may vary only within those constraints.

## 7. Cases and counterexamples

- Accept: a resource opened through an explicit `FsRoot` stays confined after creating a child `Dir`; `read_exact` loops through short reads; two positional reads on a thread-safe handle fill provably disjoint buffers; `Array<u8>.with_capacity(N)` is handed to `read_buf` without zero-filling, and `ReadBufferError.count` preserves initialized partial input; `Command.output()` drains both pipes under limits and reaps the child; `.map_error(.Fs)` composes error domains.
- Reject: `import std.fs` grants authority; a symlink points outside a root but lexical normalization accepts it; overlapping mutable task slices are treated as disjoint; a `parallel` worker performs opaque I/O; child cleanup is skipped after capture-budget failure; a nonempty suspending read returns `0` for transient no-progress; `WriteAt` silently appends on an append handle; `try` is written without `else`.
- Boundary: target lacks race-resistant confinement (secure-root unavailable); `read_exact` encounters EOF after partial progress; codec ends with incomplete multibyte input; cancellation arrives during a blocking OS operation and races ordinary completion; a descendant directory crosses a reparse point; child holds an inherited pipe open; an allocation hits `ByteLimit` versus OOM. P51-10–13/16 must determine exact results.

## 8. Traceability, readiness, and closure order

| Design source | Plan rule | Conformance evidence | Readiness |
|---|---|---|---|
| §§3–4, 17.1.1–3/16 | 51A-R1/2 | authority/provider identity, product-path tests | PARTIAL: P51-08/09 |
| §§5, 7, 17.1.4–6, 17.3 | 51B-R1/sec | traversal, symlink/reparse, target gate, redeployment tests | BLOCKED: P51-10/11-R1/16 |
| §§6, 8, 17.1.7–9/13–14/18/26–28/37–39 | 51C-R1/2/5/6 | short I/O, limits, owned completion, codec, dispatch tests | PARTIAL: P51-11-R1…R3/19 (P51-11 error syntax + P51-18 resolved by P50-09) |
| §§2.1, 9–11, 17.1.10–12/24/41–42, 17.2 | 51A/51C-R3/R4 | error composition, disjointness, `task_scope` settlement, `parallel` rejection, cancellation races | BLOCKED: P51-12/15/17 and Phase 47 alignment |
| §13, 17.1.25/30–34 | 51D-R1/2 | spawn, stdio transfer, bounded capture, teardown/reap tests | BLOCKED: P51-13/20 |

Readiness checklist: Design trace **pass** (rev 5); advanced deferred features **pass** with explicit rejection/out-of-scope boundaries; syntax/names **blocked** P51-08/09; ownership/effects/cancellation **blocked P51-11-R1…R3/12/17** (the P51-11 associated-error syntax is resolved by P50-09); cross-phase conflict **blocked** Phase 47 and the Result/`try … else` freeze (the Phase 50 I/O-ownership conflict is resolved by P50-09); invalid cases and boundary probes **partial**; independent-author agreement **blocked** for confinement, cancellation, error composition and child lifetime.

**PARTIALLY READY.** Draft the principles of explicit authority, no ambient provider, byte-only short I/O, explicit `ByteLimit`, owned completion buffers, and no hidden import side effect. Close P51-08 → P51-21/10/16 → P51-11-R1…R3/12/13 (P51-11's associated-error syntax and P51-18's layer placement are already resolved by Phase 50 P50-09), freeze the Result/`try … else`/`map_error` surface with Phases 1/3/46/48, record any frozen-phase amendments, and freeze 51A–D independently only when their own blockers and target tests are resolved.

## 9. Revision-5 change record

rev 5 hardens the design without adding a backend family (Design §18.3):

| Area | Change | Plan effect |
|---|---|---|
| Error composition | `Result.map_error` + contextual constructors; no hidden conversion; `else return` propagates the transformed residual | New P51-15; Phase 1/3/46/48 dependency; cross-phase row. |
| Secure confinement | `FsRoot` becomes a target security gate with a conformance suite and explicit "unavailable" outcome | P51-03/10 upgraded; new P51-16; invalid-case row. |
| Cancellation | One normative lifecycle; cancellation is a request racing completion; terminal settlement before reuse | New P51-17; 51A/51C-R4; Phase 47 reconciliation. |
| Buffers/limits | `ByteLimit`, `IoBuffer`/`IoBufferMut`/`IoWriteRegion`, partial-progress invariants | New P51-18; 51C-R5. |
| Dispatch | Non-generic base methods dynamic; generic owned-buffer methods static | New P51-19; 51C-R6. |
| Process output | Bounded concurrent `output()`, lifetime policy, teardown/reap | New P51-20; 51D-R2. |

## 10. Consumer-side alignment record (Phase 50 P50-09)

This feature Plan was revised docs-only to align with the resolved **Phase 50 §6.3** surface (`P50-09`, recorded as consumer residual **P50-09-R6**); no Phase 51 semantic rule changed.

- **P51-11.** The associated-error-syntax subject is resolved by Phase 50 §6.3.3: the v1 spelling is the interface type parameter (`Reader<E>`/`Writer<E>`/`ReadAt<E>`/`WriteAt<E>`/`Flush<E>`/`DecodeCodec<E,D>`/`EncodeCodec<E,D>`), with canonical `IoError`/`DecodeError`/`EncodeError` composed only via `Result.map_error`. The remaining sub-points are deferred as **P51-11-R1…R3** (§2.1).
- **P51-18 → layer move.** `IoBuffer`/`IoBufferMut`/`IoWriteRegion` (and the owned-buffer completion pack) belong to **`alloc.io`**; `core.io`/`core.encoding` own only the allocation-free borrowed protocols/codecs; `std` providers implement the shared protocols rather than forking (Phase 50 §6.3.1/§6.3.5).
- **Design.** `docs/design/typednative_phase_51_os_filesystem_process_library_rev5.md` §2 module listing updated to the moved layer; §2.1/§6 record the interface-type-parameter error spelling.

Phase 51 remains a **feature Plan/Design, not a frozen spec**; the updated Plan is still PARTIALLY READY.
