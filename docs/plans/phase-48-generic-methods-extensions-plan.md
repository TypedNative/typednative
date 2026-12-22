# Phase 48 Feature Plan — Generic Methods and Extensions

**Status:** PARTIALLY READY for Specification drafting; not a frozen phase.  
**Source:** `docs/design/typednative_phase_48_generic_methods_generic_extensions.md`, Draft Design Revision 2.\
**Plan role:** Rule inventory and decision gate under `docs/design/AUTHORING.md`, not an implementation task list or a normative Specification.

## 1. Scope, dependencies, and boundaries

Specify generic methods, generic/const-generic `extension` blocks, conditional applicability, named extensions, explicit activation, qualified calls, definition-site generic resolution, diagnostics, and the source migration from the current Phase 24/43 extension lookup. Preserve static dispatch, explicit `implements`, explicit overload groups, and receiver access rules. Do not merge `extension` with `extends`; the separate Phase 48b draft is outside this Plan.

The fixed-array/const-generics Design is now the **adopted Phase 54 specification draft** (`docs/design/typednative_phase_47_fixed_arrays_const_generics.md`; Revision 3 adopts identifier **Phase 54** and keeps the historical 47 filename for links — that name is not frozen async Phase 47). Type-generic rules can be specified independently; the const-parameter, const-predicate, and `Array<T, N>` portions consume Phase 54's adopted §23 predicate/normalization contract rather than defining a second solver. Method-level `where` remains the surface that feeds **G10** (Phase 42). Phases 24, 27, 42, 43, and 44 provide the current method, object-safety, predicate, module, and identity rules. Frozen Phases 24 and 43 remain authoritative until revised through the spec-change workflow.

**Non-goals:** specialization priority, negative extension constraints, arbitrary user-code execution during lookup, extension state/fields, package-wide ambient activation, reexports, wildcard imports, generic virtual/interface-object dispatch, and runtime extension lookup (Design §51).

## 2. Imported decisions and Decision Matrix

The Design's §50 lists **candidates** to freeze, not already-frozen rules. The target classifications below describe the proposed Specification after adoption. Until adoption, each proposed change is gated by the source Design and required phase revisions.

| ID | Proposed decision and source | Target class | Current gate / prospective rule |
|---|---|---|---|
| P48-01 | `extension` alone associates behavior; block and method generics have distinct scopes (§§1–4, 50.1–4). | CLOSED | Specify grammar, shadowing rejection, and receiver-first inference. |
| P48-02 | Every block generic is structurally inferable from the receiver; block/method predicates control applicability at their own levels (§§2, 5–9, 50.5–7). | CLOSED | Const portions wait on the adopted const-generics and predicate contract. |
| P48-03 | Repeated receiver parameters express equality; no implicit specificity or receiver-access priority (§§9–12, 50.7–11). | CLOSED | Preserve Phase 24 overload tiers; overlapping candidates without an explicit rule are ambiguous. |
| P48-04 | Extension/method declaration identity is stable across aliases; concrete instance identity includes both substitution sets (§§13, 21). | CLOSED | Align nominal identity with Phase 44; physical code identity may also use `CompilationInstanceId`. |
| P48-05 | Local declarations and explicitly imported named exported extensions alone activate receiver-dot lookup (§§14–23, 50.12–21). | CLOSED | **Source-breaking change:** Phase 43 currently activates methods through a direct containing-module import. Revise Phases 24/43 and record migration before freezing. |
| P48-06 | Explicit qualified calls select a named extension without activating receiver-dot lookup (§24, §54). | CLOSED | Preserve export, receiver, predicate, access, and argument checks. |
| P48-07 | Generic bodies retain definition-site resolution; caller imports add no candidates (§§25–29, 47, 50.22–24). | CLOSED | Specify behavior with deferred predicates and concrete substitutions. |
| P48-08 | Extension calls are statically resolved; generic interface methods cannot form dynamic interface values (§§30–32, 50.25, 54). | CLOSED | Reuse Phase 27 E2506 and explicit `implements`. |
| P48-09 | Internal `ExtensionDecl`, resolution-environment storage, and HIR representation (§§45–47). | INTERNAL | Require stable observable identity and definition-site behavior, not those particular structures. |
| P48-10 | Features listed in §51, including specialization and generic virtual dispatch. | DEFERRED | Current ambiguity and object-safety rules must fully define v1 without them. |
| P48-11 | Final const-generic spelling, normalization, proof and diagnostics (§§7–8; Phase 54 §23). | **CLOSED (G14)** | Resolved by adopting Phase 54: const parameters are `usize`-only; type equality is evaluate-when-concrete or canonical-structural; the bounded predicate grammar and required normalization are Phase 54 §23 + ledger `P54-01`/`P54-12`/`P54-13`. Phase 48 consumes this contract and defines no separate solver. |
| P48-12a | Adoption direction: explicit named-extension import activation replaces containing-module activation (§§14–23, 41–44, 53). | **RESOLVED (G14)** | Adopted as the target model: local declarations plus explicitly imported named exported extensions alone activate receiver-dot lookup. |
| P48-12b | Frozen Phase 24/43 source migration to that model (§§36–44, 53). | **OPEN (bounded)** | Owner: language/spec maintainers. Trigger: the Phase 54 freeze / the Phase 48 specification phase. Until the revisions land, frozen Phases 24/43 remain authoritative (Design §Authority); this Plan does not override them. Closure: changelog, revised phase texts, phase index, roadmap, and migration cases agree. |

No decision here is `IMPLEMENTATION-DEFINED` or `UNSPECIFIED`: allowing different extension targets for the same valid program would defeat the intended model.

## 3. Specification work packages and rule inventory

| Order | Specification section to write | Minimum contract and boundary |
|---|---|---|
| 1 | Syntax and declaration validity | Grammar for `extension<...>`, named `extension ... for ...`, `export extension`, method generics, `where`, qualified extension calls, and explicit extension imports. Define parsing conflicts with existing `extension`, `extends`, `implements`, paths, and ordinary imports. Reject unconstrained block parameters, method shadowing, and exported anonymous extensions (§§2–3, 14–18, 54). |
| 2 | Identity, visibility, and activation | Define extension declaration/instance identity, active set by declaration ID, alias deduplication, local vs exported visibility, non-transitivity, module import vs explicit extension import, and qualification without activation (§§13–24). |
| 3 | Candidate selection | Preserve Phase 24 lookup tiers; collect inherent and active extension candidates in the first tier, match receiver pattern, infer block substitutions, check block predicates, infer method substitutions, check method predicates and receiver access, then apply existing explicit overload rules and require a unique result (§§4–12, 34–35, 54). Specify where failure/ambiguity is reported. |
| 4 | Generic definition environment | Define which bindings are captured at a generic definition, when deferred predicates are validated, and how instantiation uses substitutions without importing caller candidates (§§25–29, 47, 54). |
| 5 | Dispatch and interfaces | Require static extension dispatch, explicit conformance, and Phase 27 object-safety rejection for dynamic values of interfaces with generic methods (§§30–32, 54). |
| 6 | Const-generic specialization of these rules | Instantiate Phase 54's adopted const-generic grammar, equality/normalization, bounded predicates, and `Array<T, N>` examples. P48-11 is closed; keep the Phase 54 P54-09/P54-11 library representation and migration items out of scope. |
| 7 | Diagnostics and conformance | Specify error conditions, stage, primary entity, required contextual notes, and positive/negative/boundary cases. Use the Design §§48–49 and §54; do not freeze message prose without a compatibility requirement. |

Compile-time lookup may inspect structural/const predicates but must not run arbitrary user code (§8). Runtime behavior is ordinary execution of the statically chosen method; there is no runtime extension registry, extra object state, or new destruction rule. ABI and FFI are **Not applicable** to extension lookup itself; Phase 49 must still reject any inference that a generic method creates a linker-level generic symbol.

## 4. Semantic invariants and implementation freedom

- The same extension declaration imported under two aliases contributes one candidate (§21).
- A generic body with the same substitutions resolves independently of caller imports (§§25–27).
- Visibility alone never proves receiver-pattern or predicate applicability (§28).
- Receiver access and explicit overload rules remain in force (§§11–12).
- A narrower receiver pattern does not silently win; unresolved overlap is diagnosed (§§9–10, 35).
- `extension` never implies `implements`, alters layout, or creates a virtual slot (§§30–32).

The Specification must not require the Design's suggested `ExtensionDecl`, `ModuleResolutionEnv`, or HIR shape (§§45–47). Eager and delayed resolution are both permitted if they preserve definition-site binding and the same diagnostic/dispatch result. Optimization and monomorphization strategies remain internal if observable behavior is preserved.

## 5. Invalid cases and diagnostic requirements

| Condition | Stage / diagnostic subject | Required information |
|---|---|---|
| Method redeclares an extension generic or block generic cannot be inferred from receiver | Declaration/type validation; offending parameter | Enclosing extension or missing receiver binding (§§2–3). |
| Block or method predicate fails | Type checking at concrete applicability; call | Candidate and failed predicate, including inferred const values where relevant (§§5–8, 49). |
| Two applicable same-tier methods remain | Method resolution; call | Candidate origins and explicit qualification option (§§10, 35, 49). |
| Extension is unexported, inactive, or only its containing module is imported | Name/visibility or method resolution; import/call | Distinguish inaccessible declaration from no active candidate (§§17–24, 41). |
| Dynamic interface value includes a generic method | Type checking at value formation | Existing E2506 object-safety rule (§31, §54). |
| Reexport or wildcard attempt | Parsing/resolution; import | Existing Phase 43 prohibition (§§22–23). |

Exact new diagnostic codes remain to be allocated consistently with the phase index; do not invent them in the Specification Plan.

## 6. Cross-feature compatibility and migration

| Owner | Existing rule / required action |
|---|---|
| Phase 24 | Retain lookup tiers, explicit overloads, static dispatch, receiver access and explicit conformance; revise extension identity, generic eligibility, and module-scoped active candidate collection (Design §§36–39, 53). |
| Phase 27 | Retain E2506 object safety; static generic constraint calls do not introduce dynamic generic dispatch (§31). |
| Phase 42 + const-generics feature | Reuse structural `T.Implements(I)` and the adopted bounded const-predicate contract; no arbitrary meta execution in lookup (§§6–8). |
| Phase 43 | Replace containing-module import activation with explicit named-extension import; keep alias identity, non-transitivity, no reexports/wildcards (§§40–44, 53). Existing source using `import module; receiver.method()` needs an explicit extension import. |
| Phase 44 | Preserve package-scoped nominal declaration identity across targets and aliases; keep physical compilation identity separate (§13). |
| Phase 49 | Generic methods/extensions do not imply generic external linker symbols (Phase 49 Design §80). |

Before freezing, follow `AGENTS.md`: record changes in `docs/plans/CHANGELOG.md`, revise Phase 24/43 banners and rules, and synchronize `docs/plans/README.md` and `docs/IMPLEMENTATION_PLAN.md`. This Plan proposes those future spec changes; it does not make them now.

## 7. Conformance scenarios and counterexamples

| Scenario | Expected boundary | Source |
|---|---|---|
| `Box<User>.map(to_name)` | Receiver infers block `T`; argument/context infers method `U`. | §4 |
| `Array<Foo>.contains(...)` without `Foo: Comparable` | Candidate unavailable with failed-constraint context; `len` remains available if unconstrained. | §§5–6 |
| `mat<f32,4,4>.trace()` with broad and square extensions active | Ambiguity, not implicit specialization. `mat<f32,3,4>` does not match square pattern. | §§9–10 |
| Two aliases import the same named extension | One candidate and identical declaration identity. | §21 |
| Only `import formatting;` vs `import formatting.StringFormatting;` | Qualified access may be visible; receiver-dot activation only in the latter case after migration. | §§20, 24, 41 |
| Generic function instantiated by callers with different extension imports | Same definition-site target or same diagnostic for equal substitutions. | §§25–29 |
| `export extension Receiver { ... }` | Rejected; naming is required for an exportable extension. | §17 |
| Dynamic interface value with any generic method | E2506 at value formation, even when another method is called. | §31 |

Counterexample to reject: if importing both a broad and a square `trace` extension selects the square one on one backend but reports ambiguity on another, the rule is underdefined or violated. Counterexample to test at the migration boundary: a containing-module import that still activates methods in one compilation mode but not another.

## 8. Traceability and readiness

| Design decision | Plan requirement | Prospective Specification rule | Conformance scenario |
|---|---|---|---|
| §§19–21 / §50.16–18 | P48-05, work package 2 | Active extensions are local declarations plus explicit extension imports, deduplicated by identity. | Alias and module-import cases above. |
| §§4–12 / §50.5–11 | P48-02/03, work package 3 | Receiver-first inference, predicate/access filtering, no implicit priority. | `map`, `contains`, `trace`. |
| §§25–29 / §50.22–24 | P48-07, work package 4 | Generic lookup uses the definition environment. | Different callers, equal substitutions. |
| §31 / §54 | P48-08, work package 5 | Dynamic value formation rejects generic interface methods. | E2506 scenario. |

**Readiness:** The type-generic syntax, identity, lookup, and definition-site sections are draftable from the Design, subject to explicit adoption and Phase 24/43 alignment. The const-specific section is draftable from Phase 54's adopted contract (P48-11 closed); its library-representation and migration items stay out of scope (Phase 54 P54-09/P54-11). Freezing the full Phase 48 Specification is **BLOCKED** by P48-12b. Positive, negative, and boundary scenarios are listed above; formal test files belong to the later Specification/implementation work.

| Readiness check | Result |
|---|---|
| Source traceability | PASS for proposed rules in §8; adoption remains P48-12. |
| No blocking `OPEN` item | PARTIAL: P48-11 closed; P48-12b (Phase 24/43 migration) still blocks a full freeze. |
| Safe `DEFERRED` boundary | PASS: §51 features have explicit v1 exclusions or existing ambiguity/object-safety behavior. |
| Syntax, lookup, types, and semantic boundaries | PASS for type-generic draft; BLOCKED for const-specific proof and spelling. |
| Evaluation, ownership, and runtime boundary | PASS: static dispatch and existing receiver access; no new runtime state. |
| Invalid cases and diagnostic subject | PASS at condition/stage level; final codes remain Specification work. |
| Cross-feature conflicts | BLOCKED until Phases 24/43 are revised together. |
| Permitted divergence vs internal freedom | PASS: no semantic divergence proposed; HIR representation is internal. |
| Positive, negative, boundary, counterexample coverage | PASS for representative rules in §7; expand into conformance tests during Specification. |
| Independent-author compatibility | PARTIAL: the const dependency is resolved (Phase 54); BLOCKED at the Phase 24/43 migration (P48-12b). |

**Independent-interpretation review:** A literal author might preserve Phase 43's containing-module activation; a permissive author might apply the draft's explicit-import rule; an implementer might keep the current resolver. These yield different method targets for the same program. P48-12b bounds that divergence before freeze (P48-12a fixes the target direction; the frozen phases win until their recorded revision). The second divergence — whether an unadopted const-predicate system proves `N > 0` — is closed: Phase 54 §23 fixes a `usize`-only bounded predicate contract with no solver.

## 9. G14 adoption record (2026-09-25)

Recorded in `docs/plans/CHANGELOG.md` under the G14 specification adoption. No
frozen phase changed; this Plan remains a Plan.

| Item | Disposition | Decision / boundary | Owner, trigger |
|---|---|---|---|
| Phase-number dependency | RESOLVED | Const generics/fixed arrays are **Phase 54** (adopted specification draft, Revision 3), not the historical “Phase 47”. | G14. |
| P48-11 | CLOSED | Phase 48 consumes Phase 54 §23: `usize`-only const parameters, bounded predicate grammar, evaluate-or-canonical-structural equality, no symbolic solver. | Phase 48 spec. |
| P48-12a | RESOLVED | Target activation model = local declarations + explicitly imported named exported extensions; containing-module import no longer activates methods. | Phase 48 spec. |
| P48-12b | OPEN (bounded) | Phase 24/43 frozen-text migration. Until it lands, the frozen phases remain authoritative; this Plan cannot silently supersede them. | Language/spec maintainers; trigger: Phase 54 freeze / Phase 48 specification phase. |
| Method `where` → G10 | RECORDED | Generic-method `where` clauses (Design §§5–9) are the surface that unblocks Phase 42's method-`where` gap. | G10 owner; feeds Phase 42. |

**Residual independent-interpretation risks.** (1) Whether receiver-dot lookup
stays module-activated until Phases 24/43 are revised (literal reading) or
immediately requires explicit imports (permissive reading) — P48-12b bounds
this: the frozen phases win until their recorded revision. (2) Whether an
unadopted library representation lets the const section overreach — Phase 54
`P54-09`/`P54-11` keep `Slice<T>` representation and dynamic `Array<T>` out of
the Phase 48 const section.
