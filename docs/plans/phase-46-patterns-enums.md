# Phase 46 — User-Defined Enums, Full Match & Conditional Extraction

> **Revision:** 29 · **Spec:** frozen
> **Implementation status:** Partial — detalhes e histórico: [`docs/status/phase-46.md`](../status/phase-46.md)

<!-- revision-notes -->
> **Revision:** 29 (frozen) - rev 29 (2026-12-02, owner request during the filesystem ergonomics design): in a structured-variant pattern a **bare field name binds the field**, `.V { f }` is `.V { f: f }`, consistent with rev 24 (a bare identifier in a pattern binds); `let f` and `f: p` are unchanged and `tn fmt` prints a field bound to its own name as the shorthand. A struct-shaped pattern **without the leading dot** (`Name { ... }`) has no lowering and was accepted silently, never matching; it is now **E0401** at the pattern, with a note naming the `.Name { ... }` form. Tests `tests/enums/struct_variant_shorthand.tn` (`0 1 2 3 true`) and `struct_pattern_undotted_e0401.tn`; CHANGELOG 2026-12-02.

> **Revision:** 28 (frozen) - rev 28 (S26, 2026-11-15): a **bare negative integer literal** is a pattern. `-5` is the degenerate inclusive range `-5..=-5` and follows the rev-19 rules unchanged: the scrutinee must be an integer (E0301), each bound is range-checked against it (E0314, so `-1` against a `u32` is out of range exactly as `300` is against a `u8`), a range covers no finite domain so an integer `match` still needs an unguarded `_`/`else` (E0311), and the form is accepted wherever a literal or range pattern is (`match` arms, or-alternatives, `if (let …)`/`while (let …)`, nested payload positions). The rev-19 sentence that kept `-1 =>` a parse error is withdrawn; no code was added for the form. `tn fmt` writes a range whose two bounds are the same and inclusive as the bound alone (the canonical short form), so `-5` round-trips and `5..=5` prints as `5`. Tests `tests/patterns/negative_literal_pattern.tn` (`12301`) and `negative_literal_pattern_unsigned_e0314.tn`; CHANGELOG 2026-11-15.
>
> **Revision:** 27 (frozen) - rev 27 (2026-11-12, follow-up of S23) confines the leading
> `.` to **user enums**. `Optional` and `Result` are compiler-known and test with their
> constructor names: `some(v)` / `none` and `Ok(v)` / `Err(e)`. A dotted spelling of any of
> those four (`.some(v)`, `.none`, `.Ok(v)`, `.Err(e)`) is the new **E4614**, with a note
> naming the spelling to write; the dotted form selected the present payload but never the
> absent value, so `match (o) { .some(v) => ., .none => . }` was E0311 "`none` is not
> covered". `ast::PatKind::Enum` records whether the source wrote the dot, so `tn fmt`
> keeps `some(v)` without one. No other rule changed.
> **Revision:** 26 (frozen) - rev 26 (S23, 2026-11-12) extends **E4601** to the
> compiler-known optional: a root binding named `some` in a conditional pattern or a
> `match` arm whose scrutinee is `T?` is the ambiguous-looking form, because `some` is the
> payload constructor. The conditional form binds the payload under the user's name
> (`if (let v = o)`); a `match` tests it with `some(v)` / `none`. No other rule changed.
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 25 (frozen) - rev 25 (owner request 2026-11-10, surface review item A4: the comma after a `match` arm whose body is a block is optional; an arm whose body is an expression still ends with a comma). Earlier: rev 24 records, as a deviation from the design, that a **bare identifier in any pattern position binds** and that an explicit `let` is not required there (A46-04, P46.2.u13). The design (full §12/§13.3) says bare identifiers do not bind and bindings are introduced by `let`; this compiler adopted the bare form for ordinary bindings, and `let x` is accepted only as the atom of the braced-variant shorthand `.V { let x }` (P46.2.u14). The rule that a bare identifier never selects a variant (variants need the leading `.`) is unchanged, so no silent constant comparison exists (E4609 stays unreachable). Existing fixtures and the standard library use the bare form, so the code is not changed; a future move to the design's `let`-only form would be a language change with a migration. CHANGELOG 2026-11-06.
>
> **Revision:** 23 (frozen) - rev 23 fixes the banner and reserves two codes; no behaviour changed (A46-09, A46-10). The header said revision 20 although revisions 21 and 22 had landed; it now says 23. **E4609** and **E4610** are *reserved*: nothing emits them. A bare identifier in a pattern always binds, so E4609 cannot arise (see rev 21), and the move obligations of a pattern context are reported by Phase 28's **E2507**/**E2508**/**E2509**, not by E4610. The two long revision notes below are re-wrapped one sentence per line (the rendered text is unchanged). CHANGELOG 2026-11-06.
>
> **Revision:** 22 (frozen - rev 22 decides the `Result`/`Optional` question the rev 1 stage-9 line left as a migration (CR-mir/A46-07): conditional extraction does not depend nominally on `Result` (any enum with `@extraction_target` extracts), but `Result<T,E>` and `Optional<T>` are **compiler-known types**, not annotated library enums - their shapes and extraction belong to the type system, `core.result` stays a comment saying so, and no migration into an annotated `std` enum happens. Invariant 8's "no arbitrary-library enum compiler knowledge" is scoped to enums declared in a package (the standard library included), which use the declared metadata exactly like a user enum; the two compiler-known exceptions are named. See CHANGELOG 2026-11-01; no behavior changed.
> **Revision:** 21 (frozen - rev 21 lands structured variants (`V { f: T, … }`, P46.2.u2) with their qualified construction `Enum.V { f: e, … }`, the braced pattern `.V { f: p, let g }` (P46.2.u14), the struct-literal diagnostics E0206/E0303, and the field product in exhaustiveness and or-patterns, and corrects the introspection surface of §2/§4 to the rev 14 `E.variant_count()`/`E.variant_index_of("Name")` form (the `meta.enum_*` names are retired), see CHANGELOG 2026-10-25;
> rev 20 requires the parentheses of the conditional binding: `if (let p = e)` / `while (let p = e)`, and makes the unparenthesized `if let`/`while let` the error E0014 (the rev 9 migration shim is retired), see CHANGELOG 2026-10-24;
> rev 19 lands integer range patterns (`lo..hi` / `lo..=hi`, each bound an integer literal with an optional leading `-`), with empty ranges rejected as E0314, see CHANGELOG 2026-10-23;
> rev 18 lands the `.Variant` **construction shorthand**: a leading `.name` in expression position, resolved by the type its position expects (fieldless only; the payload spelling stays `Enum.Variant(args)`), with **E0208** for a name the expected enum does not declare, **E0307** for a payload variant written bare, **E0301** for a non-enum expectation, and **E0306** for a value no expectation ever reaches - so Phase 51 `7.1`'s **P51-09** grammar blocker closes;
> rev 17 adds a note distinguishing conditional extraction (`if (let …)` / `match`) from required extraction (`try … else`), which targets only `Result<T,E>`/`T?` and does not extract arbitrary user enums;
> from `docs/design/phase_46_union.md` rev 2;
> rev 2 is the G07 core increment, rev 3 records the nested generic instance layout interaction, rev 4 lands `match` exhaustiveness over user-defined enums, rev 5 lands unreachable `match`-arm detection and resolves the `E0311`/`E4602` split, rev 6 lands or-patterns (`A() | B()`) with the binding-consistency rule `E4611`, rev 7 lands `match`-arm guards (`pat if cond => …`), rev 8 lands `else` fallback arms (`else => …`) with the `_`-vs-`else` distinction and the permitted-unreachable rule, rev 9 lands the target parenthesized conditional-extraction grammar (`if (let …)` / `while (let …)`) with the legacy unparenthesized `if let`/`while let` retained as a migration shim, rev 10 lands canonical leading-`.` variant patterns (`.Variant` fieldless and `.Variant(sub, …)` payload) at all pattern positions, lowering to the same `PatKind::Enum` as the legacy bare `Variant(...)` form (retained as a migration shim), canonicalizes the pretty-printer to leading-`.` output, and records the `E4609` constant/value-pattern rule as having no reachable trigger in the current grammar (a bare identifier is always a binding, closing the `Origin` trap), rev 11 lands per-enum drop glue (the `needs_drop_of` enum payload descent, the `Rvalue::EnumCtor` drop obligation, and a tag-dispatching recursive drop in both backends) and records/locks the already-precise per-enum GC trace, see CHANGELOG 2026-09-24;
> rev 12 lands or-patterns at nested pattern positions and at the conditional (`if (let …)` / `while (let …)` and legacy) positions, lowering through a recursive HIR decision tree with E4611 applied recursively and outer-domain-only coverage, see CHANGELOG 2026-09-24;
> rev 13 lands the compiler-known variant annotations `@extraction_target`/`@must_handle`: `EnumDecl`/`VariantDecl` carry attributes, a bare conditional binding (`if (let value = e)` / `while (let value = e)`) extracts the enum's canonical target payload post-substitution (one layer), declaration validation reports E4604 (more than one target), E4605 (the target is not a single canonical payload) and E4606 (variant-only annotation placed elsewhere), and the outer-domain rejection obligation `R(P) = D(T) \ M(P)` is enforced: E4603 (an `if (let …)` whose rejected set intersects `H(T)` needs a final explicit rejection path, `else {}` suffices) and E4607 (a `while (let …)` may not reject a `@must_handle` value; use `loop` with `match`), see CHANGELOG 2026-09-24;
> rev 14 adopts the enum-introspection surface — the type-as-receiver `E.variant_count()` / `E.variant_index_of("Name")` queries (mirroring `field_count`/`attr_index_of`) over the lexical `tables.enum_variants` order, distinct from the runtime representation tag, with a non-enum receiver reporting E0302 — and lands the bounded variant count/index part, leaving the `for type V of E.Variants` domain deferred, see CHANGELOG 2026-09-25;
> rev 15 lands literal patterns as explicit constant-equality tests (`PatKind::Literal` for integer/`bool`/`char` at `match` arms, or-pattern alternatives, the conditional `if (let …)`/`while (let …)` positions, and nested payload positions; the scrutinee type is unified and an integer literal is range-checked, and a `string` literal pattern is rejected with the new **E4613** because the language has no `==` lowering for `string`), lands **E4601** (a root bare binding in a `match` arm or conditional whose name exactly matches a variant of the scrutinee enum is an error with the note to write the explicit form (e.g. `.X`); the binding still binds and the root-or-pattern alternatives are inspected), and keeps **E4609** recorded as unreachable, see CHANGELOG 2026-09-25;
> rev 16 lands pattern-level `move` — a consuming payload binding of an owned local enum/`Result`/`Optional` (`.Variant(move x)`, `Ok(move x)`/`Err(move x)`, `if (let move x = e)`, `while (let move x = e)`) behind Phase 28's `--partial-moves` gate, with the payload sub-place moved and the source neutralized, see CHANGELOG 2026-09-25)

</details>
> **Dependencies:** Phase 4 (HIR), Phase 28 (partial/consuming moves), existing `read/write/move` access model (Phases 11–12), Phase 22 (generics for substituted extraction targets), Phase 35 (type/attribute metadata), Phase 42 (the `E.variant_count()` / `E.variant_index_of` introspection surface, rev 14)
> **Inputs:** enum declarations with variants and attributes; `match`/`if (let …)`/`while (let …)` sources
> **Outputs:** unified `TypedPattern` machinery, coverage/rejection analysis, `@extraction_target`/`@must_handle` semantics, exhaustive `match`, conditional extraction decoupled from nominal `Result`
> **Estimated effort:** 8–12 weeks

---

## 1. Objective

Introduce closed nominal algebraic enums and **one shared pattern compiler** consumed by exhaustive `match`, explicit variant patterns, conditional extraction (`if (let value = expr)`), conditional iteration (`while (let …)`), and native `T?` presence tests. `match` performs complete structural pattern matching; `if (let …)` performs conditional extraction or an explicit refutable pattern test; both normalize to the same typed pattern representation. Conditional extraction ceases to depend nominally on `Result` — without changing `?` propagation (out of scope).

**rev 17 — conditional vs required extraction.** This phase specifies **conditional** extraction only: `if (let …)` / `while (let …)` and `match` *test* a scrutinee and branch on whether the pattern matches. It does not define **required** extraction. Required extraction is `try expression else …` (Phase 1 syntax, Phase 3 typing), which *requires* the preferred value and makes the residual path explicit. `try` targets only `Result<T,E>` and `T?`; it does **not** extract an arbitrary user enum and never consults `@extraction_target`/`@must_handle`. The conditional forms in this phase are unchanged by `try … else`.

## 2. Scope

**In scope**
<a id="P46.2.u1"></a>
<a id="P46.2.u2"></a>
<a id="P46.2.u3"></a>

- `enum` declarations: fieldless, tuple-payload, structured variants; nominal `VariantDeclId = EnumDefId + VariantDefId`; recursion requires indirection. Rev 21: a structured variant `V { f: T, … }` has a payload of its fields in declaration order, laid out as a tuple payload; it is constructed only as `Enum.V { f: e, … }` (a field value is evaluated in declaration order, as in a struct literal; an unknown field is **E0206**, a repeated or omitted field is **E0303**), and a positional `Enum.V(…)` or a braced form on a tuple or fieldless variant is **E0307**. The leading-`.` construction stays as P46.2.u16 states.
<a id="P46.2.u4"></a>
<a id="P46.2.u5"></a>
<a id="P46.2.u6"></a>

- Representation: tag+payload / tag elision / niche / packing as implementation choices; `@repr(u8)` explicit discriminants for fieldless enums only; the lexical introspection `E.variant_count()` / `E.variant_index_of("Name")` (rev 14, not a runtime integer; rev 21 removes the earlier `meta.enum_index/count/variants` names).
<a id="P46.2.u7"></a>
<a id="P46.2.u8"></a>
<a id="P46.2.u9"></a>
<a id="P46.2.u10"></a>
<a id="P46.2.u11"></a>
<a id="P46.2.u12"></a>
<a id="P46.2.u13"></a>
<a id="P46.2.u14"></a>

- `match`: exhaustive (statement or expression); `else` as fallback arm (`_` stays a sub-pattern wildcard); guards (conservative for exhaustiveness); literal/range patterns; variant selection by leading `.`; bindings (**rev 24 deviation:** a bare identifier binds; `let` is not required except as the atom of the braced shorthand); field-name shorthand `.Move { let x, let y }`. Rev 21: a structured-variant pattern `.V { f: p, let g, … }` lists **every** field of the variant (**E0303** for an omitted or repeated one; `f: _` ignores a field), names only declared fields (**E0206** otherwise), and binds `let g` as `g: let g`; rev 29: a bare field name `g` binds it too (`g: g`), and a struct-shaped pattern without the leading dot is **E0401**; its payload is a product of the fields in declaration order, so exhaustiveness and or-pattern consistency treat it as a tuple payload. A positional `.V(…)` on a structured variant, or a braced form without fields on a tuple variant, is **E0307**.
<a id="P46.2.u15"></a>

- Pattern binding rule: *patterns test, `let` introduces bindings* in the design; **rev 24 deviation:** here a bare identifier in any pattern position binds, and `let x` appears only inside the braced-variant shorthand. Bare identifier in a conditional pattern = canonical extraction binding, never variant selection (capitalization/imports/resolution never decide it).
- `@extraction_target`: at most one per enum; single canonical payload; exactly one layer extracted (non-recursive); value identity post-substitution. Rev 22: declaration-site metadata for **user and library** enums; the compiler-known `Result`/`Optional` do not need it (their target is built in).
- `@must_handle`: rejection obligation defined over the rejected set — required when `R(P) ∩ H(T) ≠ ∅`; an explicit rejection path (`else {}` suffices) acknowledges without requiring payload use; `else if` chains must end in a final rejection path.
- Coverage engine: rejected outer-domain set `R(P) = D(T) \ M(P)`, outer domain only (never through nested payloads).
- Ownership: default conditional access `read`; RHS `move` consumes the whole scrutinee before branch selection (never reverses on match failure); pattern-level `move` follows partial-consuming moves (Phase 28). Rev 16: a direct payload `move` binding of an owned local enum/`Result`/`Optional` (`.Variant(move x)`, `Ok(move x)`/`Err(move x)`, `if (let move x = e)`, `while (let move x = e)`) moves the payload sub-place and neutralizes the source field.
- Native `Optional`: synthetic `present(T)` target; `H(T?) = ∅`; `none` is a runtime value, distinct from `Uninitialized` (Phase 45); extraction/absence has no truthiness.
- Native `Result<T,E>` (rev 22): `Ok(T)`/`Err(E)` are compiler-known (the prelude type of Phase 3's type system); conditional extraction, `match` and required extraction (`try … else`) recognize it **without** a declaration-site annotation, and `Result.Ok(…)` is the same constructor the prelude provides. It is not an arbitrary library enum, so invariant 8's metadata rule does not apply to it.
- Parser migration to the target grammar (parenthesized `if (let …)` form) with dedicated acceptance tests; both backends agree.

**Out of scope** (frozen as non-goals this phase, see §12)
- `?` propagation protocol, residual conversion, general extraction trait (`Try`-like).
<a id="P46.2.u19"></a>

- Nested-optional semantics (`T??`), multi-payload extraction targets, generalizing guards into theorem proving, non-enum user-type extraction, `@non_exhaustive` (else covers forward compatibility).

## 3. Data model

```text
TypedPattern  = sum { Literal | Range | Variant{variant, fields} | Struct | Tuple | Wildcard | Binding }
PatternContext = sum { MatchProgram | ConditionalProgram }     // source grammar modes, one IR down
CanonicalExtraction { enum_type, target_variant, payload_mapping } → normalized to VariantPattern
VariantDeclId = EnumDefId + VariantDefId
ExtractionTarget(T) = { declaration = annotated variant, output = payload after Substs }
H(T) = set of values of @must_handle variants.
Coverage(T, P): M(P) = values matched; R(P) = D(T) \ M(P); exhaustive iff R(P) = ∅; rejection path required iff R(P) ∩ H(T) ≠ ∅.
```

Source syntax keeps two modes (`AstMatchPattern`, `AstConditionalPattern`) that normalize to one `TypedPattern`. Canonical extraction is resolved before/while constructing typed patterns, so later passes never special-case it.

Rev 6: `Or` is a **source-level combinator** on the pattern tree
(`PatKind::Or(Vec<Pat>)`), not a `TypedPattern` node. Normalization expands it
to the union of its alternatives' matched value sets; the typed sum stays
`Literal | Range | Variant | Struct | Tuple | Wildcard | Binding`. Variables
bound by an or-pattern must be consistent across alternatives: the same name
set with equal payload types (else **E4611**, §7).

## 4. Interfaces

<a id="P46.5.5"></a>

- **To parser/AST:** `if (let p = e)` / `while (let p = e)` with `ConditionalBinding := 'let' ConditionalPattern '=' Expression`; conditional pattern = bare binding (canonical) or `.Variant(...)`; constants/paths use an explicit distinct form (leading `.` or qualified path — no bare-identifier constant comparison, closing the `Origin` trap).
- **To resolve/ty:** variant attribute validation declared-site only (multiple targets E-error; non-single-payload target rejected; `@must_handle` any variant, orthogonal to target — `@extraction_target @must_handle Accepted(T)` is legal for inverted patterns); target resolved after generic substitution.
- **To Phase 28:** whole-scrutinee RHS `move` transitions the binding to `Moved` in *all* successors (success or rejection) before selection; pattern-level `move payload` follows partial/consuming-move semantics and reinit rules.
- **To ownership/liveness/drops (Phases 9–10, 16):** success and rejection paths each destroy owned values exactly once; `match`-arm locals are normal locals.
- **To codegen (C + LLVM):** patterns lower to one decision-tree/DAG machinery (branch/switch/bit-test strategies allowed, semantics unchanged); no duplicated side-effecting RHS; backend equivalence required on branch/move-state/destruction count.
- **To Phase 35/42:** `@repr(u8)` discriminants are a representation attribute (interaction with Phase 32 rules); `E.variant_count()` / `E.variant_index_of("Name")` are the Layer B introspection APIs (rev 14, no ABI implication; rev 21 corrects the earlier `meta.enum_*` names here).

## 5. Algorithm

Following the design's implementation stages (§43), each a verifiable increment:

<a id="P46.5.1"></a>

1. **Grammar** — distinguish canonical binding vs `.Variant` patterns vs constants/paths; parenthesized control surface; parser migration tests.
2. **Declarations** — parse/validate `@extraction_target`, `@must_handle`; duplicate/invalid placement errors at declaration site.
3. **Typed patterns** — normalize match + conditional source patterns into shared `TypedPattern`.
4. **Canonical extraction** — resolve target post-substitution; reject multi-payload target (no silently-invented tuples); one-layer rule (inner `T?`/`Result` stays intact).
5. **Coverage engine** — compute `M(P)` per arm in source order for linear-pattern domains; rejected set over the outer domain only; guards: coverage `covered ∩ (guard may be false)` conservative, optimization proofs never relax language exhaustiveness.
6. **Ownership** — apply `read`/`write`/`move` semantics; whole-RHS `move` before branch selection; exactly-once destruction per path (early `return`/`break`/`continue` included).
7. **`while (let …)`** — scrutinee re-evaluated each iteration; shorthand permitted only when `R(P) ∩ H(T) = ∅`, otherwise explicit `loop` + `match` termination is required.
<a id="P46.5.8"></a>

8. **Optional integration** — `T?` participates via synthetic presence target; `none` literal; one-layer extraction. The presence target has **no dotted spelling** (rev 27): `some(v)` binds the payload and `none` is the absent arm, also for `Result`'s `Ok(v)`/`Err(e)`; `.some`, `.none`, `.Ok` and `.Err` are **E4614**.
9. **Result and Optional are compiler-known types** (rev 22). Conditional extraction stops depending *nominally* on `Result`: any enum with `@extraction_target` extracts, so a user enum, a library enum and a compiler-known type use one rule. `Result<T,E>` (`Ok`/`Err`) and `Optional<T>` (`present`/`none`) keep their built-in shapes and extraction — they belong to the type system, not to annotations the standard library must declare (`core.result` stays a comment saying `Result<T,E>` is compiler-provided) — so this phase performs **no migration** of `Result` into an annotated `std` enum. Required extraction (`try … else`) keeps targeting only `Result<T,E>`/`T?` (invariant: §2 rev 17).
<a id="P46.5.10"></a>

10. **Backends + diagnostics** — backend equivalence suite; targeted diagnostics with notes (e.g. `note: to test enum variant Rejected, write .Rejected`).

> _Estado de implementação: ver [status](../status/phase-46.md#7-movido-da-spec)._

<a id="P46.2.u16"></a>

> **Delta (rev 18):** the `.Variant` **construction shorthand** - a leading `.name` in
> *expression* position, resolved by the type its position expects. Fieldless variants
> only: a payload is written with the qualified `Enum.Variant(args)` form. Resolution
> happens at the coercion funnels every expected-type site routes through
> (`expect_coerce_value` / `check_arg_coerced`), so the expectation is authoritative and
> two enums that share a variant name stay distinct - the property a bare-name lookup
> cannot give. Rejections: **E0208** (a name the expected enum does not declare),
> **E0307** (a payload variant written without its arguments), **E0301** (the
> expectation is not an enum), and **E0306** (no expectation ever reached the value,
> reported once at `finish`).

## 6. Invariants

Normative core rules (design §45, items 1–24) are frozen verbatim; key verifier-visible ones:
<a id="P46.6.1a"></a>
<a id="P46.6.1b"></a>
<a id="P46.6.1c"></a>

1. `match` is exhaustive — `R(P) = ∅` or final `else`; unreachable specific arm is an error; unreachable `else` arm is permitted.
<a id="P46.6.2"></a>

2. One `TypedPattern` engine; canonical extraction normalizes to an ordinary `VariantPattern` before lowering.
<a id="P46.6.3"></a>

3. RHS evaluated exactly once (`match`, `if (let)`, each `while (let)` iteration); no backend duplication of side effects.
<a id="P46.6.4a"></a>
<a id="P46.6.4b"></a>
<a id="P46.6.4c"></a>
<a id="P46.6.4d"></a>

4. `@extraction_target`: ≤ 1 per enum, single canonical payload, one layer, no recursion.
<a id="P46.6.5a"></a>
<a id="P46.6.5b"></a>
<a id="P46.6.5c"></a>

5. Rejection path required iff `R(P) ∩ H(T) ≠ ∅`; `else {}` satisfies it; unterminated `else if` does not.
<a id="P46.6.6a"></a>
<a id="P46.6.6b"></a>
<a id="P46.6.6c"></a>

6. Whole-scrutinee `move` never reverses; pattern-level `move` obeys Phase 28; exactly-once destruction on every path.
7. No variant interpretation by capitalization/imports/resolution; leading `.` mandatory for variant intent.
<a id="P46.6.8a"></a>
<a id="P46.6.8b"></a>

8. No arbitrary-**library** enum compiler knowledge: an enum declared in a package — the standard library included — is handled through the declared `@extraction_target`/`@must_handle` metadata, exactly like a user enum. The compiler-known exceptions are the language's own types, `Optional<T>` (synthetic `present` target) and `Result<T,E>` (`Ok`/`Err`), whose shapes and extraction belong to the type system (rev 22). No truthiness; `none` (runtime value) ≠ `Uninitialized` (lifecycle state).
9. Extraction metadata compatibility is not uniform: adding first target ≈ non-breaking; removing/changing target or payload breaking; adding `@must_handle` source-breaking (design §37).

---

## 7. Diagnostics — reserve `E46xx`

<a id="P46.2.u18"></a>

| Code | Meaning |
|---|---|
| E4601 | ambiguous-looking variant name (binding where variant likely intended; `note: write .Rejected`). Rev 26: the compiler-known optional's payload constructor counts, so a root binding named `some` against `T?` is the same error (`note: write if (let v = o), or some(v) in a match`) |
| E4602 | unreachable/unused `match` arm (a specific arm no value can select: after an irrefutable `_`/binding, or a duplicate variant arm) |
| E4603 | conditional extraction may reject with a `@must_handle` variant — explicit rejection path required |
| E4604 | enum declares more than one `@extraction_target` |
| E4605 | `@extraction_target` does not define a single canonical payload |
| E4606 | invalid attribute placement (variant-only annotations elsewhere) |
| E4607 | `while (let …)` may terminate through a `@must_handle` variant (`note: use loop with match …`) |
| E4608 | invalid discriminant usage (`@repr` on payload enum) |
| E4609 (reserved, no emitter) | constant/value pattern requires explicit form (qualified/`.` path, not bare identifier) |
| E4610 (reserved, no emitter; Phase 28 E2507/E2508/E2509 report the move obligations) | RHS `move` of non-`Movable` scrutinee / move-obligation errors in pattern contexts |
| E4611 | inconsistent or-pattern bindings (alternatives must bind the same names with equal payload types) |
| E4612 | `else` fallback arm cannot carry a guard (`else if …`); a guarded fallback would cover nothing |
| E4613 | literal pattern has no constant-equality lowering for its type (currently `string`; use an explicit comparison) |
| E4614 | dotted variant pattern against a compiler-known `Optional`/`Result` (`.some(v)`, `.none`, `.Ok(v)`, `.Err(e)`); the leading `.` is the user-enum spelling (`note: write some(v)` / `none` / `Ok(v)` / `Err(e)`) |

Diagnostic split (rev 5): a **non-exhaustive** `match` over a user-defined
enum reports **E0311** — phase-03's "non-exhaustive pattern for the
scrutinee", shared with that phase's general pattern coverage — listing the
uncovered variants. **E4602** covers the orthogonal **unreachable/unused arm**
case: an arm after an irrefutable `_`/bare binding, or a variant already
covered by an earlier arm; it is reported at the offending arm's span. An
unreachable `else` fallback arm remains permitted (invariant 1); `else`-arm
parsing is pending. This resolves the rev-2-era reservation of E4602 for an
"incomplete" `match`.

Rev 8 freezes the `else` fallback arm (`else => block`, §6 invariant 1). An
unguarded `else` covers the whole outer domain like an irrefutable
`_`/bare-binding fallback, so it satisfies E0311 coverage and lowers as the
final fallback branch. A single trailing `else` is permitted even when the
domain is already fully covered (the permitted-unreachable rule); any arm after
an `else` — including a second `else` — is unreachable and reports E4602. An
`else` arm with a guard is rejected with **E4612** (a guarded fallback would
cover nothing). `else` is an arm-level marker, not a `PatKind`; `_` remains a
sub-pattern wildcard.

Wording intent per design §41 (source-level intent, not compiler terminology). Exact numeric assignment may batch-set during implementation; wording is frozen, numbering may be renumbered once (record in CHANGELOG).

## 8. Test plan

Required acceptance tests (design §44) as the golden matrix, each in compile-fail/run-pass/mir-check categories:
- binding vs fieldless `.Variant`; explicit payload variant (`if (let .Accepted(value) = …)`); canonical extraction.
- exactly-once RHS evaluation (side-effecting count test); optional one-layer extraction (`Result<User?, E>` → `User?`).
- multiple rejected variants (coverage correctness); `@must_handle` missing rejection path; empty `else {}` acknowledgement; incomplete `else if` chain.
- whole-value `move` (scrutinee `Moved` in both branches); pattern-level `move` legality/rejection matrix (Phase 28 alignment).
- temporary destruction counts (success + rejection), early exits (`return/break/continue`), `while (let)` optional vs mandatory rejection.
- backend equivalence: both backends agree on branch/evaluations/move state/destructor count/payload lifetime.
- unit: coverage algebra (fixtures for `M(P)`, `R(P)`, `H(T)` over nested patterns and ranges), post-substitution target resolution.
- a bare negative integer literal pattern is the degenerate inclusive range (`tests/patterns/negative_literal_pattern.tn`, which exercises a `match` arm and `if (let …)`), and a negative pattern against an unsigned scrutinee is E0314 (`negative_literal_pattern_unsigned_e0314.tn`).

> **G07 core delta (rev 2):** construction surface (`Enum.Variant(args)`
> incl. fieldless `Color.Red`), tag+payload layout, `EnumCtor` MIR
> coverage (new-variant record above), and explicit non-goals (coverage
> engine, match exhaustiveness, guards, or-patterns, extraction,
> `T.Variants`, enum drop glue + precise GC tracing → follow-up with
> G06-adjacent lifecycle work). Acceptance for this increment: run-pass
> `tests/enums/` fixtures on both backends, compile-fail arity/type
> fixtures, `check_both` differential, layout unit tests.
>
<a id="P46.2.u17"></a>

> **G07 core delta (rev 6):** or-patterns (`A() | B()`) at the `match`-arm
> pattern position. `PatKind::Or` is parsed at the lowest pattern precedence;
> coverage unions the alternatives (irrefutable alternative ⇒ whole domain;
> enum alternative ⇒ its variant) while E0311/E4602 keep their rev-5 meanings;
> HIR lowering desugars an or-arm to one arm per alternative sharing the body.
> Binding consistency is frozen: alternatives must bind the same names with
> equal payload types, else E4611. Or-patterns inside nested positions and at
> the conditional (`if let`/`while let`) positions are follow-up work.
>
> **G07 core delta (rev 7):** `match`-arm guards (`pat if cond => …`). The
> guard is parsed at the arm position after the whole pattern and printed back;
> it is checked as `bool` with the pattern's bindings in scope. It does not
> contribute to coverage (§5.5 conservative), so a guarded arm never counts
> toward E0311 coverage and never establishes the irrefutable fallback; an arm
> after an earlier irrefutable arm still reports E4602. HIR lowering checks the
> guard after binding the pattern and routes a false guard into the remaining
> arms; the guard-false and variant-miss paths each lower the tail, so the
> body runs exactly once at the cost of a duplicated tail (roughly `O(2^k)` for
> `k` guarded arms). Conditional-position guards are not parsed.
>
> **G07 core delta (rev 8):** `else` fallback arms (`else => block`). The
> `else` keyword is parsed at the `match`-arm pattern position only and is
> represented as an arm-level marker (`MatchArm::is_else`), never as a
> `PatKind`; `_` stays a sub-pattern wildcard. An unguarded `else` covers the
> whole outer domain (exhaustiveness satisfied, lowering fallback); a single
> trailing `else` is permitted even when earlier arms already cover the domain
> (invariant 1), while any arm after an `else` — including a second `else` —
> reports E4602. An `else` with a guard reports E4612. Acceptance: run-pass
> `else` fallback and `else`-satisfied exhaustiveness, compile-fail E0311 (no
> `_`/`else`), E4602 (arm after `else`), E4612 (guarded `else`), and a C/LLVM
> `check_both` differential asserting byte-identical stdout.
>
> **G07 core delta (rev 9):** the target parenthesized conditional-extraction
> grammar `if (let p = e) block` / `while (let p = e) block`. The `let p = e`
> binding parses inside the construct's condition parentheses and lowers to the
> same `StmtKind::IfLet`/`StmtKind::WhileLet` the legacy unparenthesized
> `if let`/`while let` produces, so no new AST/HIR/MIR node and no lowering
> change is introduced; all conditional pattern forms the legacy form parses
> (bare binding incl. `Optional`, `Ok`/`Err`, `none`, user-enum `Variant(sub…)`)
> transfer unchanged. Both surfaces are accepted: the parenthesized form is
> canonical and the unparenthesized form is a legacy migration shim (no
> deprecation diagnostic). Acceptance: run-pass parenthesized `if (let …)` and
> `while (let …)` over `Optional` and a user enum, a compile-fail malformed
> parenthesized form (`E0002`), parser unit tests, and a C/LLVM `check_both`
> differential asserting byte-identical stdout, with the existing
> unparenthesized fixtures kept green.
>
> **G07 core delta (rev 10):** canonical leading-`.` variant patterns.
> `parse_pattern_atom` accepts `.Variant` (fieldless) and `.Variant(sub, …)`
> (payload) and lowers both to the same `ast::PatKind::Enum` the bare legacy
> `Variant(...)` form produces, so resolution, checking, coverage, HIR binding,
> ownership, MIR lowering and both backends are shared. The forms are available
> wherever `parse_pattern_atom` is reached — `match` arms (including or-pattern
> alternatives and nested positions) and the conditional `if (let …)` /
> `while (let …)` positions. The bare `Variant(...)` form is retained as a
> legacy migration shim (no deprecation diagnostic). The canonical pretty
> printer emits the leading `.` for every `PatKind::Enum` (fieldless variants
> without payload parentheses, e.g. `.Red`), so `tn fmt`/`--emit-ast` output is
> canonical and re-parsable. The **E4609** constant/value-pattern rule is
> recorded as unreachable in the current grammar: a bare identifier in any
> pattern position is a binding, so no silent constant comparison (the `Origin`
> trap) exists; `E4601` remains follow-up. Acceptance: run-pass leading-`.`
> fieldless/payload `match` and conditional fixtures (plus a bare identifier
> naming a same-named constant still binding), a compile-fail leading-`.`
> unknown-variant (`E0208`) fixture, parser/pretty unit tests, and a C/LLVM
> `check_both` differential asserting byte-identical stdout, with the existing
> bare-form fixtures kept green.
>
> **G07 core delta (rev 11):** per-enum drop glue and recorded precise GC
> tracing. `ty::needs_drop_of` descends an enum's per-variant payload types
> (`enum_payload_tys`) instead of `type_fields_of` (which is empty for enums),
> so an enum with any droppable payload is a drop obligation while a fieldless
> enum is not; `type_properties`/`derive_relocation` and the global-live
> obligation inherit this. `analyses::mir_drops::produced_owned` recognizes
> `Rvalue::EnumCtor` with the aggregate all-or-nothing rule, so an enum built
> from owned payloads gets exactly one guarded `Drop`/`DropIfFlag` (a literal
> `string` payload is never freed). Both backends' recursive `emit_drop_value`
> gain a `TyKind::Enum` arm that switches on the tag and drops only the active
> variant's owned payload fields (LLVM via the canonical field offsets, C via
> the union designators), mirroring the trace; `tn_dealloc` is currently a
> runtime no-op, so the closed defect is the missing structural obligation/glue.
> The per-enum GC trace was already tag-precise in both backends (rev 2,
> `emit_slice_descs` walks enum elements through `emit_trace_value`) and is now
> locked with nested forced-GC fixtures; no scanner change is made. A
pre-existing LLVM defect that blocked pointer-typed enum payloads
(`class`/`interface`/`ptr`) is also fixed: the ctor/read emitted
`bitcast ptr … to ptr*`, invalid under opaque pointers, so such payloads now
store/load directly through the field address. Acceptance:
> run-pass scope-drop and nested fixtures, `ty`/`analyses` unit tests, and
> C/LLVM differentials asserting byte-identical stdout plus the emitted
> tag-dispatching glue.
>
> **G07 core delta (rev 12):** or-patterns at nested and conditional positions.
> `parse_pattern` reaches every sub-pattern position (variant arguments,
> `Result` sub-patterns, tuple elements, struct fields) and the conditional
> binding position (`if (let …)` / `while (let …)` and the legacy shims). The
> binding-consistency rule (E4611) applies recursively; binding collection reads
> an inner `Or` through its first alternative so an enclosing alternative is not
> spuriously inconsistent. Coverage stays outer-domain-only, so a nested
> or-pattern inside a variant payload adds no spurious `E0311`; the `E4602`
> unreachable-arm check is refined so a variant arm whose payload sub-patterns
> are refutable at depth only *partially* covers its variant — a later
> same-variant arm is unreachable only after an earlier *full* cover
> (`.Wrap(x)` then `.Wrap(.A())` still reports `E4602`; `.Wrap(.Text(s))` then
> `.Wrap(.Empty())` does not).
> HIR lowering gains a recursive decision tree (`lower_conjuncts`): a pattern
> containing a nested product or a nested `Or` tests the tag, projects the
> payload (`Payload`/`TupleField`), recurses into the sub-patterns, and falls
> through to the remaining arms on any sub-test failure; `Or` splits into
> alternatives against the same value sharing one runtime body evaluation. Flat
> single-level patterns keep the existing lowering verbatim. `lower_if_let`/
> `lower_while_let` route or-pattern/nested-product conditionals through the same
> matcher, and `while (let …)` re-evaluates the scrutinee each iteration and
> breaks on a failed pattern. Nested `E0401` is relaxed to admit
> `Enum`/`Result`/`Or`/`None`/`Tuple`; nested struct and literal patterns remain
> unsupported. Acceptance: run-pass nested-payload, tuple-sub-pattern,
> conditional, generic-nested, nested-in-or, and same-variant-split fixtures; a
> compile-fail nested `E4611` and an `E4602` after a full variant cover; and a
> C/LLVM `check_both` differential asserting byte-identical stdout.
>
> **G07 core delta (rev 15):** literal patterns are explicit constant tests.
> `PatKind::Literal` (integer/`bool`/`char`; the parser does not produce a
> float pattern) is type-unified with the scrutinee (E0301 otherwise) and an
> integer literal is range-checked against a concrete integer scrutinee
> (E0314). Lowering emits `value == literal` in the flat matcher, in the
> recursive decision tree (for or-pattern alternatives and nested payload
> positions), and in `lower_if_let`/`lower_while_let`; the flat matcher no
> longer treats a trailing literal arm as an unconditional fallback, and the
> tree's final-unguarded-arm shortcut is skipped for a literal-containing
> pattern. Nested `E0401` is relaxed to admit `Literal`; a literal stays
> refutable-at-depth (`pattern_irrefutable_deep`), so a variant arm with a
> literal payload remains a *partial* cover and a later same-variant arm is not
> spuriously E4602. A `string` literal pattern is rejected with the new
> **E4613**: the language has no `==` lowering for `string`. **E4601**
> (ambiguous-looking variant name) fires on a bare binding at the *root* of a
> `match` arm or conditional pattern — including the alternatives of a root
> or-pattern — whose name exactly matches a variant of the scrutinee user enum;
> the binding still binds and the note tells the author to write the explicit
> form (`.X`). **E4609** stays recorded as unreachable (a bare identifier is always a
> binding; literals are already explicit). Acceptance: run-pass
> `literal_match.tn`, `literal_nested.tn`, `literal_or_conditional.tn`;
> compile-fail `literal_type_mismatch.tn` (E0301), `literal_range.tn` (E0314),
> `literal_string_unsupported.tn` (E4613),
> `ambiguous_variant_binding.tn`/`ambiguous_variant_match.tn` (E4601); and a
> C/LLVM `check_both` differential asserting byte-identical stdout.
>
> **G07 core delta (rev 16):** pattern-level `move` (Phase 28 I5/I7), behind the
> `--partial-moves` gate. A `move` binding of a **direct payload** of an owned
> local enum/`Result`/`Optional` — `.Variant(move x)`, `Ok(move x)`/
> `Err(move x)`, the canonical conditional `if (let move x = e)`, and
> `while (let move x = e)` — lowers to the new `Rvalue::MovePayload { base,
> variant, index, ty }`. The payload sub-place is a `Projection::Payload
> { variant, index }` step in the ownership lattice, so the scrutinee is
> partially moved on the success path and unchanged on a rejection path (§2
> "pattern-level `move` follows partial-consuming moves"); re-reading the
> moved payload reports **E2507** and a whole-aggregate use reports **E2508**.
> Codegen zeroes the source payload field (C `payload_lvalue` / LLVM
> `zero_payload_slot`), so the tag-directed aggregate drop and the moved
> binding each free exactly once and a sibling variant's payload is unaffected.
> A whole-value pattern `move x` over a user enum without an extraction target
> is an ordinary whole-local move of the owned base. A nested payload move
> (`.Wrap(.Inner(move x))`, or-pattern payloads) or a non-local/
> compiler-materialized scrutinee (`match (make())`, `match (s.o)`) reports
> **E2509**; a `Copy` payload stays a copy (§5.2). The parser gates every
> consuming pattern behind `--partial-moves` (**E0011** when off). Acceptance:
> run-pass `pattern_move_{payload,conditional,drop,copy_payload}.tn`;
> compile-fail `pattern_move_{use_after,use_after_conditional,nonlocal_unsupported,nested_unsupported}.tn`
> and `tests/lexer/deferred_pattern_move.tn`; `analyses` sub-place/E2507 unit
> tests; and C/LLVM `check_both` differentials `pattern_payload_move_differential`
> / `pattern_payload_move_conditional_differential`.
>
> **G07 core delta (rev 19):** integer range patterns. A range pattern is
> `lo..hi` (upper bound excluded) or `lo..=hi` (upper bound included), using the
> phase-01 range operators (§5.2). Each bound is an integer literal, optionally
> preceded by one `-`; the sign belongs to the bound, so a bare negative literal
> pattern (`-1 =>`) is still outside this rule and stays a parse error. Only the
> two-bounded forms are range patterns: `..hi`, `lo..`, and `..` are a parse error
> (E0002). `char` bounds are not supported in this revision. The scrutinee must be
> an integer type (E0301 otherwise), and each bound is range-checked against it
> (E0314, as for a literal pattern). An empty range (`lo >= hi` for `..`, `lo > hi`
> for `..=`) is a compile-time error reported as **E0314**; §7 reserves no dedicated
> code for it, and reserving one is an open decision (§12). A range matches `x`
> when `lo <= x < hi` (or `lo <= x <= hi`). Lowering reads the materialized
> scrutinee and emits those comparisons in the flat matcher, the recursive decision
> tree, and the conditional positions, as for a literal. A range covers no variant
> or finite domain value by itself, so an integer `match` still requires an
> unguarded `_`/`else` arm (E0311 otherwise). Ranges are accepted wherever a
> literal pattern is: `match` arms, or-pattern alternatives, `if (let …)`/
> `while (let …)`, and nested payload positions.
>
> **G07 core delta (rev 20):** the conditional-binding parentheses are required.
> The statement forms are `if (let p = e) block`, `else if (let p = e) block`
> and `while (let p = e) block`. The unparenthesized `if let p = e block` and
> `while let p = e block` are no longer a migration shim (rev 9): they are
> **E0014**, the code the other missing-parenthesis conditions use (phase 01
> rule 8), with the message "`if` requires parentheses around its condition" (or
> `while`) and a note showing the parenthesized form. The parser reports the
> error once and reads the binding as if it were parenthesized, so the body is
> still checked and no cascade follows. Lowering, AST, HIR, MIR and both backends
> are unchanged. Acceptance: compile-fail E0014 for the unparenthesized form
> (`tests/control/if_let_paren_required.tn`), run-pass for `if (let …)`,
> `else if (let …)` and `while (let …)` on both backends, and the parser unit
> tests. Rev 9 and rev 10 paragraphs above are kept as history.

## 9. Acceptance (DoD)

1. All 24 normative core rules (design §45) hold and are verifier-checked.
2. All design §44 acceptance categories pass on both backends.
3. Conditional extraction no longer consults nominal `Result`: any enum with `@extraction_target` extracts, and the compiler-known `Result`/`Optional` keep their built-in shapes and extraction (rev 22); `Ok/Err` surface unchanged.
4. Exhaustive `match` (previously absent) diagnoses missing cases; `else` fallback works for forward compatibility.
5. Parser migration acceptance tests pass; legacy parsing no longer accidental.

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Coverage engine complexity (first coverage machinery in the codebase) | restrict to nominal closed enums + literals/ranges first; general `Venn`-set algorithm unit-tested before integrating |
| Phase 28 not started — pattern-level `move` depends on partial moves | stage: ship `read`/whole-`move` only; gate pattern-level `move` behind Phase 28 landing; keep frozen rule 14 ready |
| Legacy `Ok(x)/Err(e)` conditional patterns regress | migration shim: parse to synthetic variant patterns, deditive `.Ok`/`.Err` tests retained through migration |
| Divergence of the two grammar modes | one `PatternContext` enum over one pattern tree; divergence caught by roundtrip/`pretty` tests |
| Guard-coverage nontermination | guards use conservative "may fail" domain algebra only; no SMT in this phase |

## 11. Frozen decisions

The design's §45 normative rules 1–24 are frozen (enums closed/nominal; exhaustive match incl. statements; `else` fallback vs `_` wildcard; leading-`.` variants; explicit `let` in match; canonical extraction by `@extraction_target`; one-layer extraction; one `TypedPattern`; single RHS evaluation; default access `read`; whole-RHS `move` semantics; pattern-level `move` via partial-move model; `@must_handle` local obligation; `R(P) ∩ H(T) ≠ ∅` rule; outer-domain-only coverage; guards conservative; `while (let)` gate; optional present/none extraction; no implicit truthiness; `none` runtime value vs `Uninitialized` lifecycle state; no `?` generalization; exactly-once destruction).

Ship-stage dependency: `read`-extraction, exhaustive match, attributes, coverage, whole-RHS `move`, optional integration, and `Result` migration are unconditional; pattern-level `move` lands with Phases 28's mechanics.

## 12. Open decisions (design §46 — intentionally not frozen)

1. Nested optionals `T??` (existence/representation).
2. Generic `?` propagation protocol and arbitrary residual/error-type
   conversion — **closed as a non-goal (rev 17):** postfix `?` is removed;
   required extraction is `try … else` (Phase 1/3) and error transformation is
   the explicit `Result.map_error` / `else` handler path. No generalized
   extraction trait is introduced.
3. `@must_handle` final name (candidate `@must_acknowledge`).
4. Guard-based advanced exhaustiveness reasoning.
5. Multi-payload extraction targets (canonical tuple rule if ever allowed).
6. Generalized conditional extraction for non-enum user types.

None of these may be inferred from implementation shortcuts during Phase 46.
