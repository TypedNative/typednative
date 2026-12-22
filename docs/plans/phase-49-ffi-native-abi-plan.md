# Phase 49 Feature Plan — FFI, Native ABI, Linkage, and C Interop

**Status:** PARTIALLY READY for Specification drafting; not a frozen phase.  
**Source:** `docs/design/typednative_phase_49_ffi_native_abi_linkage_rev2.md`, Draft Design Revision 2.\
**Plan role:** Rule inventory and decision gate under `docs/design/AUTHORING.md`, not an implementation task list or normative Specification.

## 1. Scope, dependency order, and non-goals

Phase 49 has four ordered surfaces (Design §2): **49A** defines ABI domains, foreign boundaries, layout/position predicates, linkage, native compatibility, and effects; **49B** translates C headers through a C frontend and `ForeignDecl IR`; **49C** integrates strict C import with Layer C `GeneratedNamespace`; **49D** generates C headers through the same 49A validator. 49B–D cannot weaken or bypass 49A. Specify semantics and public tooling behavior first; choose compiler structures only where their effects are observable.

Relevant frozen owners are Phases 07 (backend ABI), 37 (relocation/drop), 40 (raw pointers/trust), 42 (Layer C), 43 (source visibility), 44 (physical compilation identity/build graph), 45 (globals), and 47 (async/parallel). The fixed-array/const-generics draft is now the adopted **Phase 54** specification draft; fixed-array field rules consume its adopted layout/identity contract. Phase 48's generic method/extension proposal does not create linker-level generic symbols. **49C additionally depends on G11** (finalized namespace roots wired into Phase 43 discovery and generated-root spelling); that wiring is realized as of rev 5 (49C Partial), with the frozen cross-phase revision text left to P49-14.

**Non-goals:** C++ ABI, C variadics, C unions/bitfields in importer v1, aggregate-by-value C parameters, direct aggregate C returns, automatic ABI for TypedNative dynamic types, closure ABI, generic linker symbols, inferred foreign ownership/lifetimes, cross-FFI unwind, and a runtime dynamic-loader API (Design §85). Anonymous C structs and best-effort translation need explicit v1 scope decisions below. Do not call the whole phase ready merely because 49A's narrow C subset is draftable.

## 2. Decision Matrix

The Design's §87 lists **proposed** decisions to freeze. The target classifications below do not make this draft normative. A full phase Specification requires explicit adoption and the cross-phase changes in §89.

| ID | Proposed decision and source | Target class | Current gate / prospective rule |
|---|---|---|---|
| P49-01 | Internal, Native, and C ABI are distinct; compatibility depends on target and parameter/return position (§§4–8, 87.1–5). | CLOSED | Specify an explicit ABI boundary and narrow C v1 direct-value set. |
| P49-02 | `extern(C)` import/definition has a foreign trust boundary; `trusted` remains for explicit unprovable TypedNative assumptions (§§9–18, 87.6–7). | CLOSED | Define inbound validity, outbound calls, ownership non-inference, callback and no-unwind behavior. |
| P49-03 | Linker symbol, TypedNative declaration identity, module `export`, and ABI are separate (§§19–20, 87.8–10). | CLOSED | Default symbol name is defined; override spelling `@symbol("…")` and the no-default-linker-export direction are resolved in the ledger (P49-10a/b). |
| P49-04 | `@repr(C)` governs memory layout, not by-value calls or ownership; eligibility and inbound validity are distinct (§§21–30, 87.11–18). | CLOSED | `Copyable` is not required for `CReprEligible`, and `bool`/`char` are rejected in C v1 (P49-10e/f). |
| P49-05 | Function-pointer ABI identity, foreign globals/effects, no unwind, concrete external symbols (§§31–36, 41–42, 87.20–22, 26–28). | CLOSED | Define source rejection and observable failure behavior without assuming foreign code is race-free. |
| P49-06 | `NativeAbiEpoch` and ABI-relevant `NativeAbiKey` gate `extern(native)` compatibility (§§37–40, 87.23–25). | CLOSED | Exact key fields fixed by P49-10d; narrow native type set by P49-10c; no public native compatibility promise beyond that v1 set. |
| P49-07 | 49B uses C frontend/Clang AST -> `ForeignDecl IR` -> validated TypedNative declarations; opaque/incomplete records are indirect-only (§§44–56, 87.29–33). | CLOSED | Compiler representation is INTERNAL; supported translation set and strict failures are observable. |
| P49-08 | `import c "header.h" as name` requests a Layer C-generated namespace via Phase 44 product/root identity (§§57–68, 87.34–39). | CLOSED | Its generation, dependency tracking, and transactional guarantees are defined; the same-build discovery order and provider spelling are resolved in P49-16 (G11 wiring realized rev 5). |
| P49-09 | 49D validates declarations with 49A rules before C header generation (§§69–72, 87.40). | CLOSED | Specify target-correct signatures and rejection of ineligible declarations. |
| P49-10 | Native export control, `@symbol` spelling, native rich types, `NativeAbiKey` fields, `Copyable` relation, `bool`/`char` mapping (§88). | **CLOSED (G14)** | Each resolved in the ledger below as P49-10a–f: no default linker export; `@symbol("…")`; narrow native type set; fixed `NativeAbiKey`; `Copyable` not required; `bool`/`char` rejected in C v1. The no-default-export spelling remains an explicit 49A open detail. |
| P49-11 | Anonymous structs, best-effort `translate-c`, and strict translation reachability (§§47, 53–56, 88). | **CLOSED (G14)** | Ledger P49-11a/b: strict mode binds selected declarations plus required types; unsupported unused declarations do not fail; anonymous structs and best-effort mode are v1 non-goals; 49C remains strict. |
| P49-12 | Future union/bitfield representation, aggregate classifier, ownership annotations, narrow effects, dynamic loading (§§51–52, 85, 88). | DEFERRED | Current v1 rejects these forms or uses opaque effects/explicit wrappers. |
| P49-13 | Internal ABI lowering, Clang integration mechanism, `ForeignDecl IR` storage, cache implementation (§§4.1, 45–46, 59–60). | INTERNAL | Preserve ABI and generator results, not one data structure or frontend embedding strategy. |
| P49-14 | Adopting Design §87 and aligning frozen phases (§89). | **OPEN (bounded freeze gate)** | Adoption direction resolved by the G14 ledger; the freeze itself (Design §87 adoption + the Phase 07/37/40/42/43/44/45/47/54 revisions in §89) is the Phase 49 specification-phase execution. Owner: language/spec maintainers; trigger: the Phase 54 freeze. Until then Phase 49 stays a draft. |
| P49-15 | Supported v1 `TargetAbi` set and exact C type/position/direction table (§§5–7, 13, 29–31). | **CLOSED (G14)** | Ledger P49-15: v1 supports the two host-aligned x86-64 profiles; other targets get a defined diagnostic; direct classes are scalars, `Ptr<T>`, and compatible `extern(C)` function pointers; aggregates by value rejected; inbound callbacks nullable raw values. The full table is completed in the 49A specification. |
| P49-16 | Same-build `import c` generation/discovery order and canonical generated-root provider (§§57–68; Phases 42–44). | **RESOLVED; execution realized (rev 5)** | Ledger P49-16: a restricted pre-discovery generation stage feeds generated roots to Phase 43 discovery before `ModuleGraph` freeze; canonical provider is `GeneratedSource(ProductId)`; failure/cycles/collisions deterministic. **G11 wiring realized** as of rev 5 (49C Partial, §12.2 I4); the frozen cross-phase revision text stays with P49-14. |

Do not use `IMPLEMENTATION-DEFINED` or `UNSPECIFIED` for an omitted ABI mapping. Target-specific C ABI variation is constrained by the selected `TargetAbi`, not an unrecorded compiler choice.

### Decision ledger (resolved by G14)

Each row was a maintainer question in Revision 2. G14 resolves the v1 direction
in this Plan's dependency order; every resolution that would change a frozen
phase is still carried out as a separate spec change (P49-14). **49C's G11
generated-root wiring is realized as of rev 5** (49C Partial); the frozen
cross-phase revision text remains P49-14.

| ID | Exact question and known choices | G14 disposition | Decision / evidence, owner |
|---|---|---|---|
| P49-10a | Does a bodyful `extern(native)` definition export a linker symbol by default, or is separate linkage control required? How does this differ from module `export`? | **RESOLVED (direction); spelling open** | A bodyful `extern(native)` definition is **not** linker-visible by default; module `export` stays source visibility only. An explicit export control is required; its exact spelling is an explicit 49A open detail (owner language/spec maintainers). Evidence: source and linker tests for local/exported/duplicate/missing symbols. |
| P49-10b | Is `@symbol("...")` the final direction-neutral override, or is another spelling chosen? | **RESOLVED** | Adopt `@symbol("…")` as the direction-neutral linker-name override (Design §87.9). Evidence: 49B/49D round-trip name tests. |
| P49-10c | Which exact concrete types may cross `extern(native)` v1, and is compatibility limited to one compiler/toolchain ABI or shared across independent implementations? | **RESOLVED (narrow v1)** | v1 admits integer/float scalars, `Ptr<T>`, and `extern(native)` function pointers; `Slice`/`String`/`bool`/`char` and aggregates cross only by pointer or an explicit wrapper. Compatibility is limited to one epoch/toolchain contract (Design §§37–41). Evidence: accepted/rejected signature matrix across artifacts. |
| P49-10d | Which exact inputs form `NativeAbiKey`, where is the key carried, when is it checked, and what happens when metadata is absent? | **RESOLVED** | `NativeAbiKey = { TargetAbi, NativeAbiEpoch, DataLayoutClass, ABI-relevant feature set }`, carried in artifact metadata, checked at link/compatibility **before execution**; absent or mismatched key is a hard rejection. Full `CompilationInstanceId` equality is not substituted (§40). |
| P49-10e | Does raw C-record eligibility require `Copyable`, or only layout/relocation/no-drop? Distinguish layout, storage, foreign copying, by-value calls, and inbound validity. | **RESOLVED** | No. `CReprEligible<T> = CLayoutEligible ∧ TriviallyRelocatable ∧ !NeedsDrop ∧ !FixedAddress`; `Copyable` is not required. By-value calls stay rejected regardless (§§21–25). Boundary test: a non-`Copyable`, trivially relocatable, no-drop field. |
| P49-10f | Are TypedNative `bool` and `char` rejected directly in C v1 or given exact target-specific mappings and inbound validity checks? | **RESOLVED (reject in v1)** | Direct `bool`/`char` are rejected at the C v1 boundary; bindings use explicit target-correct `c_*` scalar aliases plus explicit conversion. Exact mappings are a future extension. Evidence: both directions plus invalid foreign bit patterns. |
| P49-11a | Does strict translation inspect every transitive header declaration, only selected declarations, or selected declarations plus the types they require? | **RESOLVED** | Strict mode examines the primary header plus the declarations selected for binding **and the types they require transitively**. Unsupported **unused** transitive declarations do not fail; an unsupported declaration **required** by a selected binding fails deterministically. Owner 49B. |
| P49-11b | Are anonymous C structs explicitly unsupported in v1 or assigned stable generated identity/layout? Is best-effort `translate-c` omitted or defined separately from always-strict 49C? | **RESOLVED (v1 non-goal)** | Anonymous C structs are explicitly unsupported in v1 (precise diagnostic + named-wrapper recommendation). The `--allow-unsupported` best-effort mode is deferred out of v1; integrated 49C stays strict. Evidence: one anonymous record and one unsupported declaration, each used/unused. |
| P49-15 | Which targets are supported in v1, and for each target which scalar, pointer, enum, function-pointer, global, parameter, and return positions are valid? Can an arbitrary C function pointer be null on inbound entry? | **RESOLVED (narrow v1)** | v1 supports the two host-aligned x86-64 profiles (`x86_64-pc-windows-msvc`, `x86_64-unknown-linux-gnu`); other targets get a defined unsupported-target diagnostic. Direct classes: integer/float scalars, `Ptr<T>`, compatible `extern(C)` function pointers; aggregate by value rejected; inbound `extern(C)` function-pointer values are nullable raw values whose invocation is a wrapper obligation. The full target-by-type-by-position-by-direction table is completed in the 49A specification (owner 49A). |
| P49-16 | Does `import c` run a restricted pre-discovery provider before `ModuleGraph` freezes, or is another staged import model chosen? How are product identity, stale roots, cycles, collisions, and failed generation handled? Is the canonical provider `GeneratedSource(ProductId)` or a revised form? | **RESOLVED; execution realized (rev 5)** | A restricted pre-discovery stage generates `import c` roots **before** `ModuleGraph` freeze and feeds them through the Phase 44 namespace-root provider, whose canonical spelling is **`GeneratedSource(ProductId)`** (Design §59's `Generated(ProductId)` is reconciled to it). Failure/cycles/collisions are deterministic and generation is transactional; clean/incremental results are equivalent. **G11 wiring realized** as of rev 5: finalized roots are fed into Phase 43 discovery + generated-root spelling. Only the E4210/E4424 generated-import cycle surface is deferred (unreachable from the bounded 49B frontend). Owner: G11 + Phases 42/43/44 + G14. |

The remaining §88 topics (future union/bitfield representations, aggregate classifier, ownership annotations, narrow effects, and dynamic loading) stay `DEFERRED` because v1 already rejects them or uses opaque effects. The adopted **Phase 54** fixed-array feature blocks only fixed-array-specific layout and translation rules; refer to Phase 54 rather than the historical “Phase 47” draft number.

## 3. Specification work packages and rule inventory

| Order | Section to specify | Required semantic/observable contract |
|---|---|---|
| 49A.1 | ABI syntax and identity | Grammar and validity of `extern(ABI)`, bodyless imports vs bodyful definitions, `@repr(C)`, `@opaque`, symbol overrides, function-pointer ABI, foreign globals, and source `export` vs linker export. Define collisions, missing symbols, unsupported ABI names and generic extern rejection (§§8, 19–21, 31, 33, 41–42). P49-10a/c resolved (no default linker export; `@symbol("…")`); only the explicit export-control spelling remains open. |
| 49A.2 | C layout and call compatibility | Define `CLayoutEligible<T, TargetAbi>`, `CReprEligible`, `CAbiCompatible<T, Position, TargetAbi>`, `CInboundValid`, and a target-by-type-by-position-by-direction table. Keep C layout, foreign copying, direct calls, and inbound validity separate. Specify scalar/pointer/function-pointer/enum boundaries, fixed-array fields, and prohibited aggregate-by-value calls (§§5–7, 13, 21–31). P49-10e/f and P49-15 resolved; the full table is completed here. |
| 49A.3 | Boundary semantics and diagnostics | Define inbound/outbound calls, raw `Ptr<T>` vs `NonNull<T>`, nullable foreign callback values, no inferred ownership, explicit wrapper obligations, no unwind, foreign global identity/effects, and where failure is diagnosed (§§9–18, 31–36, 83–84). P49-15 resolved: inbound callbacks are nullable raw values. |
| 49A.4 | Native ABI compatibility | Define versioned epoch, exact ABI-relevant key projection, allowed signature types, artifact metadata and absent-key behavior, physical vs nominal identity, match/mismatch timing, link symbols, and target/configuration effects (§§37–43). P49-10a/c/d and P49-15 resolved: fixed key, narrow type set, default-local export. |
| 49B | C translation | Define CLI inputs/output, declaration-selection/reachability rule, supported mapping, exact treatment of incomplete records and `CompleteLayout<T>`, strict diagnostics for unions, bitfields, variadics, C++, unrepresentable macros and anonymous structs, and target-correct C integer aliases (§§44–56). Generated output passes 49A validation. P49-11a/b and P49-15 resolved: selected-plus-required reachability; anonymous structs/best-effort are v1 non-goals. |
| 49C | Integrated C import | Define `import c` grammar and generated namespace identity; **first** resolve when generation makes a root visible relative to Phase 43 discovery/graph freeze. Then define declared capabilities, observed transitive includes, target/defines/flags/tool identity, cache invalidation, transactional failure, cycles/collisions, and backend independence (§§57–68). Reuse Layer C/Phase 44 identity. **G11 wiring realized (rev 5)**: finalized namespace roots are wired into Phase 43 discovery + generated-root spelling (`GeneratedSource(ProductId)`); the frozen cross-phase revision text stays with P49-14. |
| 49D | C header generation | Define selected declaration set, target-specific C spelling, symbol propagation, opaque forward declarations, validation symmetry with 49A, and failure for ineligible declarations (§§69–72). Draftable from the resolved 49A rules; recheck against the completed 49A table. |
| Final | Diagnostics and conformance | For each section, specify failure condition, stage, primary subject, required contextual information, and positive/negative/boundary cases (§§83, 86). Do not freeze prose unless compatibility requires it. |

Compile-time rules are material: ABI eligibility, layout, import generation, and native-key validation must be resolved before code generation or link completion as appropriate. The Specification must identify the earliest observable failure stage and whether an invalid/missing native key is rejected during compilation or before the link succeeds. Runtime rules include foreign calls/callbacks, raw pointer validity, and no unwind. Ownership transfer is **not inferred**. `read`/`write`/`move` on a pointer binding do not imply C pointee qualifiers (§18). Scheduling is **Not applicable** to the importer itself, but foreign calls/globals contribute opaque effects to async/parallel analyses (§82).

## 4. Semantic invariants and implementation freedom

- A memory-compatible `@repr(C)` record is not automatically safe as a C by-value parameter or return (§§21–25).
- Foreign input cannot directly manufacture stronger TypedNative invariants such as `NonNull<T>` (§§13–15, 84).
- Raw foreign records do not acquire TypedNative ownership, move, or drop behavior (§§16–17, 74, 84).
- Native ABI mismatch is rejected before execution; nominal declaration identity does not change merely because the physical ABI epoch does (§§38–40, 77).
- Module `export` and linker visibility remain independent (§20).
- A generated C namespace is committed only after successful Layer C generation; observed includes and effective toolchain changes invalidate stale results (§§59–66).
- Translation and header generation cannot bypass the 49A ABI validator (§§44–46, 69–72).
- Foreign calls and globals remain conservatively opaque to effect/race analysis absent a future explicit contract (§§34–35, 82).
- A same-build `import c` cannot resolve against a stale, failed, or as-yet-unavailable product. Its visibility point relative to `ModuleGraph` freeze remains P49-16, not an implementation detail.

Internal ABI lowering, Clang process vs embedded frontend, storage of `ForeignDecl IR`, cache layout, and backend-specific code emission remain implementation choices if they yield the same defined results. An example C header spelling in Design §71 is illustrative until a target-specific mapping is frozen.

## 5. Invalid cases and diagnostic requirements

| Condition | Stage / subject | Required information |
|---|---|---|
| Ineligible direct C parameter/return or aggregate by value | Type/ABI validation; parameter or return | Type, position, target reason, possible pointer-wrapper route (§§5–7, 83). |
| `NeedsDrop` or invalid nested field in `@repr(C)` | Type/layout validation; field | Path to offending field and violated predicate (§§23–25, 83). |
| `NonNull<T>` or invariant-bearing inbound value | ABI validation; inbound parameter/result | Why arbitrary C bits are insufficient; use `Ptr<T>` plus explicit validation (§§13–15, 83). |
| Opaque type used by value, in an array, or as direct field | Type/layout validation; use site | Incomplete layout and permitted indirection (§§48–50, 83). |
| Union, bitfield, variadic, or unsupported macro in strict translation | Translation; C declaration | Unsupported construct and source location; never emit an approximate binding (§§51–56, 83). |
| Native ABI key mismatch | Link/compatibility validation before execution; consumer/provider pair | Epoch and other mismatching ABI-relevant fields (§§38–40, 83). |
| Native ABI key metadata absent or target unsupported | Compile/link validation; referenced artifact or target | Required metadata/profile and the rejected boundary (P49-10d/P49-15). |
| Integrated import fails or reads undeclared inputs | Layer C build analysis/execution; import/product | Cause and dependency; no partially visible namespace (§§61–65). |
| Generated import forms a dependency cycle or root-name collision | Generation/discovery; import and conflicting products | Cycle chain or both root origins; no order-dependent resolution (P49-16). |
| Direct inbound callback value lacks the required validity guarantee | ABI validation; inbound parameter/return | Nullable or otherwise invalid representation and the required raw/wrapper form (P49-15). |
| Generic direct external symbol, unresolved const parameter, or duplicate linker name | Declaration/link validation; symbol | Concrete wrapper requirement or collision context (§§19, 41–42). |

The future Specification must assign diagnostic codes consistently with existing ranges; this Plan does not invent them.

## 6. Cross-feature compatibility and migration

| Owner | Required alignment before freeze |
|---|---|
| Phase 07 | Treat prior backend calling/lowering choices as Internal ABI unless deliberately promoted (§73). |
| Phase 37 | Do not export relocation/drop glue implicitly through raw FFI (§74). |
| Phase 40 | Preserve raw `Ptr<T>`, stronger `NonNull<T>`, and localized `trusted` assumptions; `extern(C)` is the boundary, not a new `unsafe` block (§75). |
| Phase 42 | Integrated C import is Layer C with declared capability and transactional generation (§§59–65, 81). Its current generation occurs after graph discovery; P49-16 resolves a narrow pre-discovery provider stage without granting arbitrary generators authority to add graph edges. |
| Phase 43 | Keep source import/export visibility distinct from linker identity (§76). The pre-P49-16 order froze `ModuleGraph` before Layer C and prohibited generators from adding roots/imports; P49-16 adopts same-build generated roots, and its discovery-boundary wiring is realized as of rev 5 (`with_generated_root`; bare alias → `<alias>.tn`), with the frozen revision text carried **with G11**/P49-14. |
| Phase 44 | Add ABI epoch to physical compilation identity, define `NativeAbiKey` projection, reuse `ActionKey`, `ProductId`, and generated-root validity (§§39–40, 59–60, 77). G14 fixes the canonical provider spelling to `GeneratedSource(ProductId)` (the Design's `Generated(ProductId)` is reconciled to it); generated-root consumption by Phase 43 is realized as of rev 5 (the former G11-blocked piece). |
| Phase 45 | Foreign globals have external storage and no TypedNative initialization/drop (§78). |
| Frozen async Phase 47 | Apply opaque effects to foreign calls/globals (§82); do not confuse this with the adopted **Phase 54** fixed-array feature. |
| Phase 54 (fixed arrays / const generics) | Layout/identity rules adopted in its Revision 3; fixed-array C fields follow 49A `CLayoutEligible`/`CReprEligible`; direct aggregate calls remain rejected (§79). |
| Phase 48 draft | Generic methods/extensions are not generic external symbols (§80). |

Before freezing, record each affected frozen-phase change in `docs/plans/CHANGELOG.md`, bump its revision/status banners, and synchronize `docs/plans/README.md` and `docs/IMPLEMENTATION_PLAN.md` per `AGENTS.md`. This Plan does not perform those spec changes.

## 7. Conformance scenarios and counterexamples

| Scenario | Expected boundary | Source |
|---|---|---|
| Scalar `extern(C)` import vs pointer parameter | Accepted when types are target/position compatible; no inferred ownership. | §§5–8, 16 |
| `@repr(C) struct` with `NeedsDrop` field | Rejected even if physical layout can be computed. | §§23–25 |
| Fixed array as a field vs the same aggregate passed directly to C | Field may be layout-eligible; direct by-value call is rejected in v1. | §§6–7, 26 |
| C returns null raw pointer; TypedNative receives `Ptr<T>` vs `NonNull<T>` | Raw pointer permitted; direct stronger invariant rejected. | §§13–15 |
| Incomplete `sqlite3` through `Ptr<sqlite3>` vs by-value local/field | Indirect use permitted; complete-layout operations rejected. | §§48–50 |
| C union/bitfield or variadic function in strict translation | Precise rejection, no silent approximation. | §§51–56 |
| Header includes `config.h`; file/target/define/toolchain changes | Generated namespace invalidates through Layer C action/dependency identity. | §§62–66 |
| C importer fails after generating some declarations | No partial namespace becomes visible. | §63 |
| `import c` names a root generated in this build | Resolution succeeds only after the chosen P49-16 visibility stage; a stale product is never used. | §§57–66; Phases 42–44 |
| Two generated roots claim one import name, or provider/import dependencies cycle | Deterministic collision/cycle diagnostic, never order-dependent winner. | P49-16; Phase 44 generated-root validity |
| Unsupported declaration appears only in a transitive include | Outcome follows the explicit P49-11a selection/reachability rule; a required unsupported type cannot be silently dropped. | §§47, 56 |
| C supplies a null callback pointer | Rejected or represented in a nullable raw form according to the P49-15 inbound table; never materialized as a stronger unchecked value. | §§13, 31–32 |
| Consumer/provider have different `NativeAbiKey` | Hard compatibility error before runtime. | §§38–40 |
| Native library lacks required key metadata | Defined hard rejection or explicitly scoped unsupported case, according to P49-10d. | §§38–40 |
| Header generation sees `Slice<u8>` direct C parameter | Reject via 49A validator; no invented C representation. | §70 |

Counterexample to reject: if `@repr(C)` alone makes one backend accept aggregate-by-value while another rejects it, memory layout has been confused with calling ABI. Another: a generated namespace that remains visible after an included header changes violates Layer C invalidation. For Native ABI, two artifacts with matching epochs but incompatible key fields are now rejected by the resolved P49-10d `NativeAbiKey`.

## 8. Traceability and readiness

| Design decision | Plan requirement | Prospective Specification rule | Conformance scenario |
|---|---|---|---|
| §§4–7 / §87.1–5 | P49-01, 49A.1–2 | Distinct ABI domains and target/position compatibility. | Scalar, pointer, aggregate boundary. |
| §§21–25 / §87.11–18 | P49-04, 49A.2 | Separate layout, repr, call, and inbound predicates. | `NeedsDrop`, fixed-array field, `NonNull<T>`. |
| §§38–40 / §87.23–25 | P49-06, 49A.4 | Native key match required before execution. | Epoch/key mismatch. |
| §§59–66 / §87.34–39 | P49-08, 49C | Layer C generation identity, dependencies, transactional result. | Include/target invalidation and failed import. |
| §§57–68 plus frozen Phases 42–44 | P49-16, 49C | A generated C namespace becomes visible at one defined stage without bypassing graph/capability rules; provider identity is canonical. | Same-build import, stale root, collision, and cycle. |
| §§5–7, 13, 29–32 | P49-15, 49A.2/3 | A complete target/type/position/direction table governs direct C values and inbound validity. | Target profile and null callback. |
| §§69–72 / §87.40 | P49-09, 49D | Header output must pass 49A ABI validation. | `Slice<u8>` rejection. |

**Readiness by section:**

| Section | Result | What may proceed / what blocks normative text |
|---|---|---|
| 49A C boundary principles | READY | ABI separation, no ownership inference, opaque effects, no unwind, and aggregate-by-value rejection are settled; P49-10e/f and P49-15 resolved. The target-by-type-by-position-by-direction table is completed as 49A normative text. |
| 49A Native ABI | READY (narrow v1) | P49-10a/c/d and P49-15 resolved: default-local export, narrow type set, fixed `NativeAbiKey`, host-aligned targets. The explicit export-control spelling remains the one open 49A detail. |
| 49B C translation | READY | P49-11a/b and P49-15 resolved: selected-plus-required reachability; anonymous structs/best-effort are v1 non-goals; target aliases defined. |
| 49C integrated import | PARTIAL (rev 5; G11 wiring realized) | P49-16 resolves generation/discovery order and provider identity; the pre-discovery stage now feeds finalized generated roots into Phase 43 discovery. Multi-module discovery/dedup, E4209 capabilities, the on-disk Layer C cache, transactional failure, and collision determinism landed; the E4210/E4424 cycle surface is deferred (unreachable from the bounded 49B frontend). |
| 49D header generation | PARTIALLY READY | Validator symmetry is draftable; recheck emitted type/symbol rules against the completed 49A table. |

The fixed-array-specific portion consumes the adopted Phase 54 Revision-3 layout/identity rules. The full Specification cannot be frozen until P49-14 records Design §87 adoption and the cross-phase alignment. `PARTIALLY READY` describes the feature Plan as a whole; 49C's G11 generated-root wiring is realized as of rev 5 (49C Partial).

| Readiness check | Result |
|---|---|
| Source traceability | PASS for proposed rules in §8; adoption remains P49-14. |
| No blocking `OPEN` item | PARTIAL: P49-10/11/15 resolved; P49-14 (freeze) remains, P49-16 realized at rev 5 (only the E4210/E4424 cycle surface deferred). |
| Safe `DEFERRED` boundary | PASS for v1 exclusions listed in §§1–2. |
| Syntax, lookup, types, and semantic boundaries | PASS: C principles, exact type/target matrix (49A), and 49C direction resolved. |
| Evaluation, ownership, and runtime boundary | PASS: no inferred ownership, opaque effects, inbound callback nullability, and the `NativeAbiKey` check are defined; 49C ordering direction is fixed. |
| Invalid cases and diagnostic subject | PASS at condition/stage level; final codes remain Specification work. |
| Cross-feature conflicts | PARTIAL: Phase 42/43 generation order and Phase 44 provider spelling resolved at the decision level and realized at rev 5 (49C Partial); the frozen-phase revision text remains, carried with G11/P49-14. |
| Permitted divergence vs internal freedom | PASS: target ABI constrains variation; frontend/cache internals remain free. |
| Positive, negative, boundary, counterexample coverage | PARTIAL: representative cases in §7; add exact expected results while writing each section. |
| Independent-author compatibility | PARTIAL: Native key, C inbound/target table, and strict-translation reachability resolved; 49C ordering is realized at rev 5 (only the E4210/E4424 cycle surface deferred). |

**Independent-interpretation review:** The Native-key divergence is closed (P49-10d fixes the exact fields and check timing). The strict-translation reachability divergence is closed (P49-11a). The 49C ordering divergence is closed at the behavior level as of rev 5: G14 fixes the direction (pre-discovery stage, canonical `GeneratedSource(ProductId)`) and the G11 wiring now feeds finalized roots into Phase 43 discovery, so an independent implementer can realize it; the frozen cross-phase revision text remains P49-14, and the E4210/E4424 cycle surface is deferred.

## 9. Closure order

> **G14 status.** Steps 1–3 and the decision direction of step 4 are resolved by
> the ledger above. Step 4's G11 wiring (generated roots) is realized as of rev 5
> (49C Partial); step 6 (Design §87 adoption + frozen-phase revisions) remains
> the freeze gate.

1. Decide the initial supported `TargetAbi` profiles and complete direct C value/inbound table (P49-15), including callback nullability and unsupported-target diagnostics. **Resolved (narrow v1):** two host-aligned x86-64 profiles; the full table is 49A normative text.
2. Close the 49A public choices individually (P49-10a–f). **Resolved:** default-local export (spelling open), `@symbol("…")`, narrow `extern(native)` types, fixed `NativeAbiKey`, `Copyable` not required, `bool`/`char` rejected in v1.
3. Define 49B strict declaration reachability and settle anonymous structs/best-effort mode (P49-11a/b). **Resolved:** selected-plus-required reachability; anonymous structs and best-effort are v1 non-goals.
4. Resolve the 49C same-build ordering and provider name (P49-16) in the Design and affected Phases 42–44. **Direction resolved** (pre-discovery stage; canonical `GeneratedSource(ProductId)`); **G11 wiring realized** as of rev 5, wiring finalized roots into Phase 43 discovery + generated-root spelling. Failure/cycle/collision and clean/incremental equivalence are specified; the E4210/E4424 cycle surface is deferred.
5. Recheck 49D against the closed 49A matrix, then expand §7 into positive, negative, and closest-valid/invalid conformance pairs.
6. Record adopted decisions and frozen-phase revisions through `AGENTS.md` and Design §89 (P49-14); rerun the independent-interpretation review and mark each section `READY` only when its blocking rows are closed.

## 10. G14 adoption record (2026-09-25)

Recorded in `docs/plans/CHANGELOG.md` under the G14 specification adoption. No
frozen phase changed; this Plan remains a Plan.

| Item | Disposition | Decision / boundary | Owner, trigger |
|---|---|---|---|
| P49-10a–f | RESOLVED (10a spelling open) | §2 ledger; see also the narrow Native ABI type set and `NativeAbiKey`. | 49A specification. |
| P49-11a/b | RESOLVED | Strict selected-plus-required reachability; anonymous structs/best-effort are v1 non-goals. | 49B. |
| P49-15 | RESOLVED | Two host-aligned x86-64 target profiles; direct scalars/`Ptr`/function pointers; aggregate by value rejected; nullable inbound callbacks. | 49A. |
| P49-16 | RESOLVED; execution realized (rev 5) | Pre-discovery generation before `ModuleGraph` freeze; canonical provider `GeneratedSource(ProductId)`; deterministic failure/collision; transactional. | G11 + Phases 42/43/44 + G14. |
| P49-14 | OPEN (bounded freeze gate) | Design §87 adoption + Phase 07/37/40/42/43/44/45/47/54 revisions. | Language/spec maintainers; trigger: Phase 54 freeze. |
| Fixed-array dependency | RESOLVED | The fixed-array/const-generics feature is adopted **Phase 54** (Revision 3); fixed-array C fields consume its layout/identity rules. | G14 / Phase 54. |
| **49C ← G11** | REALIZED (rev 5) | Finalized generated roots wired into Phase 43 discovery via the pre-discovery stage; frozen cross-phase revision text stays with P49-14. E4210/E4424 cycle surface deferred. | G11. |
