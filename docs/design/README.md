# `docs/design/` — Canonical Design Documents

> **Purpose.** This directory is the single canonical home of the TypedNative
> design corpus. The raw `design/` folder was merged into this directory and
> removed; this index identifies one canonical source for each design.
>
> **Provenance.** The files marked *(imported)* below were normalized from the
> former top-level `design/` folder (line endings only, except
> `class-memory-model.md`, which carries an added wording note). The four
> `*-alignment` / `*-design` files were added by the 2026-09-17 design-alignment
> merge (moved from `docs/pending_review/`). Everything else in this directory
> originated here.
>
> **Supersession.** The alignment documents are revision-layered: where they
> conflict, the *newer* one wins. In particular `trusted-design-alignment.md`
> supersedes `unsafe` wording; `address-pinning-relocation.md` (rev 2) supersedes
> earlier address-vocabulary and introduces `FixedAddress`/`FixedAfterPin` and
> `where`/`when`/`for type`; and `structural-meta-build.md` (newest) supersedes
> `comptime` as the umbrella compile-time concept.

## Authoring new features

[Design-to-Specification Authoring Guide](AUTHORING.md) defines how to write
new Designs and feature Plans, classify open decisions, check interactions,
and decide whether a normative Specification is ready. A feature Plan is
distinct from the repository-wide `docs/IMPLEMENTATION_PLAN.md` roadmap.
Existing frozen phase documents retain their authority and change workflow.
The current cross-phase closure queue is
[`docs/GAP_CLOSURE_PLAN.md`](../GAP_CLOSURE_PLAN.md); draft feature Plans remain
Specification-readiness artifacts rather than implementation queues.

The dedicated general optimization entry point is
[Phase57](../plans/phase-57-compiler-optimizations.md), with
[implemented/experimental/rejected families and next-work gates](../status/phase-57.md).
Its revision1 draft is a consolidation, not a replacement for the canonical
semantic Designs or their owning frozen phases.

The conflict order below is a fallback for existing documents. When writing a
new artifact, identify the specific earlier decision or rule being retained,
changed, or superseded; document-level precedence alone does not establish
which individual rules changed.

## Documents

Related investigation: [Owner return slots](owned-return-slots-research.md)
retains the draft research history and dated implementation updates. The adopted
bounded private destination experiment is specified by Phase15 §5.1d; its
[current status](../status/phase-57.md) is distinct from the earlier research-only
checkpoints. The research document introduces no public owner-return ABI.

| File | Role | Provenance |
|---|---|---|
| `interfaces-inheritance-dispatch.md` | interfaces, `extends`/`implements`/`extension`, UFCS, overloads, dispatch | imported (`design_interfaces_heranca_dispatch.md`) |
| `class-memory-model.md` | frozen `class` identity/reference semantics and runtime deferral | imported (`class_memory_model_decision.md`) + §59–§60 wording note |
| `native-vector-matrix-simd.md` | native `vec`/`mat`/`simd`/`mask`, swizzles, math, alignment/repr, SIMD lowering | imported (`native_vector_matrix_simd_design.md`) |
| `generic-type-infrastructure-ecs.md` | type packs, `TypeId`/`TypeMeta`, structured attributes, relocation, `TypeInfo`/reflection, narrow unsafe/pinning, generic storage, ECS boundary | imported (`generic_type_infrastructure_ecs_design_v2.md`) |
| `design-adjust.md` | consolidated language design adjustments v0.2.1 (tie-breaker) | original |
| `native-vector-matrix-simd-roadmap.md` | planning record for Phases 30–34 | original |
| `design-alignment.md` | frozen control-flow surface (`if`/`while`/`match` parens, `match` expression/guards/`else`/`\|`), `for` patterns, `??`, `.Variant`, dot paths, type-as-receiver, metadata separation, self-hosting track | pending-review merge (2026-09-17) |
| `trusted-design-alignment.md` | replaces `unsafe {}` with `trusted` declarations + `raw_*`/`*_unchecked` + invariant-carrying types; renames Phase 40; E4001–E4009 | pending-review merge (2026-09-17) |
| `address-pinning-relocation.md` | rev 2: `Copyable`/`Movable`/`TriviallyRelocatable`/`FixedAddress`/`FixedAfterPin`/`NeedsDrop`, `Pinned<T>`/`pin`/`unpin`, `@fixed_address`/`@fixed_after_pin`, `where`/`when`/`for type`, construction lifecycle | pending-review merge (2026-09-17) |
| `structural-meta-build.md` | three-layer compile-time model: A structural (`where`/`when`/`for type`/type predicates), B `meta function` value evaluation, C `build generator`/`build input`; query/worklist architecture | pending-review merge (2026-09-17) |
| `typednative_phase_43_modules_imports_design.md` | Phase 43 design: one file = one namespace, lexical `import`, non-transitive visibility, `export`, reserved `std`; frozen as `docs/plans/phase-43-modules-imports.md` | new (2026-09-20) |
| `typednative_phase_44_build_packages_design.md` | Phase 44 design (rev 2): packages, `build.tn`, identity lattice (`PackageId`/PIID/CIID/ActionKey), `NamespaceRootTable`, workspaces, lockfile; frozen as `docs/plans/phase-44-build-packages.md` | new (2026-09-20) |
| `typednative_phase_45_globals_constants_statics_module_initialization_rev3.md` | Phase 45 design (rev 3): `const`/`let`/`static let`, `undefined` = Uninitialized, no hidden runtime init, `ConstEligible<T>`, `GlobalDeclId`/`GlobalId` + `StaticId`, `requires`/`ensures`, program-exit `NeedsDrop` contract; frozen as `docs/plans/phase-45-globals-statics-init.md` | new (2026-09-20) |
| `phase_46_union.md` | Phase 46 design (rev 2): user-defined closed enums, exhaustive `match`, one `TypedPattern` engine, leading-`.` variants, `@extraction_target`/`@must_handle`, conditional extraction; frozen as `docs/plans/phase-46-patterns-enums.md` | new (2026-09-20) |
| `typednative_async_parallel_final_design.txt` | Phase 47 design (rev 2): async suspension, structured `task_scope`/`spawn` resolution, `parallel`/`parallel for` static-DAG semantics, `sync`, reductions, safepoint cancellation, `ParallelFailure<E>` canonical ordering, `ThreadTransferable`/`ThreadShareable`, data-race-free memory model, executor/topology library boundary; frozen as `docs/plans/phase-47-async-parallel.md` | new (2026-09-20) |
| `SURFACE_DECISIONS.md` | design record: validated syntax-coherence and learning-curve decisions (S01-S12), each Proposed until accepted | original (2026-10-23) |
| `TEACHING_LAYERS.md` | teaching order: the four layers (entry, access control, structure, low level) for tutorials and docs (S12) | original (2026-10-24, from `SURFACE_DECISIONS.md` §4) |
| `backend-strategy.md` | backend policy: LLVM is the only development/gate backend; the C backend is frozen (baseline commit `6232ae16`, opt-in differential, resumption criterion) | original (2026-10-30) |
| `SURFACE_MEASUREMENTS.md` | measurements R1, R2 and S10 behind the S09-S11 decisions: counts, beginner-error table, `try` fragments | original (2026-10-24, from `SURFACE_DECISIONS.md` §5) |
| `SURFACE_PROPOSALS_2026-11.md` | design record: surface proposals S13-S26 from the `manual/` review (parameter default, class handle copy, mutability vocabulary, operators and protocols, extension activation, re-export), each Proposed, with the probes that validated them and the manual errata | original (2026-11-09) |

The former `design/spec-kit.md` was only a reference URL
(`https://github.com/github/spec-kit`) and was dropped during the merge.

## Reviewed companion and future drafts

These drafts are not additional frozen specifications. Their
provisional identifiers do not renumber the roadmap or override `docs/plans`.

| Draft | Status / integration boundary |
|---|---|
| [Archives and Cryptography](../plans/phase-63-archive-crypto.md) | Phase 63 rev 1 draft. The decision matrix covers binary I/O, bounded archives and opaque keys. [Release checks](../status/phase-63.md). |
| [Network Transport and authority](net-transport-authority-design.md) | Design record, 2026-11-29. **Not normative**; NTA-D1–D10 adopted in Phase51 rev45 and implemented. Generic Transport and monotonic operation/numeric endpoint restrictions, including UDP and dual-stack binds. Delivery distinguishes frozen and concurrent snapshots. |
| [TLS client and server](net-tls-design.md) | Design record; separate [TLS specification](../plans/net-tls-specification.md) adopted in Phase51 rev47 §2.32. **TLS implemented and Windows/Linux validated**. Explicit certificates/trust, SNI/ALPN and application verification time; pinned OpenSSL3.5.9 production integration. [Current evidence](../status/net-tls-implementation.md). |
| [Testing, timing and benchmarking](testing-timing-benchmarking-design.md) | Design draft, 2026-11-20, **not normative**. Proposes `@test`/`expect_abort`, test-only `assert`/`assert_eq`, a process-per-test native runner, `std.time` `Instant`/`Duration`, `core.mem.black_box`/`std.time.bench`, and no-GC allocation counters/`assert_no_leak`. Phase deltas: Phase 32, 51, 44 §21, 03/07/50, 18/20; no phase document changed. |
| [LSP and editor tooling](lsp-tooling.md) | Design draft, 2026-11-21, **not normative**. A compiler-side analysis API (`crates/analysis`), an LSP server in a separate `tools/` workspace and a VS Code client; v1 is diagnostics, hover, goto and rename of locals/parameters. Adds exact name spans (Phases 01/02/43), mirrors `tn check` for `import c`, and stages frontend/semantic analysis. DAP/REPL/playground are deferred to separate designs; no phase changed by this draft. |
| [Source-level debugger (DAP)](source-level-debugger.md) | Design draft, 2026-11-23, **not normative and blocked on an owner decision**. Scopes breakpoints, stepping, call stacks and variable inspection; records that the compiler emits LLVM line tables only, the link has no `-g`, and no debugger engine/interpreter exists; compares a native debugger engine, an instrumented runtime and a MIR interpreter. No phase or protocol changed. |
| [Phase 54 54-B1: owned slice, view and String](phase54-54b1-owned-slice-design.md) | Design draft, 2026-11-20, **not normative**. Splits the builtin owned `[T]` from the `Slice<T>` view (same `{ptr,len}` representation), gives `[T]` a real drop and level 2 of the no-GC mode, and adds the annotated `string -> String` conversion. Owner-approved with corrections; normative revisions: Phase 54 rev 17, Phase 03 rev 37, Phase 16 rev 15, Phase 20 rev 11, Phase 41 rev 17, Phase 45 rev 22, Phase 50 rev 110; no phase document changed by this draft. |
| [Phase 51: the OS provider](phase51-os-provider-design.md) | Design draft, 2026-11-21, **not normative**. Plans the provider increment Phase 51 leaves blocked: one blocking provider over runtime `tn_os_*` functions bracketed against the collector, environment/arguments from `argc`/`argv`, a handle-relative confined `FsRoot`/`File` (Windows verifiable here, Linux written but gated), the `FsError` domain and the process core. Verdict PARTIALLY READY: increments I1-I5 may proceed; process lifetime (OS-Q6), the project root (OS-Q1) and a Linux run are blocked. No phase document changed by this draft. || [Enums + Full Match](typednative_phase_46_user_defined_enums_full_match.md) | Companion to frozen Phase 46; includes its conditional-extraction contract. |
| [The network provider](net-provider-design.md) | Design record rev8, **not normative**. TCP/UDP/options, split, bounded DNS, Transport and authority restrictions are implemented under Phase51. Separate TLS contract adopted in rev47; TLS integration is implemented and Windows/Linux validated; [current evidence](../status/net-tls-implementation.md). [Delivery evidence and full-run limits](../status/net-transport-authority-delivery.md). |
| [Consuming tuple unpack](consuming-tuple-unpack.md) | Design draft, 2026-11-29, **not normative**. `let move (a, b) = e` consumes a whole owned tuple of `Drop` values with no `--partial-moves`; one MIR statement, ownership-provenance check, `_` as a hidden owner, LLVM only; prerequisite S0 fixes the lost `Drop` of a rebound `move` parameter. Unblocks `std.net` `into_split`. Report: `reports/Desestruturação segura de valores com Drop.md`. |
| [Closing the OS group](os-fs-process-completion-design.md) | Design draft, 2026-11-29, **not normative**. `walk`, `permissions`, `symlink`, `pipe`, `signal`, `watch` and typed `args`/`env` for the Phase 51 provider: decisions FSX-D1..D9, increments F1-F6 (F6a is `core.parse`, which the standard library lacks), open questions FSX-Q1..Q6. `pipe` depends on the consuming tuple unpack. |
| [`std.fs` ergonomics](fs-api-ergonomics-design.md) | Design revision 4, 2026-12-02. Opening intent `Mode`, explicit `Removal`, non-following `metadata`, entry-returning `read_dir`, `watch` in `Dir` and the removal of the text helpers are **adopted as Phase 51 rev 52 (§2.37)**. Open: FE-Q1, FE-Q3, FE-Q4, FE-Q6, FE-Q7 (borrowed-path inputs, fallible `Watcher.close`, helper hiding, `FileError`, batch codec). |
| [Fixed Arrays + Const Generics](typednative_phase_47_fixed_arrays_const_generics.md) | **Adopted as Phase 54** (specification draft, Revision 3): historical draft 47 survives only in the filename and is not the frozen async Phase 47. Requires array syntax/identity migration and const-parameter integration; open decisions carried with owners in its Revision 3 ledger. |
| [Generic Methods + Extensions](typednative_phase_48_generic_methods_generic_extensions.md) | Provisional 48; depends on adopted Phase 54 (const generics). Proposes activation migration in Phases 24/43 and method-level use of existing Phase 42 predicates. |
| [Generic `extends` addendum](typednative_phase_48b_generic_methods_generic_extensions.md) | Draft 48b; distinct from Phase 48 `extension`, with separate inheritance/composition constraints. |
| [FFI, Native ABI, Linkage + C Interop](typednative_phase_49_ffi_native_abi_linkage_rev2.md) | Draft Phase 49, Revision 2; 49A ABI core, 49B C translation, 49C integrated import, and 49D header generation. Public ABI and tooling decisions are resolved or explicitly carried in the feature Plan (§2); 49C execution depends on G11 generated roots. |
| [Core Standard Library](typednative_phase_50_core_standard_library.md) | Draft Design, Revision 5; proposed library/compiler boundary and S2/S5 library surface, not a frozen Phase 50. Rev 5 resolves P50-09: `core.io`/`core.encoding` + `alloc.io`/`alloc.encoding` ownership, one shared protocol surface, associated error types, and dependency graph. |
| [OS, Filesystem, I/O, and Process Library](typednative_phase_51_os_filesystem_process_library_rev5.md) | Normative Design, Revision 5 (Phase 51 MVP freeze): explicit authority, confined filesystem with a secure-root target gate, explicit `Result.map_error` error composition, one cancellation lifecycle, bounded/owned byte I/O and codecs, and process lifecycle; not a frozen Phase 51. Consumer-side aligned to Phase 50 §6.3 (`P50-09`): `alloc.io` owns `IoBuffer`/`IoBufferMut`/`IoWriteRegion`; errors use the interface-type-parameter spelling (`Reader<E>`/`DecodeCodec<E,D>`). |
| [Construction, Casts, and Runtime Type Operations](typednative_phase_52_construction_casts_runtime_type_operations_rev3.md) | Draft Design, Revision 3; construction, numeric conversion, runtime type tests, and heterogeneous storage; its implicit numeric coercion proposal conflicts with frozen Phase 03. |
| [Public ABI and Dynamic Libraries](typednative_phase_53_public_abi_dynamic_libraries_rev1.md) | Draft Design, Revision 1; separate opt-in Public ABI, projection, typed dynamic loading, and compatibility; not a frozen Phase 53. |
| [Option, Result & `try … else`](typednative_design_option_result_try_else_rev1.md) | Draft Design, Revision 1: optional/fallible values, conditional vs required extraction. **Partially adopted:** the frozen language keeps `T?` for the optional type and adopts required extraction `try expression else …`, `else (let error)`/`else return`, and the `Result.map_error` generic extension (Phases 01 rev 3 / 03 rev 14 / 24 rev 10 / 46 rev 17 / 48 rev 4); the design's `Option<T>` spelling is **not** adopted. |
| [Borrowing returns and the mutable element protocol (BLK-3)](blk-3-borrowing-returns.md) | Future proposal, not a phase. Reuses the `-> read/write T` return-access and the existing point-lifetime/same-call regions; unblocks Phase 24 §5.6.3, Phase 41 `get_mut`, `for write` over custom iterators, and ECS query views. Starts from the `Optional<write E>`/step-type question; `PackElement` stays a value (A39-08 closed). **Closed at slice 3 (2026-11-19):** the generic `Query<...Cs>` is not a v1 requirement (§12.5). |

| [Structural reflection and generation](structural-reflection-design.md) | Design, 2026-11-11 (SR-D7 landed 2026-11-14). Direction accepted by the owner (extend Layer A; no in-compiler template language); every surface is Proposed: `for field` with the projection `e.(f)`, item sets (`build input` as a countable, iterable set), item-level `when`/`for type`, and the retirement of `build generator`. Landed through Phase 55 rev 15, which changed Phase 42 (rev 23), 43 (rev 14) and 44 (rev 20). |
| [P55-11: `for field` over a bare type parameter](phase55-p55-11-deferred-domain.md) | Decision note, 2026-11-13, **closed**: what the deferred generic domain needed, with the three routes measured, and the tagged-block shape route A landed with (one HIR body per definition). Not normative - the Specification (Phase 55 rev 9, §2.1 item 7 and the P55-11 row) wins |
| [S20 same-module activation: implementation plan](s20-same-module-activation.md) | **Ready to execute** (spec: Phase 48 rev 15, Phase 50 rev 103, Phase 43 rev 16). Measured premises, six increments, fixture-to-audit-row matrix. Not normative - the Specification wins |
| [Phase 55 I1 field iteration: checking and lowering](phase55-i1-field-iteration.md) | Implementation design note, 2026-11-12, **closed**: how `for field`/`e.(f)` are checked and lowered without a pre-check AST unroll (D1 decided: the layered type map, as built; §11 records the per-iteration scope fix). Not normative - the Specification (Phase 55 rev 9) wins |
| [I2: item-level `when` and `for type`](phase55-i2-item-blocks.md) | Implementation design note, 2026-11-13, **closed**: the `when` form (the probe resolution, the shared `Checker::new` prelude and the second resolution) and the bracketed `for type` (the deep renumbering pass and the lexical replacement) are implemented as built; a type-derived domain at item position stays L9. Not normative - the Specification (Phase 55 rev 12, §2.2) wins |
| [Phase 44 §21: the executing test runner (OPEN-44-T1)](phase44-tests-runner.md) | Design note, 2026-11-17, **open for review**: one `tn test` with two modes keyed by the package (corpus mode unchanged), the suite as a `TargetKind::Test` target with a member list, build once then run in parallel (`TN_TEST_JOBS`, never serial by default), the build cached and the **result never** cached, the report shape, and the nextest relationship. Not normative - the Specification (Phase 44 rev 22, §21) wins |
| [Cancelamento real de consultas DNS](net-dns-cancellation-design.md) | Owner-approved rev1,2026-12-04; adopted Phase51 rev62 §2.47. Explicit resolve_dns* via c-ares; existing system resolution preserved. Implementation/acceptance in progress. |
| [Dates and time zones (`std.date`)](date-time-design.md) | Owner-approved 2026-12-04, **not normative** until a phase adopts it. date-fns-style module: `Timestamp`/`Date`/`DateTime`, pure functions, IANA zones embedded in the runtime (generated C tables, linked only when used), ambient `now()`/`local_zone()`. Step 5 of the text sequence. |
| [std.net async operations and readiness](net-async-events-design.md) | Owner-approved2026-12-03; implemented and Windows/Linux O0/O2 GC/no-GC verified; complete prepared-provider Windows gate passed. Phase47 rev84/Phase51 rev61 (§2.40 adopted at rev55): event park/wake, TCP/UDP/split, bounded DNS and generic TLS. |
| [Async suspension and cold tasks](async-suspension-design.md) | Owner-approved design revision2, adopted by Phase47 revisions81-83: cold Task handles, real suspension, structured same-thread joins, ownership/GC and execution effects. Implementation evidence: [async suspension](../status/async-suspension.md); the complete Windows gate and remaining known risks are recorded there. |
| [Task output access and allocator effects](async-output-access-and-allocator-effects.md) | Owner-approved supplemental decisions, adopted by Phase47 revision83 and Phase50 revision118: Task<write T> preserves external place access; allocator slots have empty suspension/application-I/O ceilings. |
| [Phase 47 increment H: failure aggregation and cancellation](phase47-h-failure-cancellation.md) | Design note, 2026-11-26, **draft for owner review**: `ParallelFailure<E>` aggregation at the join in canonical order, safepoint insertion, cancellation cleanup edges reusing the drop elaboration, the verifier items of design §52; seven owner decisions with recommendations, slices H0-H4, and the measured defect that `return` in a `parallel for` body is E9003 or a silent `continue`. | Phase 47 increment H (P47.6.11, P47.6.14) |
| [I3: item sets and `for item`](phase55-i3-item-sets.md) | Implementation design note, 2026-11-13, **OPEN (partial)**: the item set and `NAME.count` (one count table read by the checker, HIR and the const evaluator; E5506 elsewhere) are implemented; `for item`, the handle members, E5505 and the ordering rule are open, with L10/L11 recorded. Not normative - the Specification (Phase 55 rev 12, §2.3) wins |

The unsuffixed files above are the canonical sources for their feature Plans.

Feature Plans preparing future Specifications (none is a frozen phase):

| Plan | Readiness boundary |
|---|---|
| [Structural reflection feature Plan](../plans/structural-reflection-plan.md) | **Delivered** (2026-11-14, Phase 55 rev 15): I1-I4 landed - field iteration, item-level blocks, item sets (membership/order decided, M10-M13) and the `build generator` retirement (M18). |
| [LSP and editor tooling feature Plan](../plans/lsp-tooling-plan.md) | **PARTIALLY READY** (2026-11-21): F0a (spans + use index) and F0b (analysis extraction) may proceed; F1 needs F0a/F0b plus a Phase 29 revision or successor tooling Specification (T22); F2/F3 deferred. |
| [Phase 48 feature Plan](../plans/phase-48-generic-methods-extensions-plan.md) | Partially ready; P48-11 is closed by the adopted Phase 54; the Phase 24/43 activation migration (P48-12b) blocks a full freeze. |
| [Phase 49 feature Plan](../plans/phase-49-ffi-native-abi-plan.md) | Partially ready; 49A/49B OPEN decisions resolved (Phase 54/49 ledger) and 49C direction fixed, but 49C execution depends on G11 generated roots. |
| [Phase 50 feature Plan](../plans/phase-50-core-standard-library-plan.md) | Partially ready; layer graph can be drafted, while prelude/protocol names, allocator and failure semantics, and Phase 51 I/O ownership remain open. |
| [Phase 51 feature Plan](../plans/phase-51-os-filesystem-process-library-plan.md) | Partially ready (Design rev 5); authority, resource-bound provider, byte-only short I/O, explicit `ByteLimit` and owned completion buffers draft directly; the secure-root target gate (P51-16), Result/`try … else` composition (P51-15), effects/cancellation (P51-17) and process cleanup need decisions. P51-11's associated-error syntax and P51-18's layer placement are resolved by Phase 50 P50-09 (residuals P51-11-R1…R3/P51-18-R1). |
| [Phase 51 Specification](../plans/phase-51-os-filesystem-process-library.md) | **PARTIALLY READY (rev 8)**: the 51A bootstrap slice, 51B’s portable-option rules and the codec inventory (base64, hex, UTF-16LE) are landed — `utf16_le` at rev 7, where Phase 52’s 52B widening slice supplied the conversion rev 6 recorded it waiting on (§7.2), completed in both directions at rev 8 — and the ready set is traced to its covering evidence (L1–L3 recorded) (the `ProcessContext` surface, the entry rule and **E5101**); §§2–3 — explicit authority with no ambient provider, resource-bound providers, static I/O effects, byte-only short I/O with `0` as EOF, an explicit `ByteLimit`, owned completion buffers, no import-time side effect, and the consumed Phase 50 §6.3 contract — are specified and may be implemented as increment I1. 51A signatures (P51-08), 51B confinement (P51-10/P51-16), 51D process (P51-13/P51-20) and cancellation/settlement (P51-12/P51-15/P51-17) are blocked and carry **no** normative rule. The fluent `.decode(.codec)` spelling is recorded as needing a contextual-value surface the language does not have (leading-dot parses only as a pattern), so the generic constructor path is the v1 spelling. |
| [Phase 52 feature Plan](../plans/phase-52-construction-casts-runtime-type-operations-plan.md) | Partially ready; exactness/lifecycle principles can be drafted, but numeric coercion requires an explicit Phase 03 revision and several runtime-type decisions remain open. |
| [Phase 53 feature Plan](../plans/phase-53-public-abi-dynamic-libraries-plan.md) | Partially ready; ABI-domain and lifecycle principles can be drafted, while family identity, projections, descriptor format, and discovery block the wire contract. |
| [Phase 53 Specification](../plans/phase-53-public-abi-dynamic-libraries.md) | **Not started (rev 1)**: the Specification is drafted for its ready set — the **53-R5 lifecycle/evolution** rules (process-lifetime residency with no `unload()`, hot reload and safe unload excluded, an explicit lifecycle and explicit application initialization, no hidden module initialization on `import` or `load`, failure-as-data with no unwind crossing the boundary under a documented per-target panic policy, mutable public globals rejected, compile-time public constants admissible, and major-only breaking evolution with within-major resilience excluded) — while the declaration/projection/interface/loader slices (53-R1–R4) stay blocked on the Plan's OPEN rows P53-07…P53-10 and on Phase 51's hosted loader; §2.7's empty-interface rule is already landed through Phase 52 52C's **E2405**. |

The 2026-09-20 review of the enums, const-generics, and generic-extension
drafts corrected source spelling, lookup-tier precedence, object safety,
initialization/bounds examples, and predicate contracts. It did not freeze
those drafts, change compiler behavior, or renumber async. The later 48b and
49 drafts likewise remain provisional. Before adoption, update affected phase
revisions/statuses, CHANGELOG, phase index, and IMPLEMENTATION_PLAN together.
The 2026-09-25 **G14** specification gate adopted the const-generics/fixed-array
Design as **Phase 54** (Revision 3) and resolved the Phase 48/49 Plan OPEN
decisions; frozen phase documents and statuses were left unchanged.
Reexports and wildcards remain unsupported.
The 2026-09-25 **G16** design-debt pass then assigned every open row of this
registry and every open item of `docs/IMPLEMENTATION_PLAN.md` §4 a class
(adopted / v1 non-goal / deferred), an owner, and — where deferred — a concrete
trigger, in the *Design debt disposition* table below. It changed no frozen
phase requirement or status.

## Conflict resolution order

Phase documents are the most concrete specification and win over design prose:

```text
docs/plans/*            (implementation-grade specs)
  -> docs/design/structural-meta-build.md          (newest alignment layer)
  -> docs/design/typednative_phase_45_globals_constants_statics_module_initialization_rev3.md
  -> docs/design/typednative_phase_44_build_packages_design.md
  -> docs/design/typednative_phase_43_modules_imports_design.md
  -> docs/design/typednative_async_parallel_final_design.txt
  -> docs/design/phase_46_union.md
  -> docs/design/address-pinning-relocation.md     (rev 2)
  -> docs/design/trusted-design-alignment.md
  -> docs/design/design-alignment.md
  -> docs/design/interfaces-inheritance-dispatch.md
  -> docs/design/class-memory-model.md
  -> docs/design/native-vector-matrix-simd.md
  -> docs/design/generic-type-infrastructure-ecs.md
  -> docs/design/design-adjust.md
  -> docs/design/native-vector-matrix-simd-roadmap.md (planning record only)
```

The alignment documents are ordered oldest→newest by their file timestamps
(2026-09-17); newer layers supersede conflicting wording in older ones. The
same chain is declared in `docs/plans/README.md`. If a phase document must
change, that is a **spec change** (see `AGENTS.md`): record it in
`docs/plans/CHANGELOG.md`, bump the phase `**Revision:**`, and keep
`docs/plans/README.md` + `docs/IMPLEMENTATION_PLAN.md` in sync.

## Design-conformance registry

A 2026-09-16 review mapped every design section to the owning phase and
recorded the intentional differences below. "Recorded" means the owning phase
banner and/or `docs/plans/CHANGELOG.md` documents it. A 2026-09-17
design-alignment pass added the second table.

### 2026-09-17 alignment layer

| # | Decision | Where recorded |
|---|---|---|
| A1 | `if (…)`, `while (…)`, `match (…)` require parentheses; `match` is an expression with guards, `=>`, comma-terminated arms, canonical `else` fallback, and `\|` or-patterns. | `design-alignment.md`; phase-01/02/04 banners |
| A2 | `.` is the only path/member separator; no `::`; type operations use type-as-receiver (`T.typeid()`, `T.type_name()`, `T.typeinfo()`, `T.has_attr(…)`). | `design-alignment.md`; phase-35 banner (turbofish removed) |
| A3 | Structural facts are property-like (`T.Copyable`, `T.Movable`, `T.Size`, `T.Fields`, …), not `T.is_movable()`/`T.size()`. | `structural-meta-build.md`; phase-35/36 |
| A4 | Compile-time model is layered: **A** structural (`where`, `when`, `for type`, `type predicate`), **B** `meta function` (values), **C** `build input` item sets plus item-level blocks (declarations; `build generator` retired in Phase 55 rev 15). No general `comptime`. | `structural-meta-build.md`; phase-35/42 |
| A5 | `comptime for T in Pack` is renamed to `for type T of Pack`; `when` chains must end with `else`. | `address-pinning-relocation.md` §13/§45; phase-35 |
| A6 | `unsafe {}` is not part of the language; Phase 40 is **Trusted Low-Level Operations + Pinning** with `trusted function`, `raw_*`, `*_unchecked`, and invariant-carrying types (E4001–E4009). | `trusted-design-alignment.md`; phase-40 |
| A7 | Public property vocabulary is `Copyable`/`Movable`/`TriviallyRelocatable`/`FixedAddress`/`FixedAfterPin`/`NeedsDrop` with `Pinned<T>`/`pin`/`unpin` and `@fixed_address`/`@fixed_after_pin`; `AddressSensitive`/`AddressIndependent`/`Unpin` are not primary surface terms. | `address-pinning-relocation.md`; phase-36/37/40 |
| A8 | Construction, ownership move, and physical relocation are distinct; non-movable/fixed-address values are **constructed in place** (destination passing). | `address-pinning-relocation.md` §3–§6; phase-37/40 |
| A9 | Optional coalescing `??` (lazy, no truthiness) and contextual enum variant inference (`.Variant`) are frozen; `?.`, trailing closures, named/default parameters stay open/deferred. | `design-alignment.md`; phase-01/03 |
| A10 | Struct field shorthand is frozen; struct spread is restricted to all-`Copy` fields until Phase 28. | `design-alignment.md` §12–§13; phase-01 |
| A11 | Self-hosting is an explicit parallel roadmap track (S1–S6) with a Self-Hosted Compiler Prototype validation target; FFI/`extern "C"` becomes a dedicated design. | `design-alignment.md` §23–§26; `docs/IMPLEMENTATION_PLAN.md` |
| A12 | Type predicates (`type predicate Name<T> = …`) form an acyclic DAG checked at declaration resolution. | `structural-meta-build.md` §8–§10; phase-42 |

### Redesigns (implementation deviates from design prose, on purpose)

| # | Design ref | Deviation | Recorded |
|---|---|---|---|
| 1 | ECS §9 | A pack substitution is a single `Tuple` `TyId` in the pack parameter's slot; `Substitution` stays `Vec<TyId>` (no ragged `TypePack`). | phase-35 banner ("Encoding (frozen)") + CHANGELOG |
| 2 | ECS §11 | `for type T of Pack` (formerly `comptime for`) binds the type itself; access comes from `pack_access()` (0/1/2/3), not `item.type`/`item.access`. | phase-35 banner + CHANGELOG |
| 3 | ECS §8 | The access qualifier is part of **type identity** (`TyKind::PackElement`), so `Query<read T>` ≠ `Query<write T>`. Design only requires preservation. | phase-35 banner + CHANGELOG |
| 4 | ECS §14 | There is no `typemeta::<T>()` value; `TypeMeta` is a family of compile-time intrinsics (`field_count`, `field_name`, `attr_*`, …). | phase-35 §12 open decision + this registry |
| 5 | ECS §13 | `@type_guid("<uuid>")` accepts a string only (no fixed-integer form). | phase-36 §12 open decision + this registry |
| 6 | ECS §18 | `needs_drop` reflects the Phase 16 ownership predicate (`string`/function/slice or any aggregate containing one); user-defined destructors do not yet contribute. | phase-36 banner + CHANGELOG |
| 7 | ECS §22/§30 | `TypeSet<T...>`/`RawColumn<T>` and the trusted `move_range`/`relocate_range`/`drop_range` helpers exist (Phase 41, compiler-builtin realization); per-element move/drop glue and generated `drop<T>/move<T>/copy<T>` wait on Phase 28. | phase-41 banner + CHANGELOG |
| 8 | ECS §34 | `TypeInfo` is a compact tuple value `(id, size, alignment, flags)`; no `*const TypeInfo`, no `move_fn`/`drop_fn`. | phase-38 banner + CHANGELOG |
| 9 | ECS §39 | Tuple item types (`items: (Ts...)`), `let (a, b) = t`, and `for (p, v) of` destructuring are implemented; E3901 reports tuple-arity mismatches. | phase-39 banner + CHANGELOG |
| 10 | ECS §41 | `address_of` on a zero-sized value is rejected (E3903). | phase-39 banner + CHANGELOG |
| 11 | ECS §3/§4 | `ConstValue` omits `Tuple`/`Array`; unknown attributes are preserved by default (`--deny-unknown-attrs` opts into E3204). | phase-32 + CHANGELOG |
| 12 | vec §47 | Compile-time dimensions are a builtin `TypeRefKind::Const`; concrete `vec2/3/4`, `mat2/3/4` aliases are the authoritative fallback. | phase-30 + `native-vector-matrix-simd-roadmap.md` + CHANGELOG |
| 13 | vec §20 | `@repr(row_major)` is a physical transpose of `mat<R,C>`. | phase-32 + CHANGELOG |
| 14 | vec §44 | `@fast_math` is a function attribute; the C backend stays strict. | phase-33 banner + CHANGELOG |
| 15 | vec §31 | No turbofish: `simd(...)` infers its element; `simd_load(xs, i, N)` takes the lane count as a constant argument. | phase-31 banner + CHANGELOG |
| 16 | vec §13/§15 | High-level vector/matrix ops desugar at HIR (`cross`/`dot`/`transpose` become swizzles + primitive rvalues) rather than dedicated rvalues. | phase-30 §3 + CHANGELOG |
| 17 | class §4 | The initial runtime may allocate class instances with `Heap + Traced`; tracing GC is not part of `class` semantics. | `class-memory-model.md` wording note |

### Design debt disposition (G16 — every open row has an owner)

A 2026-09-25 disposition pass (gap-closure **G16**) assigned every open row below
and every open item in `docs/IMPLEMENTATION_PLAN.md` §4 exactly one class:

- **Adopted** — a named phase/spec owns the behavior; the row says whether it is
  already resolved or still open inside that owner.
- **v1 non-goal** — explicitly outside the supported v1 surface; a new feature
  Specification is required to reopen it.
- **Deferred** — a research/feature item with a named owner and a concrete
  trigger.

Classifying an item does **not** turn draft prose (`docs/design/*` drafts,
`docs/plans/*`) into a phase requirement. Adopted rows name the owning spec;
unfrozen owners stay proposals until they pass the spec-change workflow. Where
sources conflict, the conflict is recorded rather than silently resolved
(ENG-1.3).

| Design ref / item | Area | Class | Owner | Trigger / boundary |
|---|---|---|---|---|
| vec §32, §33 (assertions) | explicit alignment assertions | **Adopted** | Phase 40 (`Ptr<T>.assume_aligned`, landed) | — |
| vec §32, §33 (opcodes) | explicit aligned SIMD load/store opcodes | **Deferred** | Phase 34 | A source surface needing explicit aligned load/store beyond the inferred `@align` path (phase-34 §12). |
| vec §38 | native SIMD width selection | **Adopted (resolved)** | Phase 34 rev 3 (`simd`/`vec` `native`) | — |
| vec §48 (native/C) | by-value vector passing, matrix argument layout, C/native ABI | **Adopted** | Draft Phase 49 (49A/49B resolved; 49C on G11) | 49C execution depends on G11 generated roots. |
| vec §48 (C++), vec §50 | C++ FFI and GPU interoperability | **v1 non-goal** | Future platform/GPU specification (Phase 49 follow-up; G14/G16) | A concrete C++/GPU consumer plus a target ABI/layout design; no C++ ABI or GPU layout in v1. |
| vec §52 | target-specific intrinsics | **Deferred (research)** | Future platform-module specification (Phase 49 family; G16) | A platform-module requirement (e.g. `import platform.x86.avx2`) with explicit target-feature guards. |
| vec §56 | optimizer responsibilities (const-fold, swizzle/shuffle simplification, dead-lane elimination, load/store combining, FMA, flow devirtualization) | **Deferred** | Phase 29 (Deferred) | Performance work resumes with a named target; every optimization must preserve `read`/`write`/`move` (invariant map). |
| ECS §48 | value/function-argument pack expansion | **v1 non-goal** | Phase 35/42 (type-level expansion only) | A concrete variadic value/argument use case; no value-level expansion requirement exists. **Conflict recorded:** the registry's `ECS §48` label vs the ECS design's §48 *Typed Storage Helpers* (whose `move_range`/`relocate_range`/`drop_range` landed in Phase 41); the value-expansion item here is the type-level-only boundary. |
| ECS §56 | expanding alias analysis for ECS scheduling | **v1 non-goal (forbidden)** | Phase 23 boundary; ECS is a library (Phase 41 / Archetype project) | None — the ECS library must not push compiler-specific scheduling hooks. |
| ECS §57 | generalized effects | **Deferred (research)** | Phase 23 (`FnEffects`/`ConflictResult`, G04) + a future effects Specification | Library-level `SystemAccess` metadata proving insufficient in real programs (ECS §55–§57). |
| class §17, §3 (handle move) | explicit `move` of a class handle | **Adopted (resolved)** | Phase 25 rev 3 | — |
| class §17, §3 (alias) | handle-aware alias analysis | **Adopted (open)** | Phase 23/25 via G08 | G08 completion (points-to summaries for handles). |
| interfaces §15 | collections of interface values | **Adopted (resolved, rev 3+)** | Phase 27 (G08 storage integration remains) | G08 remainder: class/interface handle storage integration. |
| interfaces §23.9 | `overload` groups on `extension` methods | **Adopted (resolved)** | Phase 24 rev 3 | — |
| phase-30 §2 | `distance`/`reflect`/`lerp` | **Deferred** | Phase 30 open decision; library realization Phase 50 | Either a vector-builtin decision or a Phase 50 library function; no source surface today. |
| fixed-size array values | owned `[T; N]` values (canonical, S08); `Array<T,N>` alias planned with 54-B2 | **Adopted** | Phase 54 (spec draft rev 3); the Phase 45 E4502 deferral is reassigned here | Phase 54 freeze; implementation follows the freeze. |
| `Slice` covariance | subtyping/variance of `Slice<T>` | **v1 non-goal** | Phase 50/S2 + Phase 54 (P54-09, C4) | A subtyping/lifetime design preserving ownership, access, and overload determinism. |
| `??` / struct shorthand | optional coalescing; struct field shorthand | **Adopted** | `design-alignment.md` §12–§13 / A9–A10; Phase 1 surface | Implementation tracked in `IMPLEMENTATION_PLAN.md` §2.1 alignment backlog (not yet in the parser). **Conflict recorded:** the old roadmap §4 text treated these as unfrozen ("assign to a future syntax feature or explicit v1 non-goal"), while A9–A10 freeze the surface; G16 keeps the frozen surface. |
| open-ended ranges | `..`, `..=`, `..n`, `n..` | **Adopted (resolved)** | Phase 1 locked surface #3; the parser implements all open forms | — |
| C-style `for` | `for(;;)` | **v1 non-goal** | Phase 1 (`E0013` diagnostic) | A grammar decision plus a concrete need; `while`/`loop`/`for…of` cover v1. |
| iterator protocol details | built-in iteration protocol; consuming iterators | **Adopted** | Phase 24 (built-in interface); consuming iteration Phase 28 I6 + Phase 47 | Phase 47 stage gate for consuming parallel iteration (G13); `for move` needs Phase 28. |
| `managed` ordering | storage/access prefix order | **Adopted (resolved)** | Phase 1 grammar (`storage? access?`, independent prefixes) | — |
| class constructors/base init | constructor/base-initialization syntax and order | **Deferred** | Phase 25/26 open decisions | A class-constructor surface design; no constructor syntax is specified. |
| class abstract | abstract classes/methods and vtable entries | **Deferred** | Phase 26 open decisions | An abstract-surface/vtable design. |
| class `final`/`sealed` | `final`/`sealed` classes and methods | **v1 non-goal** | Phase 26 open decision / Phase 29 devirtualization | A closed-world/devirtualization requirement. |
| class downcasting/RTTI | casts between class/interface values | **Deferred** | Phase 26 out of scope / Phase 38 metadata | A runtime type-test/downcast design layered on Phase 38 `TypeInfo`/`is`. |
| class/interface variance | covariance/contravariance | **v1 non-goal** | interfaces §22; nominal `implements` model | A variance design; v1 subtyping is nominal class inheritance only. |
| class/interface ABI | stable class/interface public ABI | **Adopted** | Draft Phase 49 / Phase 53 (Public ABI) | 49A `CLayoutEligible`/`CReprEligible`; the Phase 53 wire contract remains a draft. |
| const generics / `AlignedPtr<T,N>` | const parameters; `AlignedPtr<T,N>` | **Adopted** | Phase 54 (spec draft rev 3); the Phase 40 `AlignedPtr` deferral is reassigned here | Phase 54 freeze. |
| generic methods/extensions | generic methods, method `where`, extension activation | **Adopted** | Draft Phase 48 (depends on Phase 54) | P48-12b needs Phase 24/43 revisions; method `where` feeds G10. |
| collection APIs / storage surface | library collection APIs; library-vs-builtin storage | **Adopted** | Draft Phase 50 / S2 | Phase 50 freeze; S2 dynamic collections. |
| moving GC / precise stack maps | moving GC; precise LLVM stack maps | **v1 non-goal** | Phase 18 (non-moving, conservative roots) / Phase 47 gate | A Phase 47 runtime requirement proving the non-moving/conservative model insufficient (G13). |
| `T.Variants` / snake_case aliases | enum-introspection surface; internal snake_case type-receiver aliases | **Deferred** | `T.Variants`: Phase 46 follow-up with 35/42; aliases: Phase 35/36 | An adopted enum-introspection surface (`meta.enum_*`); alias retirement with the `T.*` property migration. |
| `match` expression migration | `match` expression/guards/or-patterns vs statement desugaring | **Adopted (landed)** | Phase 46 revs 4–13 (G07) | G07 remainders are separate rows; conditional extraction landed in rev 13. |

There is no longer any pending item inside Phase 39; `distinct`, ZSTs, tuple
item types, and destructuring (in `let` and `for … of`) are all implemented.
`docs/IMPLEMENTATION_PLAN.md` §4 mirrors this disposition; the two must stay in
sync. A draft owner does not freeze the draft.

### Implementation drift to migrate (2026-09-17 alignment)

The implementation still uses some superseded surface spellings; they are
recorded here so the frozen specs and the tree can converge:

| Superseded in the tree | Frozen direction (A1–A12) | Status |
|---|---|---|
| `typeid_of(v)` / `type_name_of(v)` / `typeid::<T>()` / `size_of::<T>()` / `align_of::<T>()` (turbofish, `::`) | `T.typeid()`, `T.type_name()`, `T.size_of()`, `T.align_of()`, `T.typeinfo()`, `T.has_attr(…)`; no `::` | **Done (T0.3)** |
| `field_count::<T>()` / `field_name::<T>(i)` / `attr_*` / `is_movable::<T>()` / `is_trivially_relocatable::<T>()` | property-like `T.Fields`, `T.Attributes`, `T.Movable`, `T.TriviallyRelocatable`, … | Type/property queries and `T.Fields`-style type domains landed; `T.Attributes` uses `TypeMeta` attribute queries. **Deferred (G16):** `T.Variants` awaits an adopted enum-introspection surface (the Phase 46 enum layout landed; owner Phase 46 follow-up with Phases 35/42; trigger: surface adoption; phase-42 §13.2); the internal snake_case type-receiver aliases `T.is_movable()`/`T.is_trivially_relocatable()` still resolve (owner Phase 35/36; trigger: the `T.*` property migration; phase-36 rev 4) |
| `@address_sensitive` / `@non_movable` | `@fixed_address` / `@fixed_after_pin` | **Done (T0.3)** |
| `comptime for T in Pack` / `comptime for T in [A, B]` | `for type T of Pack` (structural unrolled iteration) | **Done (T0.2)** |
| `if cond { }` / `while cond { }` / `match value { }` without parentheses | `if (cond)`, `while (cond)`, `match (value)` | **Done (T0.1)** |
| `match` statement desugared to `if`/`else` | `match` expression with guards, `=>`, `else` fallback, `\|` or-patterns | **Done (Phase 46 revs 4–13)**; G07 remainders (`T.Variants`; conditional extraction landed rev 13) are tracked in the disposition table above |
| "narrow unsafe" / `assume_aligned` wording | `trusted function`, `raw_*`, `*_unchecked` | **Done (Phase 40)** |
| `Ptr<T>.assume_aligned(addr, N)` → `AlignedPtr<T, N>` | `Ptr<T>.assume_aligned(addr, n)` (call-site obligation; no const generics) | **Done (Phase 40, narrowed)** |
