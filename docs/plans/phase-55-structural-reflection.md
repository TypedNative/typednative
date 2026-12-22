# Phase 55 — Structural Reflection

> **Revision:** 18 · **Spec:** draft (I1, I2, I3 and I4 implemented)
> **Implementation status:** Done (with recorded deferrals) — detalhes e histórico: [`docs/status/phase-55.md`](../status/phase-55.md)

> **Rev 18 (2026-11-14, spec change; specified, not implemented):** **P55-05 closes in the
> specification.** Target facts (`target.os`, `target.arch`, `target.abi`, `target.pointer_bits`,
> `target.endian`) are predicate operands (Phase 33 §13, Phase 42 §14), so an item-level or statement
> `when` can select by operating system or architecture once those sections are implemented; L1 is
> narrowed accordingly. P55-06 and P55-07 stay DEFERRED. No Phase 55 rule changes and no Phase 55 code is
> needed: the predicates are evaluated by the existing Phase 42 evaluator.
>
> **Rev 17 (2026-11-14):** **L9 closes: a type-derived domain at item position.** An item-level
> `for type` now accepts `.Fields`, `.Interfaces`, `.GenericArguments` and `.Elements` as well as a
> bracketed list (§2.2 item 1 already stated the grammar; §2.2 item 8 still requires the domain to
> name a concrete type). The expansion runs after the probe resolution - it needs the checked type -
> and repeats the body once per element with the loop name replaced, exactly as the list does. The
> element is projected back to a source spelling: a primitive, `string`, `()`, a nominal type with
> its arguments, a tuple, a slice, an optional or a pointer wrapper is written as the element; a type
> with no faithful source form (a bare type parameter, an inference variable, a function or closure
> type, a symbolic array length) is **E3501** at the loop, because the repetition cannot be written.
> The resolver now resolves the domain of an item-level `for type` (it resolved nothing before, as
> the list expansion ran first). Fixtures: C32-C35
> (`tests/structural/for_type_item_fields`, `..._generic_args`, `..._elements`,
> `for_type_item_unnameable_e3501`); `for_type_item_derived_e4314` is retired.

> **Rev 16 (2026-11-14):** **P55-04 closes: an item set is local to its module.** §2.3 item 8
> now names its diagnostic: an item set is used in the module that declares it, so `export build
> input` and `internal build input` are **E5509** at the declaration, and an `import` whose target
> is an item set is **E5509** at the import (owner decision: one code for the two sites, and
> `internal` is rejected too, because package visibility is visibility). The import still binds the
> name, so the use resolves and the import is the only diagnostic there; a program that publishes
> and imports a set reports both. E5509 is the only new code and no other rule changed. C29-C31
> have fixtures (`tests/structural/build_input_export_e5509.tn`,
> `build_input_internal_e5509.tn`, `tests/modules/item_set_import/`). P55-05 to P55-11 are
> unchanged.

> **Rev 15 (2026-11-14):** **I4 completes: `build generator` is retired.** The parser
> reports **E5508** for the declaration, with a note naming the replacements - the declarations
> written at the top level, or an item-level `when` or `for type` (§2.4 item 1) - and consumes
> the shape without parsing its body, so the mistake is one diagnostic. The expansion is gone:
> `resolve::loader::expand_generators` (both pipeline paths), the generation budget **E4208**, the
> forbidden-definition check **E4211** and **E4311** - whose only emitter was the expansion - have no
> remaining emitter and are retired, their numbers not reused (§2.4 item 2). Resolution ignores the
> item (it defines no name) and `DefKind::BuildGenerator` is gone; the AST node and the printer keep
> the shape for recovery and `tn fmt`. `build input` is unchanged, with its capability diagnostics
> **E4209** and **E4212**. §8's C28 has a fixture; the generator fixtures are removed with the
> feature. Owning phases: **Phase 42 rev 23** (A2: Layer C is `build input` only), **Phase 43 rev 14**
> (**E4311** retired) and **Phase 44 rev 20** (P44.3.u5 waits for a producer).
> **Rev 14 (2026-11-14):** **I3 completes: the `for item` loop.** `for item` *c* `of` *name* is
> a statement over the members of an item set (item 4); the body is checked once per member and the
> loop unrolls into one body per member. The handle has `c.name` (a `string` constant),
> `c.IsFunction` and `c.IsType` (`bool` constants) and `c.Type` (the member's type); a function
> member may be called (item 5). `when (c.IsFunction)`/`when (c.IsType)` select per member, so the
> unselected arm is not checked for that member (item 6). **E5505** lands: a call of a non-function
> member and `c.Type` of a non-type member name the member. Item 7 now applies **§2.1 items
> 8, 9 and 10** with "member" for "field", so `break`/`continue` are **E3504** as in the other
> structural loops; a domain that is not an item set is **E3501**, which the row of §4 now
> states for both structural loops. **L12** records that a function member used as a *value* is
> subject to the function-item rule (E4924 for an internal function). §8's C25, C26 and C27
> have fixtures.
> **Rev 13 (2026-11-13):** **the member list lands, and L10 closes.** Every item set now
> carries its members, built with §2.3 item 2's rule - the declaring module's declarations plus the
> `internal`/`export` ones of another module of the same package - and in item 4's order (module
> path, then source order). `NAME.count` is the list's length, so it obeys that rule; a private
> declaration of another module no longer counts. The list is `TypeTables::item_members`, filled
> before any initializer is folded; `ItemMember` carries the member's `DefId`, name and kind
> (function / type / other), which is what `for item` will visit and what `c.IsFunction`/`c.IsType`
> answer. Visibility is read from the resolution's recorded sets (the flat crate strips the
> wrappers) and the module path from `Resolution::def_qualified`. Fixture
> `tests/modules/item_set_members/`. **L10 is removed**; **L11** stands, and `for item` is still
> not implemented.
> **Rev 12 (2026-11-13):** **I3 starts: the item set.** `build input NAME =
> items_with_attribute(@attr);` denotes an item set, not an integer (§2.3 item 1, replacing the
> reading of Phase 42's banner increment 9): `NAME.count` and `for item … of NAME` are its uses and
> any other use of the name - or an unknown member - is **E5506** with a note naming `.count`.
> `NAME.count` is a `usize` compile-time constant (§2.3 item 3) in a runtime expression, a `const`
> initializer, an array length and a const-generic argument; the counts are computed once before
> any initializer is folded, so a `const` may name a set declared after it. §8's C23 and C24 have
> fixtures. **L10** records that `.count` still counts every declaration carrying the attribute in
> the crate rather than applying item 2's package/visibility membership (it lands with `for item`,
> which needs the member list), and **L11** that `NAME.count` is not spellable directly as a
> predicate operand. `for item`, the handle members, **E5505** and the ordering rule are not
> implemented yet.
> **Rev 11 (2026-11-13):** **I2 completes: the item-level `for type`.** A
> `for type NAME of [A, B] { items }` at item position contributes its items once per element,
> with *name* replaced by the element (§2.2 items 1 and 2). Each copy is an independent subtree:
> `ast::expand_body` gives every node a fresh `NodeId` from the compilation-wide counter, so the
> copies cannot share a definition or a checked type. The replacement is lexical within the block:
> *name* denotes the element wherever it names a type, and a declaration of the block that binds
> it shadows the loop. The form repeats ordinary declarations, so it expands **before resolution**
> (`ty::expand_item_for_types`) and needs neither the probe nor the type facts of `when`; the
> restrictions are **E5507** and a collision is **E0203** (C21). **A type-derived domain is still
> not accepted at item position** and keeps **E4314**: its element is a `TyId` with no faithful
> source spelling, so it needs the `TyId -> ast::TypeRef` projection, which **L9** now records on
> its own. §8's C21 and C22 have fixtures.
> **Rev 10 (2026-11-13):** **I2 lands partially: the item-level `when`.** A
> `when (predicate) { items } else when … else { items }` at item position contributes the
> declarations of the selected arm, which are then ordinary declarations of the module
> (§2.2 items 1, 2, 4, 6). The predicate is decided from the written declarations
> (item 3): E4202, E4210 and E5507 are emitted, and a collision is E0203. Lowering needs an
> ordering change: a first resolution supplies the type facts (its diagnostics are
> discarded, because it cannot see the contributed names), the expansion splices the selected
> items, and a second resolution is the one the program sees (`ty::expand_item_blocks`).
> **The item-level `for type` is not implemented** - it keeps today's diagnostic - and
> **L9** records why: its element has no faithful source spelling and the extra copies need
> fresh node ids. §8 rows C16-C20 have fixtures; C21 and C22 wait for `for type`.
> **Rev 9 (2026-11-13):** **P55-11 closes.** Route **A** is implemented: a loop whose domain
> is a type parameter is checked **at each instantiation** (§2.1 item 7), so `e.(f)` and
> `f.Type` work in its body, the two §7 examples are legal, and the 256-field budget is
> checked per instance. Items 2 and 7 return to the wording they were written with, L6 now
> records the one remaining consequence (a never-instantiated generic has no iteration to
> check), **L8 is retracted** (a closure that captures the handle now lifts per
> (instantiation, field)), and the P55-11 row closes. The rev 7 restriction (only the
> field-independent members) is withdrawn. Lowering keeps one HIR body per definition: the
> expansions are tagged with their instance in `Stmt::InstanceExpansion` and MIR keeps only
> the matching block.
> **Rev 8 (2026-11-13):** two defects in the landed structural loops are fixed, with no
> normative change - §2.1 item 9's equivalence already gives each unrolled body its own
> locals and its own drop point, and Phase 16 already ends a local at the end of its scope.
> A local declared in the body of a loop with two or more iterations crashed the compiler
> when the loop is unrolled in MIR (`for type`, and `for field` over a type parameter:
> `E9001`, surfaced as an `E9000` internal error), and in the HIR-unrolled concrete
> `for field` it dropped at the end of the function and was registered twice. Each expansion
> is now its own MIR block, and the concrete `for field` emits a new `HirStmt::Block` per
> iteration. New **L8** records the one remaining deviation (a closure that captures the
> handle is an internal `E9002` over a type parameter), and **L6** is corrected: the domain
> is accepted since rev 7, so what remains of P55-11 is the projection, `f.Type` and the
> per-instantiation check.
> **Rev 7 (2026-11-13):** the owner accepted route **C** of P55-11: a bare type parameter as
> the `for field` domain is **accepted**, and the body may use the members that do not depend
> on the field's type - `f.name`, `f.index`, `f.has_attr(...)` - while `e.(f)` and `f.Type`
> over a parameter stay **E3504**, now with a note naming P55-11. The reason is a measurement
> (`docs/design/phase55-p55-11-deferred-domain.md`): a type parameter is strict (not a
> wildcard) and a value of parameter type has no textual form, so a body checked once cannot
> type the projection - and §2.1 item 7's "checked at each instantiation" is the
> remaining half of P55-11. Items 2 and 7 are reworded and the P55-11 row narrows.
> **Rev 6 (2026-11-12):** **I1 is implemented** — the loop `for field f of T.Fields`, the projection `e.(f)`, the handle members `f.name`/`f.index`/`f.Type`/`f.has_attr(..)`, E5501/E5502/E5503/E5504 and E3501/E3504/E3505, for a concrete domain (a struct, a class, or an instantiation of a generic one). P55-11 (a bare type parameter) stays deferred and is **E3504**. Two shapes these rules do not name are resolved by the closest existing rule instead of a new code: a bare `f.has_attr` (the member outside its called form) is **E5504**, and `f.Type` used as a value is **E3512**; both are recorded here, in the CHANGELOG and in the design note. I2, I3 and I4 remain not started, and the two §7 examples are generic, so they still depend on P55-11. New **L7** records that a diagnostic produced *after* unrolling (in MIR: `E1001`, a partial move, `E5408`) is reported once per iteration, because the collapse of §2.1 item 7 happens in the checker. The §6 table is the pre-implementation measurement at `91d0f0af` and is kept as the record of what changed.

> **Rev 5 (2026-11-12):** the argument of `f.has_attr(...)` that is not a string literal is **E0301** at the argument (the code is the existing operand-type error; E5504 stays the unknown *member*). One row of §4 added; no other rule changed.
> **Rev 4 (2026-11-12):** owner decisions on the three findings of the I1 kickoff. **Break/continue:** §2.1 item 8 said they follow `for type`; the compiler rejects them there (**E3504**), because a structural loop is unrolled. Both loops now state the rejection, and C2 uses `if` instead of `continue`. **Budget:** §2.1 item 10 described a cumulative budget; the built rule is the per-loop 256-element limit (**E3505**), and `.Fields` has no cumulative budget today (L5). **P55-11:** a bare type parameter as the `for field` domain is deferred (the checker checks a generic body once, so `v.(f)` has no field type) and is **E3504** until it lands. §7's examples are generic and depend on it. No other rule changed.
> **Rev 3 (2026-11-12):** the owner accepted the recommendations for the three open rows: P55-01 (the spellings `for item`, `IsFunction`, `IsType` stand), P55-02 (members of different modules are visited by module path, then source order; §2.3 item 4 now states it) and P55-03 (a member of another module needs no `import` by the iterating module; the set names it). No open row of §3 remains.
> **Rev 2 (2026-11-12):** review pass against `main` @ `91d0f0af`. Every row of §6 was re-run and still holds; the spec was re-read against the rules added since rev 1. Changes: **E5504** is assigned to an unknown member of a handle (rev 1 used E2801, which Phase 24 defines as "no method for this receiver type", and the compiler reports an unknown field as E0206 - neither fits a handle); the forms `for field` and `for item` get a three-token lookahead so that `for field of xs` (a variable named `field`) stays an ordinary loop (§2.1 item 1, §2.3 item 4); a struct instantiated from a generic is a valid domain and `f.Type` is the substituted type (§2.1 item 2); scope, shadowing, nesting and closures of a handle (§2.1 item 11); no type parameter is in scope at item position, so an item-level `.Fields` domain names a concrete type (§2.2 item 8); §7 examples and §8 conformance scenarios are part of the Specification (they lived only in the Plan). The feature Plan's rejected case that expected E0012 for moving a `string` field is withdrawn: `string` is `Copyable` since Phase 03 rev 32 (S17), so the case now uses a field type that owns something. Positional words (Phase 01 rev 17) and the unmarked-parameter-is-`read` rule (Phase 09 rev 6) were checked and need no change here. **Still open** (owner, §3): P55-01, P55-02, P55-03 (closed in rev 3).
> **Rev 1 (2026-11-11):** first Specification, written from the feature Plan [`structural-reflection-plan.md`](structural-reflection-plan.md) and the Design [`docs/design/structural-reflection-design.md`](../design/structural-reflection-design.md) after the owner closed four decisions: the spellings `for field f of T.Fields` and `e.(f)`; an item set spans the package without widening access; a bare use of an item set as an integer is an error with a migration note; `build generator` is removed once item sets and item-level blocks exist. §2 holds the normative rules for the ready set. §3 tables what is not specified.
> **Dependencies:** Phase 01 (grammar), Phase 28 (partial moves), Phase 35 (structural type system), Phase 42 (meta and build), Phase 43 (modules), Phase 44 (packages)
> **Inputs:** struct and class declarations; attributes on declarations and fields; `build input` declarations; the structural predicate grammar
> **Outputs:** the structural loops `for field` and `for item`; the projection `e.(f)`; item sets with a constant count; `when` and `for type` at item position; the retirement of `build generator`

---

## 1. Scope, dependencies, and terms

**Objective.** Let Layer A of Phase 42 reason about field values, sets of declarations and the selection of declarations, so that code written once applies to every field of a type, every declaration carrying an attribute, or every type in a list — without executing user code during type checking and without creating a declaration whose name is computed.

**In scope.** §2.1 field iteration; §2.2 item-level blocks; §2.3 item sets; §2.4 `build generator`.

**Out of scope.** An in-language template or quasi-quote facility (Design SR-D1). Derived structural types (SR-D5). Enum-variant iteration, which stays with Phase 42 §13.2 (SR-D8). Generation from external data, which is a Phase 44 build action writing sources under `.tn-generated/` and needs no rule here (SR-D6). Any change to Layer B.

**Terms.**

| Term | Meaning |
|---|---|
| structural loop | a loop whose body is instantiated once per element of a finite compile-time domain; `for type` (Phase 35) is one |
| handle | the binding of a structural loop; a compile-time entity with no run-time representation |
| projection | the expression `e.(f)` |
| item set | the compile-time set of declarations a `build input` denotes |
| item-level block | a `when` or `for type` at item position |
| contributed declaration | a declaration that exists in a module because an item-level block contributes it |

**Retained rules.** Phase 42 §6 invariant 1 (the type checker never executes arbitrary user code) and invariant 4 (structural iteration is finite and resource-bounded) apply to everything below. `for type F of T.Fields` keeps binding the field's type (Phase 35).

**Increments.** The rules are grouped so that each group can land alone: **I1** = §2.1, **I2** = §2.2, **I3** = §2.3, **I4** = §2.4. I4 MUST NOT land before I2 and I3.

---

## 2. Normative rules

A rule applies from the increment that implements it. Until then the constructs it describes are rejected as they are today (§6).

### 2.1 Field iteration (I1)

<a id="P55.2.1.1"></a>
1. **Form.** `for field` *name* `of` *Type* `.Fields` *block* is a statement. The word `field` introduces this form only when it follows `for`, is followed by a name, and that name is followed by `of`; in every other position it is an ordinary name (Phase 01 rev 17, positional words). So `for field of xs { … }` and `for field in 0..n { … }` are loops over a variable named `field`.

<a id="P55.2.1.2"></a>
2. **Domain.** *Type* MUST be a struct, a class, or a type parameter that is instantiated with one; otherwise the loop is rejected with **E3501**, as the `T.Fields` domain of `for type` is. A struct or class instantiated from a generic declaration is a valid domain, and `f.Type` is the field type after substitution. A **bare type parameter** is a valid domain as well: the body is then checked, and the loop instantiated, once per instantiation of the enclosing function (item 7), and each iteration's field is that of the instantiated type. The loop iterates the fields in declaration order; for a class, the fields of its base classes come first, outermost base first.

<a id="P55.2.1.3"></a>
3. **Handle.** *name* is a field handle. It is not a value: a use of the handle other than through a member (item 4) or as the operand of a projection (item 5) is **E5501**. In particular it cannot initialize a binding, be passed, returned, stored or compared.

<a id="P55.2.1.4"></a>
4. **Members.** For a field handle `f`:

   | Member | Is | Value |
   |---|---|---|
   | `f.name` | a `string` constant | the declared name of the field |
   | `f.index` | a `usize` constant | the position of the field in the order of item 2, counted from 0 |
   | `f.Type` | a type | the type of the field; valid wherever a type is valid, including as a type receiver (`f.Type.Size`), in a predicate (`when (f.Type.Copyable)`) and as an explicit type argument |
   | `f.has_attr(`*string literal*`)` | a `bool` constant | whether the field's declaration carries the attribute of that name |

   `f.name` and `f.index` equal `T.field_name(i)` and `i` for the same field. Any other member is rejected as an unknown member of the handle (**E5504**).

<a id="P55.2.1.5"></a>
5. **Projection.** `e.(f)` is a postfix expression in which `f` names a field handle in scope; another operand between the parentheses is **E5502**. The static type of `e`, disregarding a `read` or `write` view, MUST be the domain type of the loop that binds `f`; otherwise the projection is **E5503**.

<a id="P55.2.1.6"></a>
6. **Meaning of a projection.** `e.(f)` denotes the place that the named field access `e.`*field-name* denotes, and has the type `f.Type`. Every rule that applies to the named access applies to the projection without change: whether a by-value use copies or moves, the gating of partial moves (Phase 28), `read` and `write` access (Phases 11–12), definite initialization and drop. A projection grants no access that the named access would not.

<a id="P55.2.1.7"></a>
7. **Checking.** The body is checked once for each field, with the handle's members replaced by their constants and types. A diagnostic produced while checking one iteration MUST identify the field of that iteration. When *Type* is a type parameter, the body is checked and instantiated once per instantiation of the enclosing function, in the order the instantiations are discovered; a generic function that is never instantiated has no iteration to check (L6).

<a id="P55.2.1.8"></a>
8. **Control flow.** `break` and `continue` are **not allowed** in a `for field` body: each is **E3504**, as in a `for type` body (a structural loop is unrolled, so a jump would have to skip the remaining iterations). A `when` in the body is decided separately in each iteration, as in `for type`; a body that must skip a field uses `when` or `if`.

<a id="P55.2.1.9"></a>
9. **Equivalence.** A program containing the loop behaves as the program in which the loop is replaced by its bodies, one per field in the order of item 2, each with the members and projections replaced as item 7 and item 6 state. Zero fields give zero iterations.

<a id="P55.2.1.10"></a>
10. **Budget.** A `for field` over more than 256 fields is **E3505**, exactly as a `for type` over more than 256 elements is: the limit is per loop, not cumulative, and `.Fields` iteration has no cumulative budget today (limitation L5).

<a id="P55.2.1.11"></a>
11. **Scope.** The scope of *name* is the block of the loop. *name* may shadow an outer name and be shadowed as any binding is. Structural loops may nest; the budget of item 10 counts every iteration of every loop. A closure or nested block in the body sees the handle exactly as the body does, because the program behaves as its unrolling (item 9).

Fields have no visibility of their own (Phase 43 defines none, and a field of an exported struct is readable from another module), so iteration enumerates every field.

### 2.2 Item-level blocks (I2)

<a id="P55.2.2.1"></a>
1. **Forms.** At item position a module MAY contain
   `when (` *predicate* `) {` *items* `}` , followed by zero or more `else when (` *predicate* `) {` *items* `}` and by a final `else {` *items* `}`; and
   `for type` *name* `of` *domain* `{` *items* `}`, where *domain* is a bracketed list of types or a `.Fields`, `.Interfaces`, `.GenericArguments` or `.Elements` domain of a type.
   The final `else` is mandatory (**E4202**). *predicate* uses the structural predicate grammar of Phase 42.

<a id="P55.2.2.2"></a>
2. **Contribution.** A `when` contributes the items of the first arm whose predicate holds, or of the `else` arm when none does. A `for type` contributes its items once for each element of the domain, with *name* replaced by the element. A contributed declaration is an ordinary declaration of the enclosing module: it is resolved, checked, exported and imported like a written one, and `export` or `internal` on it applies as written. The replacement is lexical over the block's
   items: *name* denotes the element wherever it names a type - an annotation, a field, a parameter,
   a return type, a constructor call, a struct literal or a struct pattern - and a declaration inside
   the block that binds *name* (a generic parameter, a nested `for type`) shadows it. Because the
   element is written in place of *name*, it MUST have a source spelling: an element that has none
   (a bare type parameter, an inference variable, a function or closure type, a symbolic array
   length) is **E3501** at the loop, and the repetition is not attempted.

<a id="P55.2.2.3"></a>
3. **Stratification.** A predicate or a domain of an item-level block MUST be decidable from declarations that no item-level block contributes. A predicate or domain that depends on a contributed declaration, directly or through other declarations, is a compile-time dependency cycle (**E4210**), reported at the predicate or domain with the contributed declaration named. A predicate or domain MUST NOT name an item set (§2.3).

<a id="P55.2.2.4"></a>
4. **Unselected arms.** The items of an arm that is not selected are parsed; they are not resolved or checked and produce no diagnostic other than a syntax error.

<a id="P55.2.2.5"></a>
5. **Restrictions.** An item-level block MUST NOT contain another item-level block, an `import`, a `build input`, or a `meta function`; each is **E5507**.

<a id="P55.2.2.6"></a>
6. **Collisions.** Two contributed declarations with one name, or a contributed and a written declaration with one name, are a duplicate definition (**E0203**). An item-level `for type` whose items do not depend on *name* therefore collides for any domain of two or more elements.

<a id="P55.2.2.8"></a>
8. **No type parameters.** No type parameter is in scope at item position, so a `.Fields`, `.Interfaces`, `.GenericArguments` or `.Elements` domain of an item-level `for type` names a concrete type, possibly an instantiation such as `Box<i32>`.

<a id="P55.2.2.7"></a>
7. **Statements stay excluded.** An executable statement at item position remains **E4314** (Phase 43). The statement forms of `when` and `for type` inside a body are unchanged.

### 2.3 Item sets (I3)

<a id="P55.2.3.1"></a>
1. **Declaration.** `build input` *name* `= items_with_attribute(@`*attr*`);` declares an item set named *name* in its module. An item set is not a value: a use of *name* other than `name.count` (item 3) or as the domain of `for item` (item 4) is **E5506**, with a note naming `.count`. This replaces the earlier reading of *name* as an integer (§5, amendment A1).

<a id="P55.2.3.2"></a>
2. **Membership.** The members of the set are the declarations that carry `@`*attr* and are either declared in the module that declares the set, or declared `internal` or `export` in another module of the same package. A declaration of another module with no visibility modifier is not a member. Contributed declarations (§2.2) are members under the same rule.

<a id="P55.2.3.3"></a>
3. **Count.** `name.count` is a `usize` compile-time constant equal to the number of members. It is valid wherever a `const` is: an array length, a `const` initializer, an operand of a predicate inside a body.

<a id="P55.2.3.4"></a>
4. **Loop.** `for item` *c* `of` *name* *block* is a statement and a structural loop over the members. The word `item` introduces this form only after `for` when it is followed by a name and that name by `of`, as `field` is in §2.1 item 1. Members declared in one module are visited in source order. Members of different modules are visited in the order of their module paths (compared as strings, segment by segment), then in source order within a module; the order depends only on the sources.

<a id="P55.2.3.5"></a>
5. **Handle.** *c* is an item handle; like a field handle it is not a value except as stated here (**E5501** otherwise). Its members are `c.name` (a `string` constant, the declared name) and the structural properties `c.IsFunction` and `c.IsType`. When the member is a function, `c` denotes that function: it MAY be called and MAY be used as a function value. When the member is a struct, class, enum or `distinct` type, `c.Type` is that type.

<a id="P55.2.3.6"></a>
6. **Checking.** The body is checked once for each member. A use that the member's kind does not allow — calling a type, `c.Type` of a function — is **E5505**, naming the member. A call whose arguments do not fit a member's signature is the ordinary call diagnostic, naming the member. `when (c.IsFunction)` and `when (c.IsType)` select per iteration, and the unselected arm is not checked for that member.

<a id="P55.2.3.7"></a>
7. **Equivalence, control flow and budget.** §2.1 items 8, 9 and 10 apply with "member"
   for "field". An empty set gives a count of 0 and zero iterations.

<a id="P55.2.3.8"></a>
8. **Locality.** An item set is used in the module that declares it. It cannot be exported or
   imported in this revision: `export build input` and `internal build input` are **E5509** at the
   declaration, and an `import` whose target is an item set is **E5509** at the import.

### 2.4 `build generator` (I4)

<a id="P55.2.4.1"></a>
1. `build generator` is rejected with **E5508**. The diagnostic names the replacements: the declarations written at the top level, or an item-level `when` or `for type` (§2.2).

<a id="P55.2.4.2"></a>
2. `build input` is retained, with its capability diagnostics **E4209** and **E4212**. **E4208**
   and **E4211** - and Phase 43's **E4311**, whose only emitter was the expansion - have no
   remaining emitter and are retired; their numbers are not reused.

---

## 3. Open slices (tabled, not specified)

| ID | Item | State | Blocks | Owner / closure |
|---|---|---|---|---|
| P55-01 | Spelling of the item loop and of the item properties (`for item`, `IsFunction`, `IsType`). The owner accepted `.count` and the field spellings; these three were recommended, not explicitly accepted. Rev 2 only fixed how `item` is recognised, not the choice of word | CLOSED (rev 3) | nothing in I1 or I2; I3 uses the recommended spellings | owner; closes on acceptance or replacement before I3 is implemented |
| P55-02 | Relative order of the members of different modules in `for item`. Recommendation: by module path, then source order | CLOSED (rev 3) | the cross-module order of §2.3 item 4 | owner |
| P55-03 | Whether a member declared in another module must also be imported by the module that iterates it. §2.3 item 2 was written on the reading that no import is needed, because the set is what names the member | CLOSED (rev 3) | cross-module members of §2.3 item 2 | owner |
| P55-04 | Exporting an item set | CLOSED (rev 16) | — | owner, 2026-11-14: prohibited — **E5509** at the declaration and at the import; a consumer that needs one registry shared by several modules reopens it with a membership and visibility rule |
| P55-05 | Target facts as predicate operands (operating system, architecture) | SPECIFIED (rev 18) | Phase 33 §13, Phase 42 §14 | owner, 2026-11-14: `target.os`, `target.arch`, `target.abi`, `target.pointer_bits`, `target.endian` are predicate operands; **not implemented** - until Phase 42 §14 is implemented a predicate can test type properties and constants only |
| P55-06 | Attribute arguments on a field or item handle (the `attr_arg_*` queries of `TypeMeta`) | DEFERRED | — | a consumer; `has_attr` is sufficient for skipping and marking |
| P55-07 | `has_attr` and handle members as operands of `when`. The predicate grammar accepts no call, so `f.has_attr("a")` is usable in `if` and not in `when` | DEFERRED | — | with P55-05 |
| P55-08 | Tuples as a `for field` domain | DEFERRED | — | tuples keep positional access |
| P55-09 | Derived structural types (Design SR-D5) | DEFERRED | — | a consumer that needs a type shaped after another type |
| P55-10 | Enum variants as a structural domain (Design SR-D8) | DEFERRED to Phase 42 §13.2 | — | adoption of the enum-introspection surface |
| P55-11 | The generic half of `for field`: `e.(f)` and `f.Type` over a bare type parameter, and the 256-field budget of an instantiated parameter domain. Rev 7 accepted the domain with the field-independent members (route **C**); **rev 9 closed it** with route **A** - the body is checked and instantiated once per instantiation (§2.1 item 7), which is what the two §7 examples needed. Routes and the ordering analysis: [`phase55-p55-11-deferred-domain.md`](../design/phase55-p55-11-deferred-domain.md) | CLOSED (rev 9) | the generic half of §2.1; the two §7 examples | a design for per-instantiation body checking or a symbolic `FieldOf` type |

No rule of §2 depends on a DEFERRED row. P55-02 and P55-03, now closed, affect only programs whose item set has members in more than one module; P55-04, closed in rev 16, is the locality rule of §2.3 item 8.

---

## 4. Invalid cases and diagnostics

| Code | Condition | Stage | Subject |
|---|---|---|---|
| E3501 (existing) | the domain of a structural loop is not acceptable: a `for field` domain is not a struct, a class or a type parameter instantiated with one, a `for item` domain is not an item set, and an element of an item-level type-derived domain has no source spelling | checking; instantiation for a parameter; item expansion | the domain or the loop |
| E3505 (existing) | structural expansion budget exceeded | checking | the loop |
| E4202 (existing) | item-level `when` without a final `else` | parsing | the `when` |
| E4210 (existing) | a predicate or domain of an item-level block depends on a contributed declaration or names an item set | resolution | the predicate or domain; the declaration in a note |
| E0203 (existing) | a contributed declaration collides with another declaration | resolution | the later declaration |
| E4314 (existing) | executable statement at item position | parsing | the statement |
| **E5501** | a field or item handle used as a value | checking | the use |
| **E5502** | the operand of `.( )` is not a field handle | resolution | the operand |
| **E5503** | the base of a projection is not of the loop's domain type | checking | the base expression |
| **E5505** | a member of an item set used in a way its kind does not allow | checking, per iteration | the use; the member named |
| **E5504** | an unknown member of a field or item handle, and `f.has_attr` outside its called form (`has_attr` is only the called member of §2.1 item 4) | checking | the member |
| E0301 (existing) | the argument of `f.has_attr(...)` is not a string literal | checking | the argument |
| **E5506** | an item set used as a value | checking | the use; a note names `.count` |
| **E5507** | an item-level block contains a nested item-level block, an `import`, a `build input` or a `meta function` | parsing or resolution | the inner declaration |
| **E5508** | `build generator` (from I4) | parsing | the declaration; a note names the replacements |
| **E5509** | an item set is declared `export` or `internal`, or an import names one | resolution | the declaration or the import; a note states the locality rule |

E5501 to E5509 are the range of this phase; no other phase uses E55xx. No warning is defined. No divergence between conforming implementations is permitted for a valid program; how a compiler unrolls, caches and orders this work is not specified.

---

## 5. Limitations, amendments, and assumptions

**Amendments to frozen phases.** Each is a spec change of the owning phase (CHANGELOG entry, revision bump, banner, synchronized views) made in the change set of the increment that needs it, not before.

| # | Phase | Rule today | Becomes | With |
|---|---|---|---|---|
| A1 | 42 (banner increment 9) | a `build input` over `items_with_attribute` is the count of the items, as an integer | an item set (§2.3) | I3 (landed in rev 12: the set and `.count`; `for item` pending) |
| A2 | 42 §11 decisions 4 and 7, §6 invariant 7, §9 DoD item 3, §7 E4208/E4211 | Layer C generates declarations through `build generator` | Layer C is `build input` only; declarations are selected and repeated by item-level blocks | I4 (landed in rev 15; Phase 43's E4311 retired with it) |
| A3 | 35 (structural iteration) | `for type` is the only structural loop | `for field` and `for item` are structural loops sharing its budget | I1, I3 |
| A4 | 01 (grammar) | no `.(`; `when`/`for type` are statements | the projection and the two item forms | I1, I2 |
| A5 | 43 (E4314) | — | unchanged; its message should not present `when`/`for type` as statements only | I2 |

**Limitations of this revision.**

- L1. An item-level `when` can test only what the predicate grammar offers: type properties, constants and named predicates. Selecting by operating system is specified (P55-05, Phase 42 §14) and not yet implemented; until it is, it cannot.
- L2. `f.has_attr` in an `if` leaves both branches checked for every field (P55-07).
- L3. A registry over several modules works only for `internal` or `export` members, and its cross-module order is module path, then source order (P55-02).
- L4. No construct here produces a declaration with a computed name. A program that needs one writes it, or produces source with a Phase 44 build action.
- L5. `.Fields` iteration has no cumulative expansion budget today: the 256 limit of §2.1 item 10 is per loop, as `for type`'s is.
- L6. A loop over a type parameter is checked only for the instantiations the program has: a
  generic function that is never instantiated has no iteration to check (§2.1 item 7), so a
  mistake in its loop body is not reported, and it has no body to lower.
- L7. §2.1 item 7's collapse of a field-independent diagnostic happens in the type
  checker. A diagnostic produced *after* the body is unrolled - in MIR, such as a
  mutation through a `read` access (**E1001**) or a deferred partial move - is reported
  once per iteration, so a two-field loop yields the same error twice with the same
  span. The program's verdict is unchanged.
- L11. `NAME.count` is a const producer: it is accepted in a runtime expression, a `const`
  initializer, an array length and a const-generic argument. It is not spellable directly as a
  predicate operand (`when (NAME.count == 2)`), because the predicate grammar resolves an operand
  through the type namespace; `const C: usize = NAME.count; when (C == 2)` is the accepted form.
- L12. Item 5 says a function member MAY be used as a function value, but a function *item* is not
  a first-class value yet (Phase 49 §2.6): `let f = c;` with an internal function member is
  **E4924**, exactly as `let f = named_fn;` is. Only an `extern(C)`/`extern(native)`/
  `extern(public)` member materializes as a function pointer. Calling the member - `c(args)` - is
  unaffected and works for every function member.

**Assumptions.**

- S1. That Phase 44 build actions are sufficient for generation from external data rests on Phase 44 as written; no action was run for this Specification.
- S2. The fixtures that change with A1 and A2 are `tests/meta/build_input.tn`, `items_with_attribute_count.tn`, `build_generator.tn`, `build_generator_dup.tn`, `build_generator_e4209.tn`, `build_generator_e4211.tn`, `build_generator_forbidden.tn`, and the unit test `generator_emitted_platform_binding_is_e5002` in `crates/resolve/src/stdlib.rs`. The embedded standard library uses no generator.

---

## 6. Evidence

Nothing is implemented. The compiler's behaviour (`main` @ `91d0f0af`, re-run 2026-11-12; rev 1 was written at `4ebcb81c`), which every rule above changes or builds on:

| Program | Today | After |
|---|---|---|
| `for type F of S.Fields { print(F.type_name()); }` | prints the field types in order; a class lists inherited fields first | unchanged |
| `for field f of S.Fields { … }` | E0002 | §2.1 |
| `s.(F)` | E0002 "expected a field name or tuple index after `.`" | §2.1 item 5 |
| `for type F of E.Fields` with an enum `E` | E3501 | unchanged; `for field` rejects it the same way |
| `when` inside a `for type` body | accepted | unchanged; `for field` follows |
| `break`/`continue` inside a `for type` body | **E3504** "`break`/`continue` are not allowed in a `for type` body" | unchanged; `for field` rejects them the same way (§2.1 item 8) |
| a bare type parameter as the `for field` domain | — | **E3504** until P55-11 lands |
| `build input n = items_with_attribute(@a); print(n);` | prints the count | E5506 (§2.3 item 1) |
| `const N: i64 = n;` / `[i32; n]` | E4213 / E4214 | `n.count` is valid in both |
| `when (…) { function f() … } else { … }` at item position | E4314 | §2.2 |
| `for type T of [A, B] { T implements I { … } }` at item position | E0002 | §2.2 |
| `build generator G() { struct T { … } }` | hoists `T` to the top level | E5508 from I4 |
| a statement inside a generator body | E0002 "expected an item" | moot after I4 |
| a field of an exported struct read from another module | accepted (`p.x` on `lib.mk()`) | basis of the last paragraph of §2.1 |
| `for type F of Box<i32>.Fields { … }` with a generic `struct Box<T>` | iterates `i32` | basis of §2.1 item 2 |
| `for field in 0..1 { … }` with a local `field` | an ordinary loop | stays so (§2.1 item 1) |
| copying a `string` field into a new binding | accepted (`string` is `Copyable`) | unchanged; the rejected case of §8 uses a field that owns something |
| an unknown field name in a body (`s.nope`) | E0206 | unchanged; an unknown member of a *handle* is E5504 |

**Conformance scenarios** become fixtures with the increment that implements their rules; §8 lists them.

---

## 7. Examples (informative)

Both examples are generic over `T` and therefore require P55-11; the concrete-domain form is what I1 lands.

Generic equality, written once (uses `==` on the field type, which Phase 50 rev 100 dispatches to `Equatable.equals`; a field type without `==` is E0301 naming that field):

```tn
function same_fields<T>(read a: T, read b: T): bool {
    for field f of T.Fields {
        if (!(a.(f) == b.(f))) { return false; }
    }
    return true;
}
```

Printing, skipping a marked field:

```tn
struct Row { id: i32, @skip cache: i32, name: string, }

function show<T>(read v: T): void {
    for field f of T.Fields {
        if (f.has_attr("skip")) { continue; }
        print(f.name); print("="); println(v.(f));
    }
}
```

A registry over attributes (I3), counting at compile time:

```tn
build input commands = items_with_attribute(@command);
const COMMAND_COUNT: usize = commands.count;

function dispatch(read name: string): bool {
    for item c of commands {
        when (c.IsFunction) { if (name == c.name) { c(); return true; } }
    }
    return false;
}
```

Selection and repetition of declarations (I2):

```tn
when (usize.Size == 8) {
    function word_bits(): i32 { return 64; }
} else {
    function word_bits(): i32 { return 32; }
}

for type T of [i32, i64] {
    T implements Zero { function zero(): T { return 0; } }
}
```

---

## 8. Conformance scenarios

Each row becomes a fixture under `tests/structural/` with its increment. C1-C22 are covered as
of rev 11; C23 and C24 as of rev 12 (`tests/meta/item_set_count_*`); C25-C27 as of rev 14
(`tests/structural/for_item_*` and `tests/modules/item_set_members/`); C28 as of rev 15
(`tests/structural/build_generator_e5508.tn`); C29-C31 as of rev 16
(`tests/structural/build_input_export_e5509.tn`, `build_input_internal_e5509.tn` and
`tests/modules/item_set_import/`); C32-C35 as of rev 17
(`tests/structural/for_type_item_fields.tn`, `..._generic_args.tn`, `..._elements.tn` and
`for_type_item_unnameable_e3501.tn`).

| ID | Increment | Program | Expected | Rule |
|---|---|---|---|---|
| C1 | I1 | `sum<T>` adds `v.(f)` over `P { x: i32, y: i32 }` | `3` for `P(1, 2)` | §2.1 items 6, 9 |
| C2 | I1 | skip a field with `if (!f.has_attr("skip"))` (no `continue`; §2.1 item 8) | the marked field is not printed | §2.1 items 4, 8 |
| C3 | I1 | `for field f of Color.Fields` with `enum Color` | E3501 | §2.1 item 2 |
| C4 | I1 | `let g = f;` in the body | E5501 | §2.1 item 3 |
| C5 | I1 | `other.(f)` with `other: Q`, loop over `P.Fields` | E5503 | §2.1 item 5 |
| C6 | I1 | `f.nope` | E5504 | §2.1 item 4 |
| C7 | I1 | `total + v.(f)` where one field is `string` | the error names that field | §2.1 item 7 |
| C8 | I1 | a field that owns a destructor, `let n = v.(f);` without `--partial-moves` | E0012, as for `v.name` | §2.1 item 6 |
| C9 | I1 | `v.(g) = 0` through a `read` view | E1001, as for `v.x = 0` | §2.1 item 6 |
| C10 | I1 | a struct with no fields | zero iterations, body parsed | §2.1 item 9 |
| C11 | I1 | `class B extends A` | inherited fields first | §2.1 item 2 |
| C12 | I1 | two fields of one type | two iterations told apart by `f.name`/`f.index` | §2.1 item 4 |
| C13 | I1 | `Box<i32>` from a generic `Box<T>`; `f.Type` as `size_of<f.Type>()` | `i32`; accepted | §2.1 items 2, 4 |
| C14 | I1 | `for field of xs { … }` with a variable named `field` | an ordinary loop | §2.1 item 1 |
| C15 | I1 | nested `for field` over two types | the budget counts both | §2.1 items 10, 11 |
| C16 | I2 | per-width `when` at item position | the selected arm only | §2.2 items 1, 2 |
| C17 | I2 | an unselected arm with a type error | accepted; only syntax is checked | §2.2 item 4 |
| C18 | I2 | a `when` whose predicate depends on a declaration another block contributes | E4210 | §2.2 item 3 |
| C19 | I2 | a `when` with no final `else` | E4202 | §2.2 item 1 |
| C20 | I2 | an item-level block inside an item-level block; an `import` inside one | E5507 | §2.2 item 5 |
| C21 | I2 | `for type T of [A, B]` contributing a name that does not use `T` | E0203 | §2.2 item 6 |
| C22 | I2 | `T implements I { … }` per listed type | one block per type | §2.2 item 2 |
| C23 | I3 | `[i32; commands.count]` | the array length is the count | §2.3 item 3 |
| C24 | I3 | `println(commands)` | E5506, a note names `.count` | §2.3 item 1 |
| C25 | I3 | `c()` for a member that is a type | E5505 naming the member | §2.3 item 6 |
| C26 | I3 | an empty set | `.count` is 0, zero iterations | §2.3 item 7 |
| C27 | I3 | a function of another module with no visibility modifier | not a member | §2.3 item 2 |
| C28 | I4 | `build generator G() { … }` | E5508 with a note | §2.4 item 1 |
| C29 | I3 | `export build input n = ...` | E5509 | §2.3 item 8 |
| C30 | I3 | `internal build input n = ...` | E5509 | §2.3 item 8 |
| C31 | I3 | another module imports a set | E5509 at the publication and at the import | §2.3 item 8 |
| C32 | I2 | `for type F of P.Fields { F implements I { … } }` at item position | one block per field type | §2.2 items 1, 2 |
| C33 | I2 | `for type A of Box<i32>.GenericArguments` at item position | one block for `i32` | §2.2 items 1, 2 |
| C34 | I2 | `for type A of (i32, i64).Elements` at item position | one block per tuple element | §2.2 items 1, 2 |
| C35 | I2 | a field of function type in the domain | E3501 (the element has no source spelling) | §2.2 item 2 |

**Counterexample attempts** (all closed by the rule cited): a handle that escapes the loop (§2.1 item 3); projection defeating `read` (item 6); an item-level block selecting itself or depending on another block's output (§2.2 item 3); an item set reaching a function the iterating module cannot name (§2.3 item 2 and P55-03).
