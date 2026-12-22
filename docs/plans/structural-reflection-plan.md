# Structural reflection and generation — feature Plan

> **Status:** feature Plan, 2026-11-11. Not a Specification and not a frozen phase; it carries no normative rule and overrides nothing in `docs/plans/phase-*.md`.
> **Design:** [`docs/design/structural-reflection-design.md`](../design/structural-reflection-design.md) (decisions `SR-D*`, open questions `SR-O*`, facts `F*`).
> **Guide:** [`docs/design/AUTHORING.md`](../design/AUTHORING.md).
> **Readiness:** **PARTIALLY READY** — see §9.

## 1. Scope, non-goals, dependencies, terminology

**Scope.** The rules a Specification must contain for: `for field` and the projection `e.(f)` (SR-D2); item sets, `.count` and `for item` (SR-D3); item-level `when` and `for type` (SR-D4); the retirement of `build generator` (SR-D7).

**Non-goals.** A template language (SR-D1); derived structural types (SR-D5); enum-variant iteration (SR-D8); any change to Layer B; target facts as predicate operands (SR-O5).

**Affected documents.**

| Document | Effect when the corresponding slice is adopted |
|---|---|
| Phase 35 (structural type system) | new structural loop kinds beside `for type`; `T.Fields` domain rule reused |
| Phase 42 (meta and build) | `build input` meaning (SR-D3); item-level blocks (SR-D4); frozen decisions 4 and 7, invariant 7, DoD 3 and codes E4208/E4211 (SR-D7) |
| Phase 01 (grammar) | `for field`, `for item`, `.(`, item-level `when`/`for type` |
| Phase 43 (modules) | E4314 text names the two new item forms; visibility through an item set (SR-O1) |
| Phase 44 (build) | none; SR-D6 is documentation |

Each of these is a **spec change** under `AGENTS.md` at adoption time: CHANGELOG entry first, revision bump, banner, synchronized views. This Plan performs none of them.

**Terminology.** As Design §1.4.

## 2. Imported Design decisions

| ID | Source | Status | Prospective rules |
|---|---|---|---|
| SR-D1 | Design §3 | Accepted as direction | none (scopes the rest) |
| SR-D2 | Design §3 | Proposed | R-F1 … R-F9 |
| SR-D3 | Design §3 | Proposed | R-S1 … R-S8 |
| SR-D4 | Design §3 | Proposed | R-I1 … R-I7 |
| SR-D5 | Design §3 | Deferred | none |
| SR-D6 | Design §3 | Proposed | none (no language rule) |
| SR-D7 | Design §3 | Proposed | R-G1, R-G2 |
| SR-D8 | Design §3 | Deferred | none |

## 3. Decision Matrix

| ID | Question or decision | State | Source | Affected rules | Reason / owner and closure |
|---|---|---|---|---|---|
| M1 | Metaprogramming extends Layer A; no in-compiler template language | CLOSED | SR-D1 | all | owner direction, 2026-11-11 |
| M2 | Spelling of the field loop and of the projection (`for field f of T.Fields`, `e.(f)`) | CLOSED | SR-O4 | R-F1, R-F4 | owner, 2026-11-11: accepted as written |
| M3 | Field-handle members `name`, `index`, `Type`, `has_attr` | CLOSED (set), OPEN (spelling with M2) | SR-D2 | R-F3 | the set is the minimum that serves equality, hashing, printing and attribute-driven skipping |
| M4 | Projection is exactly the named field access | CLOSED | SR-D2 item 3, invariant 4 | R-F4 … R-F6 | removes every new ownership or access question |
| M5 | Domain of `for field`: struct, class (inherited fields first), type parameter; enum rejected | CLOSED | F1, F2 | R-F2 | reuses the existing `T.Fields` rule of `for type` |
| M6 | Tuples as a domain | DEFERRED | SR-O8 | — | tuples keep positional access; a tuple domain is E3501 as today |
| M7 | Attribute arguments on a field handle | DEFERRED | SR-O7 | — | `has_attr` is complete for the first Specification |
| M8 | Field-level visibility | CLOSED | SR-O6 | R-F2 | fact-finding done 2026-11-12: Phase 43 defines none and a field of an exported struct is readable from another module, so every field is iterated |
| M9 | A `build input` over `items_with_attribute` is an item set | CLOSED in direction | SR-D3 | R-S1 | — |
| M10 | Membership and reach of an item set (module, package, grant) | CLOSED | SR-O1 | R-S2, R-S6 | owner, 2026-11-11: (b), the package, without widening access; whether the member must also be imported is P55-03; owner, 2026-11-14: the set itself is local to its declaring module (P55-04, E5509) |
| M11 | Iteration order of an item set | CLOSED | SR-O2 | R-S4 | owner, 2026-11-12: module path, then source order |
| M12 | Bare use of the set as an integer | CLOSED | SR-O3 | R-S8 | owner, 2026-11-11: error with a migration note naming `.count` |
| M13 | Spelling of `for item`, `.count`, `IsFunction`, `IsType` | CLOSED | SR-O4 | R-S3, R-S5 | owner, 2026-11-12: accepted as written |
| M14 | Item-level `when` and `for type` contribute declarations | CLOSED in direction | SR-D4 | R-I1, R-I2 | — |
| M15 | Stratification: a predicate or domain may not depend on a contributed declaration | CLOSED | SR-D4 item 3 | R-I3 | keeps name collection single-pass; no worklist |
| M16 | Nesting of item-level blocks | CLOSED: not allowed in v1 | SR-D4 item 4 | R-I5 | bounds expansion; revisit with a consumer |
| M17 | Predicate operands beyond type properties and constants (target facts) | DEFERRED | SR-O5 | — | SR-D4 is complete over the operands that exist |
| M18 | `build generator` becomes an error with a migration note | CLOSED (landed 2026-11-14, Phase 55 rev 15) | SR-D7 | R-G1, R-G2 | owner, 2026-11-11: removed once M9 and M14 land |
| M19 | How structural loops are unrolled, cached and ordered internally | INTERNAL | Design §4 | — | no observable difference |
| M20 | Diagnostic code numbers | CLOSED | §5 below | — | assigned by the Specification: E5501 to E5509 |

## 4. Rule inventory

Prospective rules, to be written normatively only where §9 says the section may proceed. Wording here is descriptive.

### 4.1 Field iteration (SR-D2)

| Rule | Content |
|---|---|
| R-F1 | **Syntax.** `for field` IDENT `of` TYPE `.Fields` BLOCK, at statement position. `field` is recognized only after `for`; it stays an ordinary name elsewhere (the Phase 01 rev 17 positional-keyword rule). |
| R-F2 | **Domain.** TYPE is a struct, a class or a type parameter; otherwise E3501, as for `for type … of T.Fields`. Order is declaration order, inherited fields first. A type parameter is resolved at instantiation. |
| R-F3 | **Handle.** The binding is a field handle, not a value: it cannot be stored, passed, returned or captured. Its members are `name` (`string` constant), `index` (`usize` constant), `Type` (a type), `has_attr(STRING_LITERAL)` (`bool` constant). |
| R-F4 | **Projection syntax.** A postfix `.(` IDENT `)` where IDENT names a field handle in scope. Any other operand is an error. |
| R-F5 | **Projection typing.** In `e.(f)`, the static type of `e` (through any `read`/`write` view) is the domain type of the loop binding `f`; the expression has type `f.Type`. |
| R-F6 | **Projection semantics.** `e.(f)` is the place the named access `e.<name>` denotes. Every rule that applies to the named access applies unchanged: copy or move, partial-move gating, `read`/`write` access, drop, definite initialization. |
| R-F7 | **Checking.** The body is checked once per field with the handle's members substituted. A diagnostic raised in one iteration identifies the field. |
| R-F8 | **Control flow.** `break` leaves the loop and `continue` proceeds to the next field, as in `for type`. A `when` in the body selects per iteration. |
| R-F9 | **Budget.** Iterations count against the structural expansion budget (E3505). |

### 4.2 Item sets (SR-D3)

| Rule | Content |
|---|---|
| R-S1 | `build input` IDENT `=` `items_with_attribute(@`A`)` `;` declares an item set. The name is not a value. |
| R-S2 | **Membership.** Blocked on M10. |
| R-S3 | **Count.** SET `.count` is a `usize` compile-time constant, valid wherever a `const` is (array length, `const` initializer, predicate operand). |
| R-S4 | **Loop.** `for item` IDENT `of` SET BLOCK is a structural loop over the members. Order blocked on M11. |
| R-S5 | **Handle.** `name` (`string` constant), `IsFunction`, `IsType` (structural properties). For a function member the handle denotes that function. For a type member `Type` is that type. |
| R-S6 | **Use of a member.** Calling or naming a member through its handle. Whether this may reach a declaration the module could not otherwise name is blocked on M10. |
| R-S7 | **Checking.** As R-F7: once per member; a call whose arguments do not fit one member's signature is an error naming that member. A use that is invalid for a member's kind (calling a type) is an error naming it; `when (c.IsFunction)` selects per iteration. |
| R-S8 | **Bare use.** Blocked on M12. |

### 4.3 Item-level blocks (SR-D4)

| Rule | Content |
|---|---|
| R-I1 | **Syntax.** At item position: `when (` PREDICATE `) {` ITEMS `}` followed by zero or more `else when`, and a mandatory final `else {` ITEMS `}` (E4202 without it); and `for type` IDENT `of` DOMAIN `{` ITEMS `}` with the domains of the statement form. |
| R-I2 | **Contribution.** A `when` contributes the items of the first arm whose predicate holds, or of `else`. A `for type` contributes its items once per element with the binding substituted. Contributed items are ordinary declarations of the enclosing module. |
| R-I3 | **Stratification.** A predicate or domain is decided using only declarations that no item-level block contributes. A dependency on a contributed declaration, direct or transitive, is a compile-time dependency cycle (E4210). |
| R-I4 | **Unselected arms.** Parsed, otherwise not analysed: no name resolution, no type checking, no diagnostics beyond syntax. |
| R-I5 | **Restrictions.** No nesting of item-level blocks. A block may not contain `import`, a `build input`, a `meta function`, or another generator-class declaration. |
| R-I6 | **Collisions.** Two contributed declarations of one name, or a contributed and a written one, are the ordinary duplicate definition (E0203). |
| R-I7 | **Visibility.** `export`/`internal` on a contributed item apply as written. |

### 4.4 `build generator` (SR-D7)

| Rule | Content |
|---|---|
| R-G1 | `build generator` is rejected with a diagnostic that names the replacements: top-level declarations, or an item-level `when` / `for type`. |
| R-G2 | E4208 and E4211 are retired with it; `build input` and its capability diagnostics (E4209, E4212) are retained. |

### 4.5 Areas with no rule

Evaluation order beyond R-F2/R-S4, initialization and destruction, run-time behaviour, ABI and FFI: **Not applicable** — every construct is replaced by its unrolling before those rules apply (Design §4 invariant 3). Inference: **Not applicable** beyond R-F5; handle members are constants and types.

## 5. Invalid cases and diagnostics

Codes are prospective (M20). Stage is the earliest at which the condition is known.

| Condition | Stage | Subject | Existing or new |
|---|---|---|---|
| `for field` domain is not a struct, class or type parameter | type checking (instantiation for a parameter) | the domain type | existing E3501 |
| a field handle used as a value (stored, passed, returned, captured) | type checking | the use | new |
| `.(x)` where `x` is not a field handle | resolution | `x` | new |
| `e.(f)` where the type of `e` is not the domain type of `f`'s loop | type checking | `e` | new |
| unknown member of a handle | type checking | the member | existing E2801 family |
| structural expansion budget exceeded | type checking | the loop | existing E3505 |
| `for item` over something that is not an item set | resolution | the operand | new |
| a member used in a way its kind does not allow | type checking, per iteration | the member | new |
| bare use of an item set as a value | type checking | the use | blocked on M12 |
| item-level `when` without final `else` | parsing | the `when` | existing E4202 |
| predicate or domain depends on a contributed declaration | resolution | the predicate or domain, with the declaration as a note | existing E4210 |
| nested item-level block; forbidden declaration inside one | parsing or resolution | the inner declaration | new (or E4211 reused; decide at freeze) |
| `build generator` | parsing | the declaration | new, with a migration note |

No warning is proposed. No divergence is permitted for a valid program.

## 6. Cross-feature compatibility

| Feature | Prior rule | Retained or changed | Owner | Migration |
|---|---|---|---|---|
| `for type F of T.Fields` | binds the field type (Phase 35) | retained | Phase 35 | none |
| `T.field_name(i)`, `T.field_count()` | `TypeMeta` queries | retained; `f.name` and `f.index` are the same values | Phase 35 | none |
| `build input` value | the count, as a run-time `i64` (Phase 42 increment 9) | changed (SR-D3) | Phase 42 | `tests/meta/build_input.tn`, `items_with_attribute_count.tn`, `build_generator.tn` print the bare name; they become `.count` |
| `build generator` | hoists its body (Phase 42 §13.3) | changed (SR-D7) | Phase 42 | five `tests/meta/build_generator*.tn` fixtures and the unit test `generator_emitted_platform_binding_is_e5002` in `crates/resolve/src/stdlib.rs`; the embedded standard library itself uses no generator; declarations move to the top level |
| Top-level statements | E4314 (Phase 43) | retained | Phase 43 | none; the message should stop suggesting that `when`/`for type` are statements only |
| Partial moves | E0012 without `--partial-moves` (Phase 28) | retained through R-F6 | Phase 28 | none |
| Generated sources | `.tn-generated/` products (Phase 44) | retained | Phase 44 | none |

## 7. Semantic invariants and implementation freedom

**Language semantics** (Design §4): no user code runs; no computed names; a structural loop equals its unrolling; projection adds no power; determinism; bounded expansion.

**Internal** (not to be specified): whether unrolling happens on the AST, HIR or at monomorphization; whether a handle is represented as a substitution or a synthetic definition; how item sets are collected and cached; in what order predicates of item-level blocks are evaluated, provided R-I3 holds.

## 8. Cases and counterexamples

**Accepted.**

```tn
struct P { x: i32, y: i32, }
function sum<T>(read v: T): i32 {
    let total = 0;
    for field f of T.Fields { total = total + v.(f); }
    return total;
}
// sum(P(1, 2)) == 3
```

```tn
struct S { id: i32, @skip cache: i32, }
function shown(read v: S): void {
    for field f of S.Fields {
        if (f.has_attr("skip")) { continue; }
        print(f.name); print(v.(f));
    }
}
```

**Rejected.**

| Program fragment | Rule |
|---|---|
| `for field f of Color.Fields` with `enum Color` | R-F2 (E3501) |
| `let g = f;` inside the loop | R-F3 |
| `other.(f)` where `other: Q` and the loop is over `P.Fields` | R-F5 |
| `total = total + v.(f)` when one field is a `string` | R-F7: the error names that field |
| `let n = v.(f);` for a field whose type owns a destructor, without `--partial-moves` | R-F6 (E0012, as for `v.name`); a `string` field is `Copyable` (Phase 03 rev 32) and is copied |
| `when (Made.Size == 4) { … } else { … }` where `Made` is declared inside another item-level block | R-I3 (E4210) |

**Boundary.**

| Case | Expected by the rules |
|---|---|
| a struct with no fields | zero iterations; the body is still parsed |
| a class with a base class | inherited fields first (F1) |
| two fields of the same type | two iterations, distinguished by `f.name`/`f.index` (the reason `for type` is not enough) |
| a generic `T` instantiated with a type that has no `.Fields` | E3501 at the instantiation |
| an empty item set | `.count` is 0; `for item` iterates zero times |
| an item-level `for type` over an empty list | contributes nothing |

**Counterexample attempts.**

1. *Does projection defeat `read`?* `function f(read v: P) { for field g of P.Fields { v.(g) = 0; } }` — by R-F6 this is the store `v.x = 0` through a `read` view, E1001. No hole.
2. *Can a handle escape and be used on another instance?* By R-F3 it is not a value, so it cannot leave the loop. No hole.
3. *Can an item-level block select itself?* `when (f_exists) { … } else { function f() … }` needs a predicate over the existence of a declaration; the predicate grammar has no such operand, and R-I3 forbids the dependency anyway. No hole.
4. *Order dependence between two item-level blocks.* Block A contributes `S`; block B's predicate tests `S.Size`. R-I3 rejects B. Accepted cost: B must be written against a declaration outside any block.
5. *Item set reaching a private function.* Unresolved — this is M10, and the reason R-S2 and R-S6 are blocked.

## 9. Traceability and readiness

| Design decision | Plan requirement | Prospective rule | Conformance scenario |
|---|---|---|---|
| SR-D2 | field loop, handle, projection | R-F1 … R-F9 | §8 accepted 1–2; rejected rows 1–5; boundary rows 1–4 |
| SR-D3 | item set, count, loop, handle | R-S1 … R-S8 | boundary row 5; a dispatch over `@command` functions; `[i32; SET.count]` |
| SR-D4 | contribution, stratification, restrictions | R-I1 … R-I7 | rejected row 6; boundary row 6; a per-width `when`; an `implements` block per listed type |
| SR-D7 | retirement | R-G1, R-G2 | each `build_generator*` fixture after migration |

**Readiness checklist.**

- [x] Every prospective rule traces to a Design decision.
- [ ] No `OPEN` item blocks the portion to be written — **blocked** for the sections listed below.
- [x] Every `DEFERRED` item has a clear boundary (M6, M7, M17, SR-D5, SR-D8).
- [x] Syntax, lookup, typing and boundary behaviour are determined — for §4.1 and §4.3; **blocked** for §4.2 on M10–M12.
- [x] Evaluation order, effects, ownership, initialization — **Not applicable** beyond R-F6 (unrolling).
- [x] Invalid conditions have a stage and a subject (§5).
- [x] Interactions checked at the level of specific rules (§6).
- [x] No semantic divergence is permitted; internal choices are listed (§7).
- [x] Positive, negative and boundary cases, with counterexample attempts (§8).
- [ ] Two independent authors derive compatible rules — holds for §4.1 and §4.3 once M2 is closed; does not hold for §4.2.

**Result: READY.** (2026-11-12: the Specification, [`phase-55-structural-reflection.md`](phase-55-structural-reflection.md) rev 2, was written for §4.1, §4.3 and §4.4 and for §4.2 on the owner's four decisions; its three confirmations, P55-01 to P55-03, were accepted on 2026-11-12.)

| Section | May a Specification be written? | Blocked by |
|---|---|---|
| §4.1 field iteration | written (Specification §2.1) | nothing; M2 and M8 closed |
| §4.3 item-level blocks | written (Specification §2.2) | nothing; M17 is a safe deferral |
| §4.2 item sets | written (Specification §2.3)  | nothing; P55-01 to P55-03 closed |
| §4.4 `build generator` | written (Specification §2.4) | must land after §4.2 and §4.3 |

**Independent-interpretation review.** Read as a literal author, a permissive author and a simplest-mechanism implementer:

- §4.1: the three readings agree, because R-F6 defines projection by reference to an existing construct. One gap found and recorded: whether `f.Type` inside a generic body may be used as an explicit type argument (`size_of<f.Type>()`). The rules say `f.Type` is a type "wherever a type is", so all three readings accept it; the Specification should carry a case for it.
- §4.3: the permissive author could let an unselected arm contain a syntax error. R-I4 says arms are parsed, so it is rejected; the readings agree.
- §4.2: the readings diverge on M10 (the simplest mechanism, a global scan, makes private functions callable). This is the divergence the guide asks to return to the owner, not to resolve here.
