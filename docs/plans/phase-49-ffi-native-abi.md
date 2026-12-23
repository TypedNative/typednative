# Phase 49 — FFI, Native ABI, Linkage & C Interop

> **Revision:** 23 · **Spec:** frozen
> **Implementation status:** Partial (rev 23 Linux musl, Phase 67 I5) — detalhes e histórico: [`docs/status/phase-49.md`](../status/phase-49.md)

<!-- revision-notes -->
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 21 (frozen) - rev 21 (2026-11-14, spec change; **specified, not implemented**): §7.9
> resolves the header of `import c` through the include directories and export headers of the C libraries
> declared in `build.tn` (Phase 44 §20) and linked to the importing target, so the source never carries a
> path. L12 is corrected: `--link` exists since Phase 53 rev 34, and the build-owned library model it
> asked for is Phase 44 §20. `import c` still only translates the header.
>
> **Revision:** 20 (frozen) — rev 20 aligns the text with the implementation; (A49-06, A49-07, A49-09, A49-11) §2.7: a by-value aggregate foreign global is **E4906** (the by-value aggregate position of §3.4, reported by 49A), not E4915; **E4915** covers a foreign global that needs an initializer, a drop or a `move`. §12.3 gains L11 (49B does not translate function-pointer typedefs, so a required one is **E4922**) and L12 (library discovery). The `NativeAbiKey` over-approximation that can raise a false **E4914** is already recorded in §5.2 and stays a known limitation. CHANGELOG 2026-11-06.
>
> **Revision:** 17 (frozen — rev 17 records the two standalone surfaces' diagnostic
> contract (§6.1/§8.2): `translate-c` and `gen-c-header` render through the phase-00
> §5.2 renderers (`file:line:col: level[code]: message` with the caret line when the
> diagnostic has a span; the unlocated form when it does not) and accept `--json`
> for the frozen JSON schema. It also states that a 49D lowering failure — a type
> outside the `ffi-gen` allow-list, which §12.3 L7 records as unrepresentable —
> reports **E4905**, the 49A code for a direct C type that is not
> `CAbiCompatible` in its position, instead of an uncoded "plain failure"
> (CR-driver-05). No language, layout or ABI rule changed.)
>
> **Revision:** 16 (frozen — rev 16 closes G-3/A49-15: a read of an `extern(ABI) let`
> foreign global is a C-to-TypedNative materialization, so the global's value type is
> checked in the **inbound** direction (Table 3.4a `Global`); the v1 binding is
> read-only, and an `extern(native)` global keeps the narrow native set. E4910/E4911
> now apply to a foreign global. No other rule changed.)
>
> **Revision:** 15 (frozen — rev 15 applies `native_direct` (P49.5.4.3) to an
> `extern(native)` function-pointer type in an ordinary position (E4912), and ratifies
> the both-direction rule for `extern(C)` (A49-14 not a defect); G-3 (foreign globals
> and the inbound check) is recorded open. No other rule changed.)
>
> **Revision:** 14 (frozen — rev 14 closes the two remaining A49-05 cells of P49.3.7.2: a layout query (`T.Size`, `T.Align`, `size_of<T>()`, `align_of<T>()`) whose operand still contains a generic parameter is checked against every concrete instance, and an `@opaque` argument is **E4908** at the written query; a direct `@opaque` field of a non-`@repr(C)` struct is **E4908** by value, while a `@repr(C)` record's fields keep the 49A validator's code. No other normative rule changed.)
>
> **Revision:** 13 (frozen — rev 13 adds P49.3.4.9: an `extern(C)` function-pointer type written in an ordinary position (`let`, a non-extern parameter or return, a struct field, a non-extern global, `distinct`) is checked in both directions, each parameter and return type against Table 3.4a's outbound and inbound cells, one diagnostic per written type (A49-12; CHANGELOG 2026-10-26, phase-49 rev 12 -> 13). An `extern` declaration's own parameter, return and global types keep their inherited direction and are reported once by the declaration's E4909 (rev 13 dedupe). `extern(native)` is unchanged. No other normative rule changed.
>
> **Revision:** 12 (frozen — rev 12 extends the E4909 supported-target check of P49.2.1.2 from `extern` declarations to every written `extern(ABI)` function-pointer type (let annotation, parameter, return, struct field, global, `distinct` declaration), so an unsupported target is no longer accepted silently there (A49-03; CHANGELOG 2026-10-26). The signature eligibility of such a standalone written type is not changed (no direction is defined for it; open). No other normative rule changed.
>
> **Revision:** 19 (frozen — rev 19 (A49-17, 2026-11-02): a bodyful `extern(ABI)` definition is emitted under its **linker symbol** (the §2.5 symbol: the declaration name, or the `@symbol` value), not under the compiler-internal `tn_f<def>` name; E4903 (§2.9) counts definitions as well as imports, so a definition and an import, or two definitions, with one symbol in one link unit collide; a selected bodyful `extern(C)` definition is declared in the C header under its linker symbol (§8.2, P49.8.2.1), and a bodyful `extern(native)` definition stays omitted from the header with a note because it is not a C-ABI declaration. The frozen C backend keeps emitting these definitions as `static` (divergence recorded in `docs/design/backend-strategy.md`, ENG-5.3). CHANGELOG 2026-11-02.)
>
> **Revision:** 18 (frozen — rev 18 (A49-16, 2026-11-02): the linkage of a bodyful `extern(ABI)` definition is amended to match the implemented behavior. A bodyful definition is a defined symbol with **external linkage** (`LinkageKind = ExternalExport`), linker-visible by default (P49.2.2.2, P49.2.2.3, P49.2.8.1). Module `export` changes no linkage (unchanged). The explicit export control keeps its reserved, unspelled status; rev 18 gives it no linkage effect in v1 and introduces no new export semantics. The earlier rule "not linker-visible by default" (rev 10, P49-10a) is superseded for this point only. The default symbol name rule (§2.9, `@symbol`) is unchanged; the emitted name is a separate open item (A49-17, CHANGELOG 2026-11-02). CHANGELOG 2026-11-02.)
>
> **Revision:** 11 (frozen — rev 11 fixes the positions of **E4908** for an `@opaque` record in §3.7 (CHANGELOG 2026-10-25): `T.Size`/`T.Align`/`size_of`/`align_of`, by-value owning `let`, fixed-array element, and for non-extern declarations an owned (`move`) parameter, a return without a view qualifier, or a global; extern positions keep the 49A validator's code. Normative.)
>
> **Revision:** 10 (frozen — rev 1 promoted `docs/design/typednative_phase_49_ffi_native_abi_linkage_rev2.md`, Draft Design Revision 2, and its feature Plan `docs/plans/phase-49-ffi-native-abi-plan.md`, whose G14 decision ledger resolves P49-10a–f, P49-11a/b, P49-15, and P49-16. Rev 2 records the first 49A implementation increment (§12.2 I1): the `extern(C)`/`extern(native)` syntax, the v1 direct-value/`@repr(C)` validator, and bodyless-import + bodyful-definition lowering on both backends. This revision is the Phase 49 specification only; it does **not** adopt Design §87 or revise the frozen phases listed in Design §89. That adoption is the bounded freeze gate **P49-14**, recorded in §10 and §12). Rev 3 records the second 49A implementation increment (§12.2 I1, continued): the `NativeAbiKey`/`NativeAbiEpoch` artifact-metadata type, the E4913/E4914 pre-execution compatibility check, and E4909 unsupported-target validation. Rev 4 records the third 49A implementation increment (§12.2 I1, continued): declaration-only `extern(ABI) let` foreign globals (§2.7) with foreign-owned storage, both-backend external declarations, and **E4915** misuse validation; and link-time **E4904** for a required `extern(ABI)` import with no definition at link. Rev 5 records the fourth 49A implementation increment (§12.2 I1, continued): the `extern(C)`/`extern(native)` function-pointer type identity — a distinct 8-byte pointer with recursive signature validation and both-backend named-declarator emission (§2.6); the bind-time `move` half of E4915 (§2.7); and the new **E4924** diagnostic for a function item used as a value. One new diagnostic code (E4924); no normative rule changes. Rev 6 records the 49C implementation increment (I4, §12.2): the restricted pre-discovery `import c` stage, multi-module discovery with deduplication, `GeneratedSource(ProductId)` wiring into Phase 43 discovery, **E4209** declared-capability enforcement, the on-disk Layer C cache with observed-include invalidation, transactional failure, deterministic collisions, and a both-backend C-link differential; the E4210/E4424 generated-import cycle surface is deferred because the bounded 49B frontend emits no `import` in a generated module. No normative rule changes. Rev 7 records the fifth 49A implementation increment (§12.2 I1, continued): a fieldless enum with an explicit integer representation (`@repr(i8..i64|u8..u64)`) is now end-to-end on both backends — sign-aware capacity validation (**E4608**), `CLayoutEligible` by the backing integer, direct C-value emission, non-total inbound **E4911**, and `extern(native)` **E4912**; the function-pointer signature direction is now spec-conformant; plus committed C/LLVM repr differentials, enum attribute validation (E3202/E3204, no duplicate E4606), and pretty-printer emission of enum `@repr`. No normative rule changes. Rev 8 records 49B (I2) and 49D (I3) as **Partial**: `crates/ffi-c` (bounded C parser → `ForeignDecl IR` → 49A validator → TypedNative `extern(C)` source; strict selected-plus-required reachability E4922; E4916–E4922; consumed by 49C) and `crates/ffi-gen` (selected declarations → 49A validator → `CHeader` IR → `.h`; `@symbol` propagation; `@opaque` forward declarations; all-or-nothing, reusing E4905–E4908) landed with their own test suites; the standalone CLI surfaces and the 49D recheck against the completed 49A table remain. This corrects the rev 6 note that they were not started. No normative rule changes. Rev 9 records the sixth 49A implementation increment (§12.2 I1, continued) and the 49B/49D CLI surfaces: function-pointer *values* are materialized (a bodyful `extern(C)`/`extern(native)` function item becomes a fn-ptr value; indirect calls and callback arguments work on both backends) and **E4924** is narrowed to non-materializable (Internal-ABI) function items (a signature mismatch is **E0301**); the standalone `typednative translate-c` (§6.1) and `gen-c-header` (§8.2) commands are wired to `ffi-c`/`ffi-gen`, and `ffi-gen` now lowers function-pointer and `@repr(iN/uN)` enum types through the 49A validator (E4905/E4906/E4911) instead of an uncoded failure. The §2.6/§9 E4924 prose is updated to match. No normative rule changes. Rev 10 consolidates the open v1 limitations and deferrals in §12.3 (P49-10a export spelling; cross-artifact `NativeAbiKey` provider; the 49B Clang bridge, `-D`/`-U`, and prelude-collision follow-ups; the 49D 49A-table recheck and unrepresentable types; the 49C E4210/E4424 cycles; and the P49-14 freeze gate) with owners and triggers. No normative rule changes.

</details>
> **Dependencies:** Phase 07, Phase 37, Phase 40, Phase 42, Phase 43, Phase 44, Phase 45, Phase 47, Phase 54
> **Inputs:** `extern(ABI)` declarations, `@repr(C)`/`@opaque`/`@symbol` attributes, foreign function pointers and globals, C headers, `import c` clauses, `extern(C)` TypedNative declarations
> **Outputs:** ABI/layout/position predicates, foreign boundary semantics, `NativeAbiKey` compatibility, translated TypedNative bindings, C header output, generated C namespaces, E49xx diagnostics
> **Estimated effort:** 10–16 weeks

---

## 0. Relationship to the frozen phases

Phase 49 is split into four ordered surfaces (Design §2):

```text
49A — FFI / ABI / Linkage Core
49B — C Translation      (C AST → ForeignDecl IR → TypedNative source; `typednative translate-c`)
49C — Integrated C Import (`import c "header.h" as name`, via Layer C / GeneratedNamespace)
49D — C Header Generation (TypedNative extern(C) declarations → validated C header)
```

**49B, 49C, and 49D consume the rules established by 49A and must not weaken the ABI validator** (Design §2, §90). This phase specifies language-level and observable tool behavior; compiler structures (internal ABI lowering, Clang process vs embedded frontend, `ForeignDecl IR` storage, cache layout, backend emission) remain implementation choices when they produce the same defined results (Design §13.5, Plan §4).

The three ABI domains are distinct (Design §4, §87.1):

```text
Internal ABI   compiler-private calling/lowering contract; no public promise
Native ABI     explicit, versioned TypedNative ↔ TypedNative binary contract
C ABI          TypedNative ↔ C, following the selected target's C ABI
```

Phase 49 separates these independent axes: memory layout, calling ABI, linkage, symbol identity, module visibility, ownership, trust, effects, and build generation (Design §1). No convenience feature — importer, integrated import, generated header, wrapper, or backend — may weaken the ABI, ownership, lifecycle, effect, or trust rules established by 49A (Design §90).

This document does not modify any frozen phase. The cross-phase alignment required to fully adopt the phase (Design §89) is the freeze gate **P49-14** (§10); it is recorded here but not performed.

---

## 1. Scope, authority, and dependencies

### 1.1 Authority

The normative source for Phase 49 semantics is this specification. Where this document and `docs/design/typednative_phase_49_ffi_native_abi_linkage_rev2.md` disagree, this document wins; where this document and a frozen `docs/plans/*` phase disagree, the frozen phase wins for rules it owns unless this specification explicitly records the supersession (see §12 and the CHANGELOG).

### 1.2 Ordered surfaces

| Surface | Section | Deliverable |
|---|---|---|
| **49A.1** | §2 | ABI syntax, declaration identity, linkage, foreign symbols/globals |
| **49A.2** | §3 | C layout and call-compatibility predicates + target/type/position/direction table |
| **49A.3** | §4 | Foreign boundary semantics (inbound/outbound, ownership, effects, no unwind) |
| **49A.4** | §5 | Native ABI epoch, `NativeAbiKey`, artifact metadata, rejection timing |
| **49B** | §6 | C translation CLI, reachability, supported mapping, strict diagnostics |
| **49C** | §7 | Integrated `import c` through Layer C, generation order, identity, failure |
| **49D** | §8 | C header generation through the 49A validator |

### 1.3 Dependencies

| Phase | Why Phase 49 depends on it |
|---|---|
| 07 (C Backend) | Backend lowering/calling choices are **Internal ABI** unless deliberately promoted (Design §73). |
| 37 (Relocation / drop) | `TriviallyRelocatable`/`NeedsDrop` derive `CReprEligible`; relocation/drop glue is not implicitly exposed through raw FFI (Design §74). |
| 40 (Raw pointers / trust) | `Ptr<T>`, `NonNull<T>`, and localized `trusted` operations are the foreign-boundary primitives (Design §75). |
| 42 (Layer C) | 49C is a Layer C generator with declared capabilities and transactional generation (Design §59, §81). |
| 43 (Modules/imports) | Source `export`/import visibility stays distinct from linker identity; generated roots are consumed by discovery (Design §76). |
| 44 (Build/packages/identity) | `TargetAbi`, `NativeAbiEpoch`, `ActionKey`, `ProductId`, and `NamespaceRootProvider::GeneratedSource(ProductId)` live here (Design §77). |
| 45 (Globals) | Foreign globals are external storage with no TypedNative initialization/drop (Design §78). |
| 47 (Async/parallel) | Foreign calls/globals contribute opaque effects to concurrency analyses (Design §82). |
| 54 (Fixed arrays / const generics) | Fixed-array C fields consume the adopted Phase 54 layout/identity contract (Design §79). |

**49C additionally depends on G11**: finalized namespace roots wired into Phase 43 discovery and the generated-root spelling. No 49C normative text may precede G11's generated-root wiring, and this specification's 49C rules are stated as the target the G11 wiring must satisfy (§7.7). As of **Revision 5** that wiring is realized (§12.2 I4); the frozen cross-phase revision text remains P49-14.

### 1.4 Non-goals (v1)

C++ ABI; C variadics; C union bindings; C bitfield bindings; aggregate-by-value C parameters; direct aggregate C returns; automatic `String`/`Slice`/`Array<T>`/optional/result ABI; closure ABI; generic linker symbols; foreign ownership inference; automatic lifetime inference; exception/unwind interoperability; a runtime dynamic-loader API; anonymous C structs; and best-effort (`--allow-unsupported`) translation (Design §85, §88; Plan §2 ledger P49-11b).

> **Note.** Phase 49's fixed-array rules consume the adopted **Phase 54** specification draft (historical draft 47 filename); frozen async **Phase 47** is unrelated (Design §79). No `union`/`bitfield`/dynamic-type ABI is defined here.

---

## 2. ABI syntax and identity (49A.1)

### 2.1 `extern(ABI)`

```text
abi_name        := 'C' | 'native'
extern_abi      := 'extern' '(' abi_name ')'
extern_fn       := attrs? 'export'? extern_abi 'function' IDENT generics? '(' params? ')' (':' type)? where? (block | ';')?
extern_global   := attrs? extern_abi 'let' IDENT ':' type
```

<a id="P49.2.1.1"></a>

1. `extern(C)` selects the target's C ABI; `extern(native)` selects the explicit TypedNative binary ABI (§5). Any other ABI name is **E4901**. Scalable/vector/target-specific calling conventions are not v1 ABI names.
<a id="P49.2.1.2"></a>

2. An ABI name whose use is not supported for the selected `TargetAbi` is **E4909** (§3.4). A use of an ABI name includes an `extern(ABI)` function-pointer type written in any position (a declaration's parameter or return, a `let` annotation, a parameter or return type, a `struct` field, a global, or a `distinct` declaration), each reported at its own span (rev 12, CHANGELOG 2026-10-26). Rev 13 (CHANGELOG 2026-10-26): a parameter or return type of an `extern` declaration, and the type of an `extern` global, is not reported again per written function-pointer type; the declaration's own E4909 covers that unsupported-target use once.
<a id="P49.2.1.3"></a>

3. `extern(ABI)` declares a binary ABI boundary (Design §87.3). It is **not** an alias for `trusted` and does **not** disable body type-checking (Design §9, §87.6–7). `trusted` remains reserved for explicit, unprovable TypedNative assumptions (Phase 40).

### 2.2 Bodyless import vs bodyful definition

<a id="P49.2.2.1"></a>

- A **bodyless** `extern(ABI) function` (`;` or no body) is an **external import**: it declares a symbol that must be provided by a linked artifact. `LinkageKind = ExternalImport`. If no definition is found at link, **E4904**.
<a id="P49.2.2.2"></a>

- A **bodyful** `extern(ABI) function` is a TypedNative **definition** emitted with the declared ABI (Design §87.4–5). Its body is type-checked by ordinary rules. `LinkageKind = ExternalExport` by default (rev 18): the definition has external linkage, is emitted as a defined symbol, and is linker-visible. Rev 19: its emitted symbol is its §2.5 linker symbol (the declaration name, or the `@symbol` value); no `extern(ABI)` declaration, bodyless or bodyful, is emitted under the internal `tn_f<def>` name.
<a id="P49.2.2.3"></a>

- A bodyful definition is linker-visible by default (rev 18; external linkage, §2.2). Module `export` is source visibility only and never implies or removes linker export (Design §20, §76, §87.10). The explicit export control is reserved: its spelling is the one open 49A detail (Plan P49-10a, see §2.9 and §10, E49xx table note), and rev 18 assigns it no linkage effect in v1.

### 2.3 `@repr(C)`

<a id="P49.2.3.1"></a>
<a id="P49.2.3.3"></a>

`@repr(C)` on a record or fieldless enum forces the target's C memory representation: field order, offsets, padding, alignment (Design §21). It controls **layout only** and does not by itself grant:

- by-value call compatibility (`CAbiCompatible`),
- ownership compatibility,
- inbound validity (`CInboundValid`),
- linkage or symbol export.

<a id="P49.2.3.2"></a>

The layout it computes is subject to `CLayoutEligible` (§3) and the Phase 32 attribute rules; a SIMD field in `@repr(C)` without a documented target ABI reuses Phase 32's **E3203**.

> **SPEC-GAP (rev 4 implementation; implementation note updated 2026-10-25).**
> `@repr(C)` is defined on a record **or fieldless enum**. The placement
> validator now rejects `@repr(C)` on a `distinct`, `const`, global, or
> payload-enum declaration with **E4902** (ledger A49-05). The exact acceptance
> set beyond the normative "record or fieldless enum" text remains owner 49A.

### 2.4 `@opaque`

<a id="P49.2.4.1"></a>

`@opaque` marks a record whose nominal identity is known but whose size, alignment, fields, and complete layout are unknown (Design §48). It is valid only on a record declaration that carries `@repr(C)` and has no fields; a `@opaque` record has `CompleteLayout<T> = false` (Design §49). Misuse is **E4902**.

<a id="P49.2.4.2"></a>
<a id="P49.2.4.3"></a>

Opaque/incomplete types are **indirect-only** in v1: `Ptr<sqlite3>` is valid; by-value storage, array elements, and direct fields are **E4908** (Design §50, §87.31). The C importer lowers `typedef struct sqlite3 sqlite3;` to an `@opaque @repr(C) struct sqlite3`.

### 2.5 `@symbol("…")`

<a id="P49.2.5.1"></a>

`@symbol("name")` overrides the linker-visible symbol name, direction-neutral (Design §19, §87.8–9; Plan P49-10b). Default symbol name = source declaration name. `@symbol` applies to an `extern` function or global and changes only `ExternalSymbol`; it changes neither nominal declaration identity nor linkage kind. Rev 19: a bodyful definition is emitted under this same symbol (a bodyful definition is linker-visible by default, §2.2); `@symbol` renames it exactly as it renames an import. Misuse (wrong arity, empty name, non-`extern` target) is **E4902**.

### 2.6 Function-pointer ABI

<a id="P49.2.6.1"></a>

Calling convention participates in function-pointer **type identity** (Design §31, §87.20). These are distinct types:

```text
function(i32) -> void
extern(C) function(i32) -> void
extern(native) function(i32) -> void
```

<a id="P49.2.6.2"></a>
<a id="P49.2.6.3"></a>

An `extern(C)` function-pointer typedef may be a direct C value in the positions of §3. A plain (Internal-ABI) function value and a closure with a hidden capture environment are not C-compatible; bindings use an explicit function pointer plus a context pointer (Design §32).

> _Estado de implementação: ver [status](../status/phase-49.md#7-movido-da-spec)._

### 2.7 Foreign globals

```tn
@symbol("global_counter")
extern(C) let global_counter: i32
```

<a id="P49.2.7.1"></a>
<a id="P49.2.7.5"></a>

The storage is foreign-owned: TypedNative does not automatically initialize, destroy, or consume it, and `move` of the binding is rejected by default (Design §33). The direct-value type set of §3 applies to the global's value type. Foreign global identity is:

```text
ForeignStorageId = AbiKind + ExternalSymbol + TargetAbi
```

<a id="P49.2.7.2"></a>
<a id="P49.2.7.3"></a>
<a id="P49.2.7.4"></a>

and every access contributes `OpaqueGlobal` to effect/parallel analysis (Design §34). A global that requires an initializer, drop or `move` is **E4915**; a by-value aggregate access is **E4906** (§3.4; rev 20, A49-09).

> _Estado de implementação: ver [status](../status/phase-49.md#7-movido-da-spec)._

### 2.8 Source `export` vs linker export

The three axes are orthogonal (Design §20):

```text
ModuleVisibility := Local | Exported        // Phase 43 source visibility
LinkageKind      := Internal | ExternalImport | ExternalExport
AbiKind          := InternalAbi | NativeAbi | CAbi
```

Consequences:

<a id="P49.2.8.1"></a>

- `export` never changes `LinkageKind` and never makes a symbol linker-visible.
- A bodyless `extern` is `ExternalImport` regardless of `export`.
- A bodyful `extern` is `ExternalExport` regardless of `export` (rev 18): a defined, linker-visible symbol. The reserved explicit export control (open spelling) has no linkage effect in v1.

### 2.9 Collisions, missing symbols, and the one open detail

<a id="P49.2.9.1"></a>

- Two distinct declarations resolving to one `ExternalSymbol` within one link unit, or a `@symbol` colliding with another symbol, is **E4903** (Design §42, §87.27: source overload groups do not survive as an overloaded linker name; each external function has one concrete signature and symbol).
- Rev 19: the check counts every linker-visible `extern(ABI)` function or global, bodyful definitions included (§2.2). Each one's symbol is its `@symbol` value when present, otherwise its declaration name. Two such declarations with one symbol in one link unit are E4903, whether the pair is definition + import, definition + definition, or import + import. A `@symbol` equal to another declaration's name collides the same way, and the comparison is on the symbol only (not on the nominal name, which may differ). Each colliding pair is reported once, at the later declaration in source order, naming the earlier one. Internal (non-extern) functions take no part.
- Rev 19 addendum (E4925): a bodyful `extern(ABI)` definition whose linker symbol is `main` or begins with `tn_` is **E4925**, reported at the declaration and naming the symbol. `main` is the C entry point and `tn_` names are reserved for the compiler and runtime, so a definition may not take them. The check uses the linker symbol, so `@symbol("main")` on a differently named function is E4925 too, and a definition whose declaration name is `main` but whose `@symbol` renames it is not. The rule applies to **definitions only**: a bodyless import of a `tn_` symbol is not affected, since the embedded standard library binds its runtime through bodyless `tn_` imports (for example `tn_atomic_usize_load`).
- A required import with no definition at link is **E4904**.
<a id="P49.2.9.2"></a>

- A generic declaration cannot be a direct external symbol; `extern(C) function foo<T>(...)`, generic `extern(native)` exports, and unresolved const-generic parameters are **E4901** (Design §41, §87.26; Plan P49-10c). Use a concrete monomorphic wrapper.

> **Open detail (frozen as a decision, spelling unresolved).** **P49-10a:** the **exact spelling of the explicit export control** is unresolved. Owner: language/spec maintainers; trigger: the first 49A implementation increment. Since rev 18 a bodyful `extern(native)`/`extern(C)` definition is `ExternalExport` by default (P49.2.2.2, P49.2.8.1); the reserved control has no linkage effect in v1, and `@symbol` only renames an already-selected `ExternalSymbol`. This is the single open 49A detail (Plan §2, §3 49A.1, §9 step 2). No spelling is invented here (ENG-1.3).

---

## 3. C layout and call compatibility (49A.2)

### 3.1 Four distinct predicates

<a id="P49.3.1.1"></a>

These are four distinct questions and must not collapse into one `FfiSafe<T>` flag (Design §22, §87.12):

| Predicate | Question |
|---|---|
| `CLayoutEligible<T, TargetAbi>` | Can a C-compatible memory layout be computed? |
| `CReprEligible<T, TargetAbi>` | May the value participate as raw `@repr(C)` data under TypedNative lifecycle/property rules? |
| `CAbiCompatible<T, Position, TargetAbi>` | May `T` appear directly in this ABI position? |
| `CInboundValid<T, TargetAbi>` | Can arbitrary ABI-valid foreign input be materialized directly as a valid TypedNative value of `T`? |

Positions are `Field | Parameter | Return | Global | FunctionPointer`; direction is **outbound** (TypedNative → C) or **inbound** (C → TypedNative).

### 3.2 `CLayoutEligible<T, TargetAbi>`

<a id="P49.3.2.1"></a>

`CLayoutEligible` is **layout only** and is satisfied by:

- integer scalars `i8..i64`, `u8..u64`, `isize`, `usize`; floating-point `f32`, `f64`;
- `Ptr<T>` and any pointer-sized handle;
- `extern(C)`/`extern(native)` function pointers;
- a fieldless enum with an explicit integer representation (`@repr(iN|uN)`);
- a complete `@repr(C)` record whose every field is `CLayoutEligible` for the target;
- a fixed `[T; N]` **field** whose element is `CLayoutEligible` (consumes Phase 54; Design §26, §79);
- `bool`/`char` (they have a target layout).

It is **not** satisfied by an `@opaque`/incomplete record, a dynamically sized type (`Slice<T>`, `String`, `Array<T>`, optional/result, class/interface value, closure), or any type with no target layout.

### 3.3 `CReprEligible<T, TargetAbi>`

<a id="P49.3.3.1"></a>

```text
CReprEligible<T, TargetAbi> =
    CLayoutEligible<T, TargetAbi>
    && TriviallyRelocatable<T>          // Phase 37
    && !NeedsDrop<T>                    // Phase 37 (Design §24)
    && !FixedAddress<T>                 // Phase 37/40
```

`Copyable` is **not** required (Plan P49-10e, Design §24–25). Eligibility is structural/transitive: a `NeedsDrop`, `FixedAddress`, or non-trivially-relocatable inline field makes the enclosing record ineligible (**E4907**), even when its physical layout can be computed. `@repr(C)` never bypasses lifecycle properties (Design §84.5–6, §87.13–14).

<a id="P49.3.3.2"></a>

A `@repr(C)` record is usable at the C boundary only when it is `CReprEligible` **and** every field is `CAbiCompatible<_, Field, _>`. These are independent failures: a record with a `bool`/`char` (or otherwise position-ineligible) field is still lifecycle-`CReprEligible` and is rejected **at that field** with **E4905**, while **E4907** is reserved for the lifecycle/transitive-property failure (`NeedsDrop`/`FixedAddress`/non-trivially-relocatable). `CLayoutEligible` can still compute the field's layout. Every rejected cell of Table 3.4a maps to exactly one primary code (§3.4 notes, §9).

### 3.4 `CAbiCompatible<T, Position, TargetAbi>` — direct-value policy

The v1 direct-value set is deliberately narrow (Design §6, §87.15–16): integer/float scalars, `Ptr<T>`, and compatible `extern(C)` function pointers, plus fieldless enums with explicit integer representation. **All forms remain subject to target ABI representability** and **aggregate-by-value parameters and returns are rejected** (§3.5).

Table 3.4a — direct-value compatibility by type class and position. `✓` = allowed, `✗` = rejected in v1, `cond` = allowed only under the stated condition. The two v1 target profiles share the classification; target-specific differences are in Table 3.8.

<a id="P49.3.4.1"></a>
<a id="P49.3.4.2"></a>
<a id="P49.3.4.4"></a>
<a id="P49.3.4.6"></a>

| Type class | Field (in `@repr(C)`) | Param out | Param in | Return out | Return in | Global | FnPtr sig out | FnPtr sig in |
|---|---|---|---|---|---|---|---|---|
| `i8..i64`, `u8..u64` | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| `isize`, `usize` | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| `f32`, `f64` | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| `bool` | ✗ | ✗ | ✗ | ✗ | ✗ | ✗ | ✗ | ✗ |
| `char` | ✗ | ✗ | ✗ | ✗ | ✗ | ✗ | ✗ | ✗ |
| `Ptr<T>` | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| `extern(C)` fn ptr | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| fieldless enum, explicit `@repr(iN/uN)` | ✓ | ✓ | cond | ✓ | cond | ✓ | ✓ | cond |
| complete `@repr(C)` record (`CReprEligible`, C-compatible fields) | ✓ | ✗ | ✗ | ✗ | ✗ | ✗ | ✗ | ✗ |
| `@opaque` / incomplete record | ✗ | ✗ | ✗ | ✗ | ✗ | ✗ | ✗ | ✗ |
| fixed `[T; N]` | cond | ✗ | ✗ | ✗ | ✗ | ✗ | ✗ | ✗ |
| `Slice<T>`, `String`, `Array<T>`, `T?`, `Result`, class/interface value, closure, runtime handle | ✗ | ✗ | ✗ | ✗ | ✗ | ✗ | ✗ | ✗ |
| `NonNull<T>`, other invariant-bearing wrappers | ✗ | ✗ | ✗ | ✗ | ✗ | ✗ | ✗ | ✗ |

Notes:

<a id="P49.3.4.3"></a>

- **Enum `cond` (inbound) — recorded Phase 49 decision (§10.2 item 14), not inherited fact.** Design §28/§13 establish integer-representation interop but do not state an inbound-validity rule; this specification fixes one. A fieldless enum with explicit representation is outbound-compatible by its integer representation, but direct **inbound** materialization is valid only when `CInboundValid` holds, i.e. the enum is **total over its representation** (every representable integer value maps to a declared variant). A C enum is not total; the strict importer represents it as its underlying `c_*` integer with an explicit checked conversion, and a direct inbound enum parameter/value is **E4911** when not total (Design §28: representation interop does not imply semantic identity).
<a id="P49.3.4.5"></a>

- **Fixed array `cond`.** Allowed as a `@repr(C)` field only when the element is `CAbiCompatible<_, Field, _>`; a fixed array is an aggregate and is never by-value compatible in a call position.
<a id="P49.3.4.7"></a>

- **`NonNull<T>` and invariant-bearing values** are not direct C types in either direction in v1; use `Ptr<T>` and establish the invariant explicitly (Design §15, §87.17–18; Plan P49-15).
<a id="P49.3.4.8"></a>

- **Position → code mapping.** Every rejected cell of Table 3.4a maps to exactly one primary code: **E4905** for any position-ineligible direct type (parameter, return, **field**, global, or function-pointer signature), **E4906** for an aggregate used by value in any C position (parameter, return, function-pointer signature, or aggregate foreign global), **E4908** for an opaque/incomplete type where complete layout is required, **E4910** for an inbound invariant-bearing value, **E4911** for an invalid direct inbound callback/function-pointer/enum value, and **E4912** for an `extern(native)` type outside the narrow v1 set. Lifecycle failures of the enclosing record are **E4907** (§3.3). The same map governs 49D header generation (§8.4).

<a id="P49.3.4.9"></a>

- **Ordinary-position function-pointer types (rev 13).** An `extern(C)` function-pointer type written in an ordinary position (a `let` annotation; a parameter or return type of a non-extern declaration; a `struct` field; a non-extern global; a `distinct` declaration) is checked in both directions. Each parameter type P of its signature must pass `CAbiCompatible<_, Parameter, Outbound>` and `CAbiCompatible<_, Parameter, Inbound>` (Table 3.4a, Param out / Param in). Its return type R must pass `CAbiCompatible<_, Return, Outbound>` and `CAbiCompatible<_, Return, Inbound>` (Return out / Return in). A nested `extern(C)` function-pointer type is checked by the same rule when it is itself a parameter or return type. Each written type is reported at its own span with at most one diagnostic: the code of the first failing direction, outbound before inbound, mapped by the rule above (a type that fails both directions reports its outbound code). A parameter or return type of an `extern` declaration, and the type of an `extern` global, is not checked by this rule: it keeps the direction it inherits from the declaration, and an unsupported target is reported by the declaration's E4909 (P49.2.1.2). An `extern(native)` function-pointer type in an ordinary position is checked against the
narrow v1 native direct set (P49.5.4.3, `native_direct`); a signature outside that set is
**E4912**. The target check (E4909) already applies to these positions.

### 3.5 Aggregate by value is rejected

Aggregate-by-value C parameters, direct aggregate C returns, aggregate function-pointer signature types, and aggregate foreign-global values are rejected in v1 (Design §7, §87.15–16):

```tn
@repr(C)
struct Vec2C { x: f32, y: f32 }

extern(C) function process(value: Vec2C)      // E4906
extern(C) function make_vec2() -> Vec2C        // E4906
```

The preferred boundary is `Ptr<Vec2C>`. A memory-compatible `@repr(C)` record is **not** automatically safe as a C by-value parameter or return (Plan §4 invariant 1).

### 3.6 `CInboundValid<T, TargetAbi>`

`CInboundValid` answers whether arbitrary ABI-valid foreign input can be materialized directly as a valid TypedNative value (Design §13). In v1:

<a id="P49.3.6.1"></a>

- **Valid:** integer scalars (every bit pattern is a valid integer), `f32`/`f64` (including NaN/±Inf), `Ptr<T>` (possibly null), and compatible `extern(C)` function pointers (nullable raw values).
- **Invalid:** `NonNull<T>`, safe references, `Slice<T>`, `String`, `bool` (canonical representation), `char` (Unicode scalar invariant), payload enums, ownership-bearing wrappers, and non-total fieldless enums.
- Foreign input cannot directly manufacture stronger TypedNative invariants (Design §84.2). Where a predicate is only mechanically checkable, an explicit `trusted` operation establishes the remaining property (Design §12).
- A read of an `extern(ABI) let` foreign global is a C-to-TypedNative materialization, so the global's value type is checked in the **inbound** direction (Table 3.4a `Global`); the v1 binding is read-only. An `extern(native)` global uses the narrow native set of P49.5.4.3.

### 3.7 `CompleteLayout<T>` and opaque records

<a id="P49.3.7.1"></a>

`CompleteLayout<T>` is the general property of Design §49. For an opaque imported record it is false, and operations requiring complete layout fail (**E4908**):

```text
T.Size, T.Align, field access, by-value storage, fixed-array element layout, direct aggregate ABI
```

`Ptr<sqlite3>` is valid; `let value: sqlite3`, `[sqlite3; 4]`, and a direct `sqlite3` field are not (Design §50).

<a id="P49.3.7.2"></a>

Rev 11 fixes the positions (decision recorded in CHANGELOG 2026-10-25). **E4908** is reported for an `@opaque` record at each of:

- `T.Size`, `T.Align`, `size_of<T>()` and `align_of<T>()`;
- a by-value owning `let` local, a fixed-array element, and a direct field of a
  non-`@repr(C)` struct (a `@repr(C)` record's fields keep the 49A validator's code);
- for a **non-extern** (TypedNative) declaration: an owned (`move`) parameter, a return type without a `read`/`write` view qualifier, and a global (program storage).

A `read` or `write` parameter or view return borrows and is not by-value storage (the same exemption the owning `let` has). `Ptr<T>` is never by value and is unaffected. An `extern(C)` / `extern(native)` parameter or return, and a foreign global, keep the code the 49A ABI validator reports for them (the by-value opaque check, **E4908**, §3.4); this revision does not change those positions. A layout query whose operand still contains a generic parameter is checked against each concrete instance: an `@opaque` argument is **E4908** at the written query.

### 3.8 Target profiles (v1)

<a id="P49.3.8.1"></a>

v1 supports the following four x86-64 profiles; any other target that reaches an FFI boundary is **E4909** (Plan P49-15):

```text
x86_64-pc-windows-msvc
x86_64-w64-windows-gnu
x86_64-unknown-linux-gnu
x86_64-unknown-linux-musl
```

Windows GNU accepts the vendor aliases `pc` and `unknown` for `w64`.
They share one GNU native ABI key, distinct from MSVC. The Windows column
applies to both for C scalar widths. For in-range nonnegative C enums the
GNU and musl profiles use unsigned int while MSVC uses int. Linux musl
shares LP64 scalar widths with Linux GNU and uses a separate ABI key. The foreign exception
boundary and restrictions on aggregate values remain unchanged.

Table 3.8 — profile constants and C integer/alias mapping. All profiles are little-endian, two's-complement; pointer/isize/usize are 64-bit.

| C alias | Windows MSVC / GNU | Linux GNU | Notes |
|---|---|---|---|
| `c_char` | `i8` | `i8` | plain `char` is signed on all v1 profiles |
| `c_schar` | `i8` | `i8` | |
| `c_uchar` | `u8` | `u8` | |
| `c_short` / `c_ushort` | `i16` / `u16` | `i16` / `u16` | |
| `c_int` / `c_uint` | `i32` / `u32` | `i32` / `u32` | |
| `c_long` / `c_ulong` | `i32` / `u32` | `i64` / `u64` | **differ by profile** (LLP64 vs LP64) |
| `c_longlong` / `c_ulonglong` | `i64` / `u64` | `i64` / `u64` | |
| `c_size_t` | `usize` | `usize` | |
| `c_ptrdiff_t` | `isize` | `isize` | |
| `c_float` / `c_double` | `f32` / `f64` | `f32` / `f64` | IEEE-754 binary32/binary64 |

<a id="P49.3.8.2"></a>

The `c_*` aliases are the only target-independent spelling for C integer types; equating every C `long` with one fixed TypedNative width is incorrect (Design §30).

**Data layout class.** Both v1 profiles use 8-byte pointer alignment and the target's natural C alignment; `DataLayoutClass` (§5) captures any target feature that may change ABI-relevant layout or calling behavior.

---

## 4. Boundary semantics and diagnostics (49A.3)

### 4.1 Outbound calls

<a id="P49.4.1.1"></a>

Calling a bodyless `extern(C)` declaration crosses into unverified foreign code. The compiler cannot prove the callee preserves pointer lifetime, avoids hidden global state, retains pointers, mutates state, performs IO, or reenters. Therefore foreign calls carry **conservative foreign effects** by default (`OpaqueIO`, Design §10, §35, §87.22), and foreign globals contribute `OpaqueGlobal` (Design §34, §87.21). A future explicit foreign contract system may narrow effects; v1 does not (Plan §3).

### 4.2 Inbound calls

<a id="P49.4.2.1"></a>

A bodyful `extern(C)` function may be called by foreign code (Design §11). Its body remains normally type-checked, but its inbound arguments did not pass through TypedNative's type system. Only `CInboundValid` types (§3.6) may be materialized directly; a stronger invariant requires an explicit `trusted` establishment inside the body (Design §12). `extern(C)` does not disable ordinary body checking (Design §84.7, §87.6–7).

### 4.3 Raw `Ptr<T>` vs `NonNull<T>`

<a id="P49.4.3.1"></a>

`Ptr<T>` carries no guarantee of non-nullness, alignment, lifetime, ownership, initialized pointee, exclusive access, or thread safety, and is the preferred raw foreign pointer representation (Design §14, §87.17). `NonNull<T>` is a stronger TypedNative invariant and is not a direct C inbound type; receive `Ptr<T>` and establish non-nullness explicitly (Design §15, §87.18). `read`/`write`/`move` on a pointer binding describe access to the pointer value and do **not** map to C pointee qualifiers (Design §18).

### 4.4 Nullable inbound callbacks

<a id="P49.4.4.1"></a>

An inbound `extern(C)` function-pointer value is a **nullable raw value** in v1 (Plan P49-15). A C caller may supply a null callback pointer; the compiler must never materialize it as a stronger unchecked value. Invocation and any non-nullness/non-retention requirement is a **wrapper obligation**: the TypedNative wrapper checks null and documents retention, since foreign code may retain the callback/context and retention lifetime is governed by the external API contract (Design §32). A direct inbound callback value that lacks the required validity guarantee is **E4911**.

### 4.5 Ownership is never inferred

<a id="P49.4.5.1"></a>

FFI does not infer ownership (Design §16, §87.19):

```c
Thing* create_thing(void);
void destroy_thing(Thing*);
```

lowers to raw declarations of `Ptr<CThing>`; the compiler infers neither transfer nor consumption. Safe wrappers encode ownership and lifecycle separately (Design §17). Raw foreign records acquire no TypedNative ownership, move, or drop behavior (Plan §4 invariant 3, Design §74).

### 4.6 No unwind

<a id="P49.4.6.1"></a>

No TypedNative unwind crosses `extern(C)` in v1 (Design §36, §87.28). Foreign exceptions are not assumed safe to cross into TypedNative through the C ABI, and failures are translated inside the boundary. TypedNative has no unwind construct, so this is a structural boundary rather than a dedicated diagnostic.

### 4.7 Foreign global identity and effects

A foreign global's identity is `ForeignStorageId = AbiKind + ExternalSymbol + TargetAbi` (Design §34), so the same source declaration under different `TargetAbi`s is a distinct storage identity. Every access contributes `OpaqueGlobal`; foreign calls and globals remain conservatively opaque to effect/race analysis absent a future explicit contract (Plan §4 invariant 8, Design §82).

### 4.8 Earliest observable failure stage

| Condition | Earliest stage | Subject |
|---|---|---|
| Unknown ABI / generic extern / bad FFI attribute | Compile (declaration resolution) | declaration / ABI name |
| Ineligible direct type, aggregate by value, `CReprEligible` failure, opaque by value | Compile (type/ABI validation) | parameter / return / field / use site |
| Invariant-bearing inbound value, invalid direct callback value | Compile (ABI validation) | inbound parameter / result |
| Non-materializable (Internal-ABI) function item used as a function-pointer value (E4924) | Compile (type/ABI validation) | expression |
| `NativeAbiKey` absent or mismatch | Link / compatibility validation, **before execution** | consumer/provider artifact pair |
| Missing external symbol, duplicate linker name | Link | symbol |
| Raw pointer invalidity (null/dangling/alignment), boundary unwind | Runtime (outside static verification) | boundary operation |

Native ABI compatibility is a **hard error rejected before execution**, never a runtime check (Design §40, §87.25; Plan §4 invariant 4).

---

## 5. Native ABI compatibility (49A.4)

### 5.1 `extern(native)` and `NativeAbiEpoch`

<a id="P49.5.1.1"></a>
<a id="P49.5.4.4"></a>

`extern(native)` declares an explicit TypedNative binary ABI for separately compiled TypedNative components (Design §37). A **`NativeAbiEpoch`** is a versioned integer; it increments when any ABI-visible behavior changes (calling convention, `Slice`/`String` representation, enum layout, aggregate passing, hidden metadata, native function-pointer representation) (Design §38). `NativeAbiEpoch` participates in `CompilationInstanceId` (Design §39, §87.23; Phase 44).

### 5.2 `NativeAbiKey`

<a id="P49.5.2.1"></a>

Full `CompilationInstanceId` equality is too strict for binary compatibility. Define the ABI-relevant projection (Design §40, Plan P49-10d):

```text
NativeAbiKey = {
    TargetAbi,
    NativeAbiEpoch,
    DataLayoutClass,
    ABI-relevant feature set,
}
```

- `TargetAbi` is the selected target ABI profile (§3.8).
- `NativeAbiEpoch` is §5.1.
- `DataLayoutClass` is the target data-layout class that governs ABI-relevant layout/alignment.
- The **ABI-relevant feature set** is the set of target/configuration features that can change ABI-visible behavior, projected from the codegen-relevant configuration (Phase 44).

Full `CompilationInstanceId` equality must **not** be substituted for the key (Plan P49-10d).

> **SPEC-GAP (rev 3 implementation).** The rev 3 key projects the **full**
> codegen-relevant `--target-features` list into the ABI-relevant feature set
> rather than filtering it to the subset that can change ABI-visible behavior
> (§5.2). A codegen-only feature (for example `+avx2`) is therefore currently
> ABI-significant and can raise a false **E4914**. Narrowing the projection
> requires a per-target ABI-relevance table that v1 does not yet fix; the
> over-approximation is recorded here (`pkg::native` carries the same marker).
> `cpu` is already excluded as not ABI-visible on the v1 profiles. The
> `**Implementation status:**` token is unchanged.

### 5.3 Artifact metadata and check timing

<a id="P49.5.3.1"></a>

`NativeAbiKey` is carried in the artifact metadata of every `extern(native)` provider and consumer. It is checked at link/compatibility time, **before execution** (Design §40, §87.25).

### 5.4 Absent or mismatched key

<a id="P49.5.4.1"></a>

- A referenced `extern(native)` artifact with **no** key metadata is **E4913** (hard rejection; Plan P49-10d). There is no "assume compatible" fallback.
<a id="P49.5.4.2"></a>

- A key whose fields differ from the consumer's is **E4914**, reporting the mismatching ABI-relevant fields (e.g. epoch). This is a hard error before runtime (Design §83, §87.25).
<a id="P49.5.4.3"></a>

- The narrow v1 native direct type set is: integer/float scalars, `Ptr<T>`, and `extern(native)` function pointers; `Slice`/`String`/`bool`/`char` and aggregates cross only by pointer or an explicit wrapper. A boundary type outside that set is **E4912** (Plan P49-10c).

> **SPEC-GAP (rev 3 implementation).** Rev 3 adds `pkg::native::NativeAbiKey`
> (`{ TargetAbi, NativeAbiEpoch, DataLayoutClass, ABI-relevant feature set }`),
> carried in `build::buildgraph::Artifact` metadata, and the pre-execution
> `build::native::check_links` compatibility check: absent metadata is
> **E4913**, a field mismatch is **E4914**, wired into the driver before
> execution. Because this compiler produces one artifact per build and no
> separately compiled native provider yet, the absent/mismatch cases are
> exercised through the artifact-metadata API (`build` unit tests) rather than
> a real cross-artifact link; the `extern(native)` *calling convention* is still
> emitted as the C convention (marked `SPEC-GAP` in `codegen-c`/`codegen-llvm`).

### 5.5 Physical vs nominal identity

<a id="P49.5.5.1"></a>

Nominal declaration identity (package/module-scoped; Phase 44) does **not** change because the physical ABI epoch changes (Plan §4 invariant 4). Two artifacts whose epochs differ but whose source declarations are nominally identical remain nominally identical and are physically incompatible; the mismatch is diagnosed at link (E4914). Conversely, matching epochs do not permit incompatible ABI-relevant key fields — the whole key must match.

---

## 6. C translation (49B)

### 6.1 CLI inputs and outputs

<a id="P49.6.1.1"></a>

```bash
typednative translate-c HEADER \
  --target TARGET \
  -I ./include -D NAME=VALUE -U NAME \
  [--sysroot DIR] [--std C11] [--lang c] [--clang TOOL] \
  -o out.tn
```

- **Inputs:** the primary header plus include paths, defines, target, language mode, sysroot, and C flags (§6.5). `-o -` writes to stdout; default is a file beside the header.
<a id="P49.6.1.2"></a>

- **Output:** auditable, editable, versionable TypedNative source that **passes the 49A ABI validator** (Design §44, §87.29).
- The importer is backend-independent (Design §45, §67): C header → C frontend → `ForeignDecl IR` → ABI validator → TypedNative source.
<a id="P49.6.1.3"></a>

- **Diagnostics.** `translate-c` and `gen-c-header` report through the phase-00 §5.2 renderers, so a diagnostic with a source span is `file:line:col: level[code]: message` followed by the source line and the caret underline, and `--json` selects the phase-00 JSON schema. A diagnostic about the invocation rather than a source location — a `--target` that is not a v1 profile (**E4909**) and, for 49B, every translation diagnostic, because `ffi-c` records the offending declaration's **origin** (primary header or included header) and not a span — is reported **unlocated**: the human form omits the `file:line:col:` prefix and the origin stays in the message. The selection report of §8.2 remains a plain stderr line.

### 6.2 Declaration selection and reachability

<a id="P49.6.2.1"></a>

Strict v1 examines the **primary header plus the declarations selected for binding and the types they require transitively** (Plan P49-11a):

- Top-level declarations of the primary header (and of any explicitly named header) are candidates for binding.
- A declaration from a transitive include is examined only when a selected declaration **requires** its type.
- An unsupported **unused** transitive declaration does not fail the translation.
- An unsupported declaration **required** by a selected binding fails deterministically with **E4922**.

### 6.3 Supported mapping (v1)

<a id="P49.6.3.1"></a>
<a id="P49.6.3.2"></a>
<a id="P49.6.3.3"></a>
<a id="P49.6.3.4"></a>

| C construct | TypedNative mapping |
|---|---|
| `typedef` | alias to the target TypedNative type |
| integer/float scalar | target-correct `iN`/`uN`/`f32`/`f64`, or a `c_*` alias |
| pointer | `Ptr<T>` |
| function declaration | bodyless `extern(C) function` |
| function-pointer typedef | `extern(C) function(...) -> T` |
| complete struct | `@repr(C) struct` with C-layout fields |
| incomplete struct | `@opaque @repr(C) struct` (indirect-only) |
| fieldless enum | fieldless enum with explicit `@repr(iN/uN)` |
| object-like constant macro (representable) | `const NAME = value` |
| fixed array | fixed `[T; N]` field |

### 6.4 Incomplete records and `CompleteLayout<T>`

<a id="P49.6.4.1"></a>

`typedef struct sqlite3 sqlite3;` maps to `@opaque @repr(C) struct sqlite3` (Design §48). `CompleteLayout<sqlite3> = false`; only `Ptr<sqlite3>` is valid, and any operation requiring complete layout is **E4908** (Design §49–50).

### 6.5 Strict diagnostics

<a id="P49.6.5.2"></a>

Default mode is strict: unsupported declarations produce diagnostics rather than silently incorrect bindings (Design §56). Best-effort `--allow-unsupported` is deferred out of v1, and integrated 49C stays strict (Plan P49-11b).

<a id="P49.6.5.1"></a>

| Construct | Code |
|---|---|
| C union (named/anonymous/nested) | **E4916** |
| C bitfield | **E4917** |
| C variadic function | **E4918** |
| C++ declaration | **E4919** |
| anonymous C struct | **E4920** |
| function-like/unrepresentable macro | **E4921** |
| selected declaration requires an unsupported type | **E4922** |

A union and a bitfield must never be approximated as ordinary structs/booleans/integers, because their layout depends on compiler- and target-specific packing rules (Design §51–52). Anonymous structs are a v1 non-goal: emit a precise diagnostic plus a named-wrapper recommendation (Design §53). Function-like macros are not generally translated (Design §55).

### 6.6 Target-correct C integer aliases

The importer exposes target-correct aliases so an independent implementation cannot assume one fixed width for every C `long` (Design §30). The exact v1 mapping is Table 3.8.

---

## 7. Integrated C import (49C)

> **Execution gate.** The rules in this section are the normative target. The
> G11 wiring they depend on — finalized generated roots wired into Phase 43
> discovery and the generated-root spelling, via the restricted pre-discovery
> stage and the canonical `GeneratedSource(ProductId)` provider — is realized
> as of **Revision 5** (§12.2 I4); the frozen cross-phase discovery-boundary
> revision text remains the P49-14 freeze work.

### 7.1 Grammar and meaning

```tn
import c "sqlite3.h" as sqlite
```

```text
import            import operation
c                 source/provider kind
"sqlite3.h"       external generation input
as sqlite         local namespace name
```

<a id="P49.7.1.1"></a>

`import c` requests a **generated namespace**; it executes no arbitrary runtime initialization (Design §57–58). It is preferred over `importc "…"` and `import c("…")` because `c` qualifies the provider/kind without a new keyword or function-call pretense. A malformed provider clause, missing/duplicate `as` name, or a namespace name that cannot be a generated root is **E4923**.

### 7.2 It is Layer C

<a id="P49.7.2.1"></a>

Integrated C import is a specialization of Structural Metaprogramming Layer C / Build Generation (Design §59, §87.35):

```text
CImporter invocation → Layer C generator execution → ActionKey
    → ProductId → GeneratedNamespace → NamespaceRootProvider::GeneratedSource(ProductId)
```

There is **no** independent C-specific cache or dependency system, and **no** `CImportId` (Design §60, §87.37). Header content, target, defines, include paths, flags, and toolchain already belong to the generator's `ActionKey`, observed dependency set, and `ProductId`.

### 7.3 Canonical provider identity

<a id="P49.7.3.1"></a>

The canonical generated-root provider is **`GeneratedSource(ProductId)`** (Plan P49-16). Design §59's `Generated(ProductId)` is reconciled to the Phase 44 spelling `GeneratedSource(ProductId)`; this specification uses the Phase 44 spelling throughout.

### 7.4 Pre-discovery generation order

<a id="P49.7.4.1"></a>

A same-build `import c` root is produced by a **restricted pre-discovery generation stage** that runs **before** `ModuleGraph` freeze and feeds the generated roots through the Phase 44 namespace-root provider into Phase 43 discovery (Plan P49-16). Consequences:

- Only the `import c` provider participates in this stage; it does not grant arbitrary generators authority to add graph edges.
- A same-build `import c` cannot resolve against a stale, failed, or as-yet-unavailable product (Plan §4 invariant 9).
- The clean and incremental paths are equivalent (Plan P49-16).

### 7.5 Declared capabilities and observed dependencies

<a id="P49.7.5.1"></a>

The `CImporter` receives **declared capabilities only** (Design §61, §87.38): e.g. `build input header = file("sqlite3.h")`, `build input clang = system_tool("clang")`, plus target, defines, include roots, sysroot, and relevant C flags. No unrestricted ambient file/tool access is granted; observing an undeclared input reuses **E4209**.

Transitive includes become **observed dependencies**; a change to any opened file invalidates the generated result through ordinary Layer C revalidation (Design §62).

### 7.6 Cache identity and invalidation

<a id="P49.7.6.1"></a>

Effective action inputs include (Design §65): target, C frontend/tool identity, language mode, defines, include paths, sysroot, relevant flags, and the primary header; observed included files are tracked dynamically. The effective frontend/toolchain identity participates in generator cache identity (Design §64, §87.39). Changing any of these invalidates stale results when output semantics may differ. At minimum:

| Change | Result |
|---|---|
| primary header content | invalidate |
| transitive include content | invalidate (observed dependency) |
| target / defines / include paths / sysroot / flags | invalidate |
| toolchain identity | invalidate when output may differ |
| language mode | invalidate |

### 7.7 Failure, cycles, collisions, and the G11 block

<a id="P49.7.7.1"></a>

- Generation inherits Layer C **transactional** semantics: a failed generation does not commit a partially generated namespace (Design §63). An action execution failure reuses **E4433**.
<a id="P49.7.7.3"></a>

- A generated import dependency cycle reuses **E4210** (Layer C) / **E4424** (actions).
<a id="P49.7.7.2"></a>

- Two generated roots claiming one import name, or a root colliding with a source root, reuses **E4413**/**E4429** (namespace/generated collision) and **E4420** (reserved `std`).
- Resolution is never order-dependent: no partial namespace is visible, and a stale product is never used (Plan §7).
- **G11 block.** The target direction (pre-discovery stage; canonical `GeneratedSource(ProductId)`) is fixed, and as of **Revision 5** it is implemented: finalized generated roots are wired into Phase 43 discovery through the pre-discovery stage (`FsModuleLoader::with_generated_root`; a bare alias resolves `<alias>.tn`). The frozen cross-phase Phase 43/44 discovery-boundary *revision text* remains the P49-14 freeze work (Plan §2 P49-16, §8, §9 step 4); 49C no longer waits on it to behave.
- **Deferred cycle surface.** A generated-import dependency cycle reuses **E4210**/**E4424**. The bounded 49B frontend emits no `import` in a generated module, so no cycle is reachable in v1; the reuse is recorded and deferred (owner 49C; trigger a frontend that can emit a generated-module import).

### 7.8 Backend independence

The architecture is backend-independent (Design §67): C header → C frontend → `ForeignDecl IR` → `GeneratedNamespace` → TypedNative semantic analysis → backend. The C backend is **not** used as the semantic importer. After generation, the namespace behaves as an ordinary generated namespace (Design §68):

```tn
import c "sqlite3.h" as sqlite
let db: Ptr<sqlite.sqlite3>
let code = sqlite.sqlite3_open(path, &db)
```

---

### 7.9 Header resolution through linked C libraries (rev 21)

**Status: implemented (2026-11-21).** `BuildGraph::linked_header_roots` lists, for the importing target, the include directories and the export-header directories of the C libraries it links (`link_c_*`), in link order; `CImportOptions::library_roots` carries them, `resolve_header` searches them first, then the `--c-include`/sysroot roots, then the package root (item 1; before this the package root came first), the E4923 diagnostic gains a note listing the searched roots and naming each library (item 2), and the roots are declared capabilities of the importer and part of the generator key (item 4). Item 3: the E4904 of an import with no definition at link carries a note naming the declared libraries that export a header the program imported (a package-relative export path ending with the written header) and that the target does not link (`BuildGraph::unlinked_header_exporters`, `link::report_link_failure`'s `notes`); the match is by the header path as written, not by the symbol, because the generated namespace does not record which header declared a function. Tests: `crates/driver/tests/c_import.rs` (found through a linked library, an unlinked library offers nothing, the note names the library, library before `--c-include` before package root) and `build::cimport::tests::linked_library_roots_are_part_of_the_key`.

<a id="P49.7.9.1"></a>
1. **Search order.** The header named by `import c "name.h" as ns` is searched in this order: (a) the
   export headers and include directories of the C libraries declared in `build.tn` (Phase 44 §20) and
   linked to the **importing target** through `link_c_*`, in the order they were linked; (b) the
   directories given with `--c-include`; (c) the existing package-relative lookup. The source never
   contains a path; a name with a directory component is searched relative to each root.

<a id="P49.7.9.2"></a>
2. **Not found.** The existing header-not-found diagnostic names the roots that were searched, including
   the names of the libraries.

<a id="P49.7.9.3"></a>
3. **Translation only.** `import c` still only translates the header (§7.2); it compiles and links
   nothing. The implementation of an imported function comes from the `link_c_*` calls. A function
   imported through a header whose library is not linked is **E4904** at link, with a note naming the
   declared libraries that export that header.

<a id="P49.7.9.4"></a>
4. **Capabilities.** The include directories of the linked libraries are declared capabilities of the
   importer (§7.5) and are part of the generator's `ActionKey`; observed dependencies are unchanged.

## 8. C header generation (49D)

### 8.1 Pipeline and symmetry

```text
TypedNative semantic declarations → Phase 49 ABI validation → CHeader IR → .h output
```

<a id="P49.8.1.1"></a>

This is not blind textual conversion (Design §69). 49D uses the **same 49A predicates** as importing (Design §70, §87.40). A declaration that fails `CAbiCompatible`/`CReprEligible` must be rejected rather than assigned an invented representation:

```tn
extern(C) function process(values: Slice<u8>)   // fails CAbiCompatible → E4905
```

### 8.2 Selected declaration set

<a id="P49.8.2.1"></a>

Header generation emits an explicitly selected set of `extern(C)` TypedNative declarations (the selection mechanism is implementation-defined as long as it is deterministic and reported). Only declarations that are (a) selected and (b) linker-visible under §2.8 are emitted. Rev 19: a selected bodyful `extern(C)` definition is `ExternalExport` (§2.2) and is declared in the header as a function prototype under its §2.5 linker symbol. A selected bodyful `extern(native)` definition is not a C-ABI declaration: it is validated and omitted, with an informational note, as before. Every other 49D validation still applies (for example E4901 for a generic). Diagnostics follow §6.1: the phase-00 §5.2 renderers, anchored at the selected declaration (or the offending field/parameter), with `--json` selecting the JSON schema.

### 8.3 C spelling, symbols, and opaque forward declarations

<a id="P49.8.3.1"></a>

- Signatures use **target-specific C spelling** per Table 3.8 (e.g. `usize` → `size_t`, `u8` → `uint8_t`).
- `@symbol("…")` propagates as the C identifier; without it the symbol name is the source declaration name (Design §71).
- An `@opaque`/incomplete record emits a forward declaration only (`typedef struct sqlite3 sqlite3;`) and is used only through pointers.
- Include of standard headers is target/implementation chosen; the emitted header must be self-contained.

### 8.4 Validation and failure

Header generation reuses the 49A validator and its codes; it defines **no separate 49D range**:

| Ineligible declaration | Code |
|---|---|
| direct type not `CAbiCompatible` (e.g. `Slice<u8>`) | E4905 |
| aggregate by value | E4906 |
| `@repr(C)` record not `CReprEligible` | E4907 |
| opaque/incomplete used where complete layout is required | E4908 |

<a id="P49.8.4.1"></a>

Generation is all-or-nothing for the selected set: an ineligible selected declaration fails the run rather than emitting a partial or approximate header.

---

## 9. Diagnostics

<a id="P49.9.1.1"></a>

A new **E49xx** range is allocated (verified unused across `docs/` and `crates/` before allocation; added to `docs/IMPLEMENTATION_PLAN.md` §1.4). The table below is the complete condition → stage → primary subject map for every E49xx code across 49A–D; §4.8 is the 49A-only summary, §6.5 and §8.4 are per-surface views.

<a id="P49.2.6.4"></a>

| Code | Condition | Stage | Primary subject |
|---|---|---|---|
| E4901 | unknown/unsupported `extern(ABI)` ABI name; generic declaration (or unresolved const parameter) used as a direct external symbol | Compile — declaration resolution | declaration / ABI name |
| E4902 | invalid FFI attribute combination/placement (`@symbol`/`@opaque`/`@repr(C)`) | Compile — declaration resolution | attribute / declaration |
| E4903 | duplicate linker symbol name / `@symbol` collision within one link unit | Link validation | symbol |
| E4904 | required external symbol not found at link | Link | symbol |
| E4905 | direct C type is not `CAbiCompatible` in the position used (parameter, return, field, global, or function-pointer signature) | Compile — type/ABI validation | offending parameter / return / field / global / signature type |
| E4906 | aggregate used by value in a C position (parameter, return, function-pointer signature, or aggregate foreign global) | Compile — type/ABI validation | parameter / return / signature / global |
| E4907 | `@repr(C)` record not `CReprEligible` (transitive `NeedsDrop`/`FixedAddress`/non-trivially-relocatable) | Compile — type/layout validation | field path to the offending value |
| E4908 | incomplete/`@opaque` type used where complete layout is required (by value, array element, direct field) | Compile — type/layout validation | use site |
| E4909 | unsupported `TargetAbi` profile for an FFI boundary | Compile — target/ABI validation | target / ABI boundary |
| E4910 | invariant-bearing inbound value (`NonNull<T>`, `Slice<T>`, `String`, `bool`, `char`, ownership wrapper) used as a direct C type | Compile — ABI validation | inbound parameter / result |
| E4911 | direct inbound callback/function-pointer/enum value lacks the required validity guarantee (nullable/invalid representation, non-total enum) | Compile — ABI validation | inbound parameter / result |
| E4912 | `extern(native)` boundary type outside the narrow v1 native set | Compile — ABI validation | signature / type |
| E4913 | `extern(native)` `NativeAbiKey` metadata absent | Link/compatibility validation, **before execution** | referenced artifact |
| E4914 | `extern(native)` `NativeAbiKey` mismatch (e.g. epoch) | Link/compatibility validation, **before execution** | consumer/provider pair |
| E4915 | foreign global misuse (initializer/drop/move/by-value aggregate access) | Compile — declaration/lifecycle validation | global |
| E4916 | C union unsupported by strict 49B translation | Translation — 49B | C declaration |
| E4917 | C bitfield unsupported by strict 49B translation | Translation — 49B | C declaration |
| E4918 | C variadic function unsupported by strict 49B translation | Translation — 49B | C declaration |
| E4919 | C++ declaration unsupported by strict 49B translation | Translation — 49B | C declaration |
| E4920 | anonymous C struct unsupported by strict 49B translation | Translation — 49B | C declaration |
| E4921 | function-like/unrepresentable macro not translated by strict 49B | Translation — 49B | macro |
| E4922 | selected translation declaration requires an unsupported type (reachability failure) | Translation — 49B (reachability) | selected declaration + required type |
| E4923 | invalid `import c` provider clause / generated-namespace identity | Parse / module-import resolution — 49C | import clause / product |
| E4924 | a non-materializable (Internal-ABI) function item is used where a function-pointer value is required (an `extern(C)`/`extern(native)` item materializes; a signature mismatch is E0301) | Compile - type/ABI validation | expression |
| E4925 | (rev 19 addendum) a bodyful `extern(ABI)` definition whose linker symbol (its `@symbol` value, else its declaration name) is `main` or begins with `tn_`: the symbol is reserved for the C entry point and the compiler/runtime; reported at the declaration, naming the symbol. Definitions only (§2.9) | Compile - ABI validation | function |

49D header generation introduces **no separate range**: it reuses **E4905**–**E4908** with the same stage (compile — type/ABI validation) and primary subject (the offending emitted declaration / field).

**E4923 stage note (rev 4 follow-up).** The *syntactic* half of E4923 — a malformed provider clause, an empty/missing header, a missing/duplicate `as` name, or a reserved `std` alias — is diagnosed at **parse** time, because the provider clause is grammar. The *identity* half (a generated-namespace name or product that cannot be bound) is diagnosed at module-import resolution. Both stages are the same condition and primary subject; the table's stage column lists parse first. The implementation emits the parse half in `crates/parser` and the header-not-found half in the 49C pre-discovery stage.

**Reused, not redefined** (the owning phase remains authoritative):

| Code | Owner | Used by Phase 49 for |
|---|---|---|
| E3203 | Phase 32 | SIMD field in `@repr(C)` without a documented target ABI |
| E4001/E4002 | Phase 40 | raw operation / unchecked operation outside a `trusted` boundary |
| E4007 | Phase 40 | raw pointer operation requiring a valid layout |
| E4201/E4203 | Phase 42 | predicate evaluation for a `where`/`T.Implements` used at a boundary |
| E4209 | Phase 42 | `import c` observed an undeclared capability/input |
| E4210 | Phase 42 | Layer C compile-time dependency cycle |
| E4301/E43xx | Phase 43 | module/import resolution of a generated root |
| E4413/E4420/E4429 | Phase 44 | namespace/generated-root collision, reserved `std`, generated namespace collision |
| E4424 | Phase 44 | action dependency cycle |
| E4433 | Phase 44 | `import c` action execution failure (tool missing/nonzero exit/missing output) |

`NeedsDrop`/`TriviallyRelocatable`/`FixedAddress` are Phase 36/37 derived properties (not diagnostics); Phase 49 reports their FFI consequence as **E4907**. The E49xx conditions and diagnostic subjects are normative; exact spans and note wording are implementation details.

---

## 10. Semantic invariants, frozen decisions, deferred/open

### 10.1 Semantic invariants (Plan §4)

1. A memory-compatible `@repr(C)` record is not automatically safe as a C by-value parameter or return (Design §21–25).
2. Foreign input cannot directly manufacture stronger TypedNative invariants such as `NonNull<T>` (Design §13–15, §84).
3. Raw foreign records do not acquire TypedNative ownership, move, or drop behavior (Design §16–17, §74, §84).
4. Native ABI mismatch is rejected before execution; nominal declaration identity does not change merely because the physical ABI epoch does (Design §38–40, §77).
5. Module `export` and linker visibility remain independent (Design §20).
6. A generated C namespace is committed only after successful Layer C generation; observed includes and effective toolchain changes invalidate stale results (Design §59–66).
7. Translation and header generation cannot bypass the 49A ABI validator (Design §44–46, §69–72).
8. Foreign calls and globals remain conservatively opaque to effect/race analysis absent a future explicit contract (Design §34–35, §82).
9. A same-build `import c` cannot resolve against a stale, failed, or as-yet-unavailable product; its visibility point relative to `ModuleGraph` freeze is P49-16, not an implementation detail.

### 10.2 Frozen decisions

1. **P49-10a.** (Rev 18: the linker-visibility part is superseded; a bodyful `extern(ABI)` definition is `ExternalExport` by default.) Module `export` stays source visibility only; the reserved explicit export control has no linkage effect in v1. **The exact spelling is open**; owner language/spec maintainers (§2.9). `@symbol("…")` is the direction-neutral linker-name override (**P49-10b**).
2. **P49-10c.** v1 `extern(native)` admits integer/float scalars, `Ptr<T>`, and `extern(native)` function pointers only; `Slice`/`String`/`bool`/`char` and aggregates cross only by pointer or an explicit wrapper; compatibility is limited to one epoch/toolchain contract.
3. **P49-10d.** `NativeAbiKey = { TargetAbi, NativeAbiEpoch, DataLayoutClass, ABI-relevant feature set }`, carried in artifact metadata, checked at link/compatibility **before execution**; absent or mismatched key is a hard rejection. Full `CompilationInstanceId` equality is not substituted.
4. **P49-10e.** `CReprEligible = CLayoutEligible ∧ TriviallyRelocatable ∧ !NeedsDrop ∧ !FixedAddress`; `Copyable` is not required; by-value calls stay rejected.
5. **P49-10f.** Direct `bool`/`char` are rejected at the C v1 boundary; bindings use explicit target-correct `c_*` aliases plus explicit conversion. Exact `bool`/`char` mappings are a future extension.
6. **P49-11a.** Strict translation examines the primary header plus the selected declarations and the types they require transitively; unsupported **unused** declarations do not fail; a **required** unsupported declaration fails deterministically.
7. **P49-11b.** Anonymous C structs are explicitly unsupported in v1 (precise diagnostic + named-wrapper recommendation); the `--allow-unsupported` best-effort mode is deferred; integrated 49C stays strict.
8. **P49-15.** v1 supports `x86_64-pc-windows-msvc`, `x86_64-w64-windows-gnu`, `x86_64-unknown-linux-gnu` and `x86_64-unknown-linux-musl`; other targets get a defined unsupported-target diagnostic; direct classes are scalars, `Ptr<T>`, and compatible `extern(C)` function pointers (plus conditional fieldless enums); aggregate by value rejected; inbound callbacks are nullable raw values. The full table is §3.4/§3.8.
9. **P49-16.** `import c` runs a restricted pre-discovery generation stage before `ModuleGraph` freeze; the canonical provider is `GeneratedSource(ProductId)`; failure/cycles/collisions are deterministic and generation is transactional; clean/incremental results are equivalent. **G11 wiring realized at Revision 5** (§7.7, §12.2 I4); the frozen cross-phase revision text stays with P49-14.
10. Internal ABI, Native ABI, and C ABI are distinct; ABI compatibility is target- and position-dependent.
11. Function-pointer calling convention participates in type identity.
12. Generic declarations are not linker-level symbols; overload groups do not exist at linker resolution.
13. No unwind crosses an FFI boundary in v1.
14. **Recorded Phase 49 decision (not inherited).** Direct inbound materialization of a fieldless enum requires the enum to be **total over its representation** (every representable integer value maps to a declared variant); a non-total C enum is represented as its underlying `c_*` integer with an explicit checked conversion (§3.4, **E4911**). Design §28/§13 establish representation interop but do not fix this inbound-validity rule; this specification records it as a Phase 49 decision.

### 10.3 Deferred

Future C union/bitfield representation, aggregate ABI classifier (SysV/Windows/HFA/HVA/`sret`), foreign ownership annotations, narrow foreign effect contracts, dynamic library loading, automatic `bool`/`char` mapping, and best-effort `translate-c` (Design §88; Plan §2 P49-12).

### 10.4 Frozen-decision freeze gate — P49-14

<a id="P49.12.1"></a>

**P49-14** is the bounded freeze gate that remains **OPEN**: the full adoption of Design §87 and the cross-phase revisions of the Phase 07/37/40/42/43/44/45/47/54 documents listed in Design §89. Owner: language/spec maintainers. **Trigger: the Phase 54 freeze.** Until it executes, Phase 49 stays at its current specification revision (Revision 5) and the frozen phases named in §89 are **not** to be edited by Phase 49 work; the colliding frozen rules keep their current text. This revision records the gate but does not perform it.

> **Phase 48 note.** Design §89 also lists Phase 48 in its cross-phase alignment. Phase 48 is **already a frozen specification** (`phase-48-generic-methods-extensions.md`, Partial, rev 8), so it is **not** part of the P49-14 revision gate; the Phase 49 alignment item ("generic methods/extensions are not generic external symbols") is carried as the §12.1 Phase 48 row. The gate list above follows the feature Plan's dependency order (07/37/40/42/43/44/45/47/54).

---

## 11. Conformance and tests

### 11.1 Positive/boundary cases (Plan §7, Design §86)

| Scenario | Expected boundary |
|---|---|
| Scalar `extern(C)` import vs pointer parameter | Accepted when target/position compatible; no inferred ownership |
| `@repr(C) struct` with a `NeedsDrop` field | Rejected (**E4907**) even if physical layout can be computed |
| Fixed array as a field vs the same aggregate passed directly to C | Field may be layout-eligible; direct by-value call rejected (**E4906**) |
| C returns null raw pointer; `Ptr<T>` vs `NonNull<T>` | Raw pointer permitted; direct stronger invariant rejected (**E4910**) |
| Incomplete `sqlite3` through `Ptr<sqlite3>` vs by-value local/field | Indirect permitted; complete-layout operations rejected (**E4908**) |
| Header includes `config.h`; file/target/define/toolchain changes | Generated namespace invalidates through Layer C action/dependency identity |
| C importer fails after generating some declarations | No partial namespace becomes visible |
| `import c` names a root generated in this build | Resolution succeeds only after the P49-16 visibility stage; stale product never used |
| Two generated roots claim one import name, or provider/import deps cycle | Deterministic collision/cycle diagnostic, never order-dependent winner |
| Unsupported declaration only in a transitive include | Outcome follows P49-11a; a required unsupported type cannot be silently dropped (**E4922**) |
| C supplies a null callback pointer | Represented in a nullable raw form; never materialized as a stronger unchecked value |
| Consumer/provider different `NativeAbiKey` | Hard compatibility error before runtime (**E4914**) |
| Native library lacks required key metadata | Hard rejection (**E4913**) |
| Header generation sees `Slice<u8>` direct parameter | Rejected via the 49A validator (**E4905**), no invented C representation |

### 11.2 Required test categories (Design §86)

- **49A:** scalar C imports; raw pointer parameters; C callback entry; symbol override; foreign global effects; `@repr(C)` offsets/alignment; `NeedsDrop` rejection; fixed-array fields; aggregate-by-value rejection; `NativeAbiEpoch` match/mismatch; generic extern rejection; no-unwind boundary.
- **49B:** typedef translation; complete struct translation; opaque/incomplete struct translation; enum translation; function-pointer translation; constant macro translation; union rejection; bitfield rejection; variadic rejection; target-specific C integer mapping.
- **49C:** `import c "header.h" as namespace`; `GeneratedNamespace` identity; Layer C cache hit; header change, transitive-include, define, target, and toolchain-identity invalidation; transactional failure; no ambient authority.
- **49D:** valid `extern(C)` header generation; symbol-override propagation; invalid `Slice` parameter rejection; invalid `NeedsDrop` record rejection; target-specific C spelling; opaque pointer forward declaration where valid.

### 11.3 Counterexamples that must fail

1. If `@repr(C)` alone makes one backend accept aggregate-by-value while another rejects it, memory layout has been confused with calling ABI.
2. If a generated namespace remains visible after an included header changes, Layer C invalidation is violated.
3. Two artifacts with matching epochs but incompatible `NativeAbiKey` fields must be rejected (P49-10d); matching epochs alone is insufficient.
4. If an unsupported declaration reachable from a selected binding is silently dropped, P49-11a is violated.

---

## 12. Cross-phase changes and implementation increments

### 12.1 Cross-phase alignment before freeze (Plan §6, Design §89)

| Owner | Required alignment before freeze |
|---|---|
| Phase 07 | Treat prior backend calling/lowering choices as Internal ABI unless deliberately promoted (Design §73). |
| Phase 37 | Do not export relocation/drop glue implicitly through raw FFI (Design §74). |
| Phase 40 | Preserve raw `Ptr<T>`, stronger `NonNull<T>`, and localized `trusted`; `extern(C)` is the boundary, not a new `unsafe` block (Design §75). |
| Phase 42 | Integrated C import is Layer C with declared capabilities and transactional generation; a narrow pre-discovery provider stage is added without granting arbitrary generators graph-edge authority (Design §59–65, §81). |
| Phase 43 | Keep source import/export visibility distinct from linker identity; adopt same-build generated roots — its discovery-boundary revision is carried **with G11** (Design §76). |
| Phase 44 | Add `NativeAbiEpoch` to physical compilation identity, define the `NativeAbiKey` projection, reuse `ActionKey`/`ProductId`/generated-root validity; canonical provider `GeneratedSource(ProductId)` (Design §39–40, §59–60, §77). |
| Phase 45 | Foreign globals are external storage with no TypedNative init/drop (Design §78). |
| Phase 47 (frozen async) | Apply opaque effects to foreign calls/globals; distinct from the adopted Phase 54 fixed-array feature (Design §82). |
| Phase 54 | Fixed-array C fields follow `CLayoutEligible`/`CReprEligible`; direct aggregate calls remain rejected (Design §79). |
| Phase 48 (frozen spec, Partial rev 8) | Generic methods/extensions are not generic external symbols (Design §80). |

**These revisions are not performed here.** They are the P49-14 freeze work (§10.4): each must be recorded in `docs/plans/CHANGELOG.md` and have its revision/status banners synchronized per `AGENTS.md` before code follows.

### 12.2 Implementation increments

> _Estado de implementação: ver [status](../status/phase-49.md#7-movido-da-spec)._

| Increment | Content | Prerequisite / status |
|---|---|---|
| **I1 — 49A core** | §2 syntax/identity/linkage, §3 predicates + target table, §4 boundary semantics, §5 native ABI key; E4901–E4915; 49A tests | **Partial** — landed: `extern(C)`/`extern(native)` imports/definitions, `@symbol`/`@repr(C)`/`@opaque`, E4901/E4902/E4903/E4905–E4908/E4910–E4912 validation, bodyless-import + bodyful-definition lowering on both backends (see the rev 2 CHANGELOG entry), the rev 3 `NativeAbiKey`/`NativeAbiEpoch` artifact metadata plus E4909 unsupported-target validation, and the rev 4 foreign globals (§2.7; E4903/E4915, external declarations on both backends) and link-time **E4904**; and the rev 5 function-pointer type identity (§2.6 — a distinct 8-byte `extern(C)`/`extern(native)` pointer, recursive signature validation, both-backend named-declarator emission), the bind-time `move` half of **E4915**, and **E4924** (a function item used as a value); and the rev 7 explicit-integer `@repr(iN/uN)` enums (§3.2 — sign-aware capacity validation (E4608), `CLayoutEligible` by the backing integer, direct C-value emission on both backends, non-total inbound E4911, `extern(native)` E4912, committed C/LLVM repr differentials, enum attribute validation (E3202/E3204), and pretty-printer emission of enum `@repr`); and the rev 9 function-pointer *values* (§2.6 — a bodyful `extern(C)`/`extern(native)` function item materializes as the matching fn-ptr value; indirect calls and callback arguments on both backends; E4924 narrowed to non-materializable items, mismatch E0301). The E4913/E4914 pre-execution check is wired but not yet exercisable (no separately compiled `extern(native)` provider). Remaining: genuine cross-artifact `NativeAbiKey` provider metadata (owner 44/49, trigger a separately compiled `extern(native)` provider artifact); and the explicit export-control spelling (P49-10a; owner language/spec maintainers) |
| **I2 — 49B** | §6 `typednative translate-c`, `ForeignDecl IR` → TypedNative source, strict reachability, target aliases; E4916–E4922; 49B tests | I1; **Partial** — landed: `crates/ffi-c` (bounded C parser → `ForeignDecl IR` → 49A validator → TypedNative `extern(C)` source) with strict selected-plus-required reachability (E4922), the E4916–E4922 diagnostics, target-correct C integer widths, and a test suite; consumed by the 49C integrated-import stage; plus the rev 9 standalone `typednative translate-c` CLI (§6.1) wired into the driver. Remaining: the recorded Clang-AST frontend bridge, `-D`/`-U` preprocessing, and the prelude-name-collision follow-up in `ffi-c` emit |
| **I3 — 49D** | §8 C header generation through the 49A validator; reuses E4905–E4908; 49D tests | I1; **Partial** — landed: `crates/ffi-gen` (selected declarations → 49A validator → `CHeader` IR → `.h` output) with target-specific spelling, `@symbol` propagation, `@opaque` forward declarations, all-or-nothing generation reusing E4905–E4908, and a test suite; plus the rev 9 `gen-c-header` CLI (§8.2, deterministic reported selection) and fn-ptr/`@repr(iN/uN)` enum lowering through the 49A validator. Remaining: the recheck against the completed 49A table; tuples/optionals/`distinct`/payload enums remain unrepresentable (reported as E4905 since rev 17) |
| **I4 — 49C** | §7 integrated `import c` through Layer C; E4923 + Phase 42/44 reuse; 49C tests | I1 + G11 (generated roots via Phase 43 discovery, canonical `GeneratedSource(ProductId)`); **Partial** — landed: the restricted pre-discovery stage (multi-module, deduplicated, transactional) with E4923/E4433 and `GeneratedSource(ProductId)` discovery wiring; **E4209** declared-capability enforcement; the on-disk Layer C cache with observed-include/target/define/flag/tool invalidation; deterministic E4429 collisions; and a both-backend C-link run-pass differential. Remaining: the generated-import dependency-cycle reuse (E4210/E4424), unreachable from the bounded 49B frontend and deferred (owner 49C; trigger a frontend that emits a generated-module import) |

Ordering rationale: 49B should precede integrated 49C (Design §44); 49D is draftable from 49A and must be rechecked against the completed 49A table (Plan §3, §8). 49C's ordering direction is fixed in §7 and its G11 wiring is realized as of Revision 5 (§7.7, I4); the frozen cross-phase discovery-boundary revision text remains the P49-14 freeze work.

### 12.3 Known limitations and deferrals (v1)

These are the open items that keep Phase 49 **Partial**. Each is recorded with its owner and the trigger that closes it; none blocks the landed surfaces, but Phase 49 cannot be marked **Done** until they close and the **P49-14** freeze gate is satisfied.

| # | Limitation | Owner | Trigger to close |
|---|---|---|---|
| L1 | **P49-10a explicit export-control spelling.** The explicit spelling is not chosen and has no linkage effect in v1 (rev 18: a bodyful definition is `ExternalExport` by default). | language/spec maintainers | a spec decision on the spelling and any effect it has beyond the v1 default |
| L2 | **Cross-artifact `NativeAbiKey` provider.** The E4913/E4914 pre-execution compatibility check is wired but not exercisable; no separately compiled `extern(native)` provider artifact exists. | 44/49 | a separately compiled `extern(native)` provider artifact in the build graph |
| L3 | **49B Clang-AST frontend bridge.** The translator uses a bounded hand-rolled C parser; the `clang -Xclang -ast-dump` bridge is a recorded follow-up (the frontend mechanism is internal, Plan P49-13). | 49B | a conformance gap the bounded parser cannot express |
| L4 | **49B `-D`/`-U` preprocessing.** `-D NAME[=VALUE]` now supplies macro **names** to `#ifdef`/`#ifndef`/`defined(...)` and to a decimal/integer `#if` (CR-ffi-c-03); macro *values* are still not substituted and a condition the bounded evaluator cannot decide is E4922 rather than merging both branches. `-U` is accepted but does not yet remove a name seen by an earlier header. | 49B | full preprocessing / the Clang-AST bridge (L3) |
| L5 | **49B prelude-name collision.** `translate-c` output can collide with prelude names under `tn check` (e.g. `abs` → E0203); the emitted source still passes the 49A ABI validator. | 49B (`ffi-c` emit) | a name-qualification rule in `ffi-c` emit |
| L6 | **49D 49A-table recheck.** The header generator has not been rechecked against the completed 49A predicate table (Plan §3, §8). | 49D | the completed 49A predicate table |
| L7 | **49D unrepresentable types.** Tuples/optionals/`distinct`/payload enums cannot be lowered; generation fails with **E4905** (the 49A code for a direct C type that is not `CAbiCompatible` in its position, rev 17) rather than inventing a 49D code or an approximate spelling. | 49D | an `ffi-gen` type-model extension |
| L8 | **49C generated-import cycles (E4210/E4424).** Unreachable from the bounded 49B frontend, which emits no `import` in a generated module. | 49C | a frontend that emits a generated-module import |
| L9 | **P49-14 freeze gate.** The spec does not adopt Design §87 or revise the dependent frozen phases (Design §89); this bounded gate triggers the Phase 54 freeze. | language/spec maintainers + Phase 54 | the Phase 54 freeze |
| L10 | **49B primary foreign globals are not bound.** The `extern(C) let` surface is a 49A remaining item, so a primary-header global (`extern int errno;`, `extern FILE *stdin;`) has no 49B mapping and is **not selected** (P49-11a). A source that uses the missing binding fails at its own use site; the translation itself succeeds (CR-ffi-c-06). | 49B | the `extern(C) let` binding lands in 49A |
| L11 | **49B function-pointer typedefs.** `translate-c` does not translate a function-pointer typedef; a selected declaration that requires one fails with **E4922** although 49A accepts `extern(C)` function-pointer types (A49-06). | 49B | a function-pointer translation in the bounded frontend |
| L12 | **Library discovery.** Design §43 gives the build the ownership of library discovery (search paths, static/shared choice, frameworks, linker flags). Rev 21: `--link <PATH>` exists since Phase 53 rev 34 (an extra object, archive or library), and the build-owned model is **specified** in Phase 44 §20 (the `b.c` group, link inputs) and §7.9 here, but **not implemented**; there is still no `-l`/`-L` option, and an `extern(C)` import resolves against libc, the runtime and what `--link` names (A49-11). | Phase 44 build/link | implementation of Phase 44 §20 |

---

## 13. Acceptance (DoD)

1. §2–§5 are specified with positive, negative, and boundary cases at the condition/stage/subject level.
2. The target-by-type-by-position-by-direction table (§3.4) and the four v1 target profiles (§3.8) are complete and self-consistent.
3. `NativeAbiKey` fields, carrier, check timing, and absent/mismatch behavior are fixed (§5).
4. Translation reachability (P49-11a), the supported mapping, incomplete-record handling, and strict 49B diagnostics are specified (§6).
5. 49C grammar, Layer C identity, pre-discovery order, provider spelling, capabilities, invalidation, and transactional/deterministic failure are specified, with the G11 block recorded (§7).
6. 49D validation symmetry is specified and reuses the 49A codes (§8).
7. E49xx (E4901-E4924) is allocated and registered; reused codes are attributed to their owners (§9).
8. The Plan §4 invariants, resolved decisions P49-10a–f/P49-11a/b/P49-15/P49-16, and the P49-14 freeze gate are recorded (§10).
9. Cross-phase alignment and the staged increments are recorded, without editing the frozen phases (§12).
