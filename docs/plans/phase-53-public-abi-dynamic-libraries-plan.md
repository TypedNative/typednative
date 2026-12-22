# Phase 53 Feature Plan — Public ABI and Dynamic Libraries

**Status:** PARTIALLY READY for Specification drafting; not a frozen phase.

**Source:** `docs/design/typednative_phase_53_public_abi_dynamic_libraries_rev1.md`, Draft Design Revision 1, §§1–80.

**Role:** Feature Plan under `docs/design/AUTHORING.md`; it inventories a public binary contract, not linker implementation tasks.

## 1. Scope, dependencies, and terms

Specify a fourth ABI domain, **Public ABI**, separate from Internal, Native and C ABI (Design §§2–3); `extern(public)`, opt-in family/major identity, `@repr(public)` values, canonical projections, public interfaces, typed dynamic loading/validation, cross-library ownership, lifecycle, and compatibility tooling. An `export`ed source name is not automatically a public binary symbol (§§5–10). `NativeAbiKey`, compilation-instance identity, runtime `TypeId`, Public ABI family, and public fingerprint are different concepts.

Dependencies: Phase 49 ABI-domain separation and symbol rules; Phase 24 interfaces; Phase 37 drop/relocation; Phase 40 trusted pointer boundary; Phase 44 identity; Phase 45 initialization; Phase 46 enums/`Result`/optional; Phase 50 library types; Phase 51 hosted loader paths; Phase 52 checked type operations. These remain drafts where applicable. Public ABI compatibility may hold despite different `NativeAbiKey` values (§§10, 63–64, 75.30).

**MVP exclusions:** direct generic linker symbols and generic interface methods, mutable public globals, safe unload/hot reload, cross-boundary unwind, full resilient structs/enums/vtables, optional vtable tails, capability registry, arbitrary rich-container projection, and manual Public-only wrappers as a requirement for ordinary `Slice`/`Result`/optional use (§§18, 20, 29–34, 44–46, 52–68, 79).

## 2. Decision Matrix

| ID | Decision or exact question; source | State | Affected rule / reason or closure criterion |
|---|---|---|---|
| P53-01 | Public ABI is distinct and opt-in; `extern(public)` plus family/major identifies the contract, while `export` remains source visibility (§§2–10, 75.1–5). | CONSTRAINED | 53-R1: identity principle is clear; exact `@abi` grammar/family namespace remains open. |
| P53-02 | `@repr(public)` and a public projection define boundary representation independently of internal layout (§§11–20, 31–34, 75.6–9). | CONSTRAINED | 53-R2: allowed scalar/value set and canonical `Slice`/`T?`/`Result`/`String` projections remain open. |
| P53-03 | Public interfaces preserve normal interface semantics; compiler supplies context/dispatch/drop; originating library performs destruction (§§21–28, 75.10–14). | DECIDED (spec rev 6, §2.18: the pair `{context*, vtable*}`, drop in slot 0, owned return and `read`/`write` parameter accepted, `move` from the host and a returned borrow blocked) | 53-R3: exact ownership representation and return of owned interfaces remain open. |
| P53-04 | Typed `DynamicLibrary.load<Api>(path)` validates family, major, target and structural signatures before exposing `Api`; symbol equality alone is insufficient (§§35–43, 50–51, 63–67, 75.17–21). | CONSTRAINED | 53-R4: descriptor, discovery, epoch/fingerprint and errors remain open. |
| P53-05 | Libraries remain resident for process lifetime; loading causes no arbitrary module initialization; application initialization is explicit; no unwind (§§44–53, 75.22–26). | CONSTRAINED | 53-R5: lifetime, init and unload rejection are clear; a panic handler may vary only within the no-unwind invariant. |
| P53-06 | Breaking changes initially require major bump; full resilient evolution is deferred (§§9, 18, 20, 66, 75.28–29). | CLOSED | 53-R6: compatibility and tooling must identify breakage; additive within-major evolution is not presumed. |
| P53-07 | Exact `@abi` syntax and family namespace (arbitrary string, package-qualified or structured ID) (§§8–10, 76). | DECIDED (spec rev 3, §2.14: structured, package-owned family string plus an explicit `major = N`) | Blocks 53-R1 identity and collision rules. Owner: Phase 53 Design + Phase 44. Close with canonical encoding, uniqueness, example collisions, and package independence. |
| P53-08 | Canonical projection of `Slice<T>`, `T?`, `Result<T,E>`, `String`, owned interfaces; `bool`, `usize/isize`, public object construction and owned-interface returns (§§13–17, 21–34, 76). | PARTLY DECIDED (spec rev 3, §2.15: the closed MVP set is fixed; `String`, `usize/isize`, mutable `Slice`, callbacks and owned-interface returns stay blocked with triggers) | Blocks 53-R2/R3. Owner: Phases 46/50/52/53. Close with target-by-type-by-position/ownership matrix and bit-level invalid-input rules. |
| P53-09 | Runtime epoch, descriptor format/location, symbol discovery, fingerprint comparison and loader error enum (§§38–43, 50, 65–67, 76). | DECIDED (spec rev 4, §2.16: one descriptor symbol, canonical-text fingerprint, fixed validation order, `LoadError`; epoch reserved) | Blocks 53-R4. Owner: Phase 49/53 ABI tooling. Close with producer/consumer independent-build fixtures, absent/corrupt metadata policy, and deterministic fingerprint inputs. |
| P53-10 | Exact `abi`/`abi diff` CLI, report format and adoption with package/build products (§§65–67, 76). | DECIDED (spec rev 5, §2.17: `tn abi dump`/`diff`/`--emit-abi`, a `.tnabi` text manifest over the canonical signature text, verdicts identical/major-changed/breaking, exit 0/1/2, a Phase 44 `Product`) | Blocks normative tooling surface, not 53-R5. Owner: Phases 44/53. Close with versioned command and break/compatible examples. |
| P53-11 | Additive evolution within one major, extensible enums, resilient public structs, safe unload/hot reload (§§18, 20, 44–46, 76, 79). | DEFERRED | MVP rejects or excludes these; no compatibility promise for them. Revisit only with a new versioned Design. |
| P53-12 | Physical vtable layout, descriptor serialization, thunk placement, stable-name hashing and platform loader mechanism (§§22, 39–43, 72–73). | INTERNAL where not exposed | The canonical wire ABI and discovered symbols **are** public; equivalent internal emitter mechanisms are not. Do not leave wire format unspecified under this row. |
| P53-13 | Public function pointers and callbacks carry the Public calling convention, separate from internal/native/C pointer types (§§56–57). | DECIDED (spec rev 7, §2.19: a bare non-null Public-convention code pointer from the closed set, distinct from internal/native/C pointers, valid for the receiving call; retained callbacks are host-implemented interfaces) |
| P53-14 | Panic containment mechanism may be catch/convert, a configured handler, or termination, but unwind never crosses the boundary (§53). | IMPLEMENTATION-DEFINED (DONE, spec rev 36: terminate the process, §2.9) | 53-R5: document the selected runtime policy per target and test it; no promise of universal recovery. |

## 3. Rule inventory and Specification slices

| Slice | Normative rules to write | Gate |
|---|---|---|
| 53-R1 identity/linkage | `extern(public)` grammar, opt-in, family/major, source `export` versus linker export, stable symbol namespace, package/instance independence (§§2–10, 41–42). | P53-07 and Phase 49 `@symbol` alignment. |
| 53-R2 values/projection | `@repr(public)` structs/enums, permitted scalar and pointer types, canonical `Slice`/optional/`Result`/string projection, invalid inbound values and target layout (§§11–20, 31–34). | P53-08. |
| 53-R3 interfaces/ownership | Object creation and dispatch, receiver/access modes, drop origin, owned return/callback signatures and ABI identity, no empty universal interface, no direct generic symbols (§§21–30, 56–59). | P53-08 and Phase 24/37/52 alignment. |
| 53-R4 loader/validation | Path authority, discovery, descriptor/epoch/fingerprint, family/major/target/signature validation order, typed result/errors, tools (§§35–43, 50–51, 63–67, 73). | P53-09/10 and Phase 51 loader boundary. |
| 53-R5 lifecycle/evolution | Process-lifetime residency, explicit init, no unwind, panic/error behavior, major-only breaking evolution, unsupported unload/hot reload and mutable globals (§§44–55, 60–68, 79). | Principles ready; exact runtime error enum P53-09. |

Every slice must define syntax/lookup, generic restrictions, ownership and lifetime, evaluation/initialization/destruction, runtime validation and failure, target/ABI rules, and diagnostics. Compile-time compatibility checking and runtime loading must use the same canonical schema; a successful `load<Api>` cannot rely on a coincidentally matching symbol name.

## 4. Invalid cases and diagnostics

| Failure condition | Stage and subject | Required result |
|---|---|---|
| Public declaration lacks family/major, exposes unsupported type, generic direct symbol, mutable global, or unsafe projection | declaration/type/ABI validation; offending API member/type | Reject at compile time before emitting an unusable public artifact. |
| Duplicate family/major symbol or incompatible same-major change | build/ABI diff; identity and changed member | Reject/report a breaking change; no implicit minor-version resilience. |
| Missing/corrupt descriptor, wrong family/major/target/signature/fingerprint | runtime loader; requested `Api` and library | Return a typed error before any normal TypedNative call is enabled. |
| Invalid foreign-produced public value or panic crossing boundary | entry thunk/runtime; boundary value/call | Validate/reject invalid values; apply the documented target panic policy while never unwinding across the boundary. |
| Library `unload()` attempted while public objects/functions can remain | API lookup/typecheck | No supported safe unload API in MVP. |

Exact diagnostic wording and error variant names need explicit Specification decisions. The panic mechanism may be implementation-defined only within P53-14's documented no-unwind bound. Do not classify an unchosen descriptor format as implementation freedom.

## 5. Cross-feature compatibility and migration

| Owner | Retained or proposed change |
|---|---|
| Phase 49 | Retain Internal/Native/C distinctions; add Public ABI as a separate domain. `NativeAbiKey` mismatch does not by itself reject compatible Public ABI. Coordinate `@symbol` and target rules, rather than reusing C/native layouts silently. |
| Phase 24 / Phase 52 | Retain meaningful interface semantics and checked runtime identity; public lowering changes representation only, not method meaning. |
| Phase 37 / Phase 40 | Retain exact-once drop, relocation and trusted raw memory boundaries; originating library remains responsible for destroying its owned public state. |
| Phase 44 / Phase 45 | Keep family identity separate from package/compilation IDs; loading must not create hidden module initialization. |
| Phase 46 / Phase 50 | `Result`, optional and library types require explicit canonical projections; their internal layout remains free to evolve. |
| Phase 51 | Dynamic path discovery/loading is hosted OS work; authority, residency and handle lifetime must align with 51D/OS facilities. |

No frozen phase is revised by this Plan. Before adoption, record each rule-level amendment in its owner's changelog/revision/index/roadmap.

## 6. Invariants and implementation freedom

Public family/major identity, selected value wire representation, validation, dispatch/receiver semantics, destruction origin, and process-lifetime residency are observable and must be fixed. Compiler-private mangling, IR, thunk placement, descriptor-building algorithm and platform loader calls may vary if independent producers/consumers agree on the frozen public schema. A compatible Public ABI must remain usable even when internal layouts or `NativeAbiKey` differ.

## 7. Cases and counterexamples

- Accept candidate: two independently built libraries with matching family/major and canonical signatures interoperate despite different native keys; a public interface dispatches to the provider and drops through its origin; `Slice<u8>` and `Result` cross only after validated projection.
- Reject candidate: same symbol name but incompatible parameter type; wrong family or major; `@repr(public)` struct with an unprojectable field; direct public generic method; library unload while an interface value remains; mutable public global.
- Boundary probes: missing or damaged metadata, target endianness/width difference, malformed `bool`/enum discriminant, borrowed slice whose backing library lifetime ends, panic in callback, owned interface returned across boundary, additive API change within one major. P53-08/09 must settle exact outcomes.

## 8. Traceability, readiness, and closure order

| Design source | Plan rule | Conformance evidence | Readiness |
|---|---|---|---|
| §§2–10, 75.1–5/30 | 53-R1 | family/major/export and independent-build tests | PARTIAL: P53-07 |
| §§11–20, 31–34, 75.6–9 | 53-R2 | layout/projection/invalid-value matrix | BLOCKED: P53-08 |
| §§21–30, 75.10–16 | 53-R3 | dispatch, access, drop-origin, generic rejection | PARTIAL: P53-08 |
| §§35–43, 50–51, 63–67, 75.17–21 | 53-R4 | wrong-family/major/target/signature/corrupt descriptor | BLOCKED: P53-09/10 |
| §§44–55, 75.22–29 | 53-R5 | explicit init, residency, documented panic/no-unwind, unload rejection | PARTIAL: error detail P53-09; panic policy P53-14 |

Readiness checklist: trace **pass**; deferred MVP boundaries **pass**; public syntax **blocked** P53-07; projection/ownership **blocked** P53-08; runtime validation and diagnostics **blocked** P53-09; cross-feature alignment **partial** pending Phase 49/50/51/52 adoption; cases **partial**; independent-author agreement **blocked** for family identity, wire projection and descriptor discovery.

**PARTIALLY READY.** Draft ABI-domain separation, opt-in, no-unwind, process-lifetime residency, explicit initialization and major-break principles. Resolve P53-07 → P53-08 → P53-09 → P53-10, then run independent producer/consumer tests before freezing wire rules or claiming a stable Public ABI.
