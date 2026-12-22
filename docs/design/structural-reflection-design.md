# Structural reflection and generation — Design

> **Status:** Design, 2026-11-11 (SR-D7 landed 2026-11-14 in Phase 55 rev 15). Not a frozen phase and not normative. Decision SR-D1 records the owner's direction; every other decision is **Proposed** until the owner accepts it. The feature Plan is [`docs/plans/structural-reflection-plan.md`](../plans/structural-reflection-plan.md).
> **Authoring guide:** [`AUTHORING.md`](AUTHORING.md).
> **Evidence:** every statement about current behaviour was checked against the compiler on 2026-11-11 (`main` @ `4ebcb81c`, `tn check`/`tn run`) or read from the cited source; §2 lists it.

## 1. Scope

### 1.1 Problem

The language goal is compile-time metaprogramming "like comptime, without macros". The three layers of [`structural-meta-build.md`](structural-meta-build.md) exist, but none of them delivers it yet:

- Layer A (structural) can enumerate the field **types** of a type and cannot reach the field **values** of an instance, so no generic equality, hash, printing or serialization can be written once.
- Layer B (`meta function`) computes integers and arrays.
- Layer C (`build generator`) hoists a fixed list of declarations to the top level and never consults its inputs; the one working `build input` is a run-time integer.

### 1.2 In scope

1. Field iteration that reaches values (SR-D2).
2. Item sets: a `build input` as a compile-time set that can be counted and iterated (SR-D3).
3. `when` and `for type` at item position (SR-D4).
4. The disposition of `build generator` and of generation from external data (SR-D6, SR-D7).

### 1.3 Non-goals

- An in-language template or quasi-quote language. No construct in this Design creates a declaration whose **name** is computed.
- Executing user code during type checking. Phase 42 invariant 1 is retained unchanged.
- Derived structural types (SR-D5) and enum-variant iteration (SR-D8): shaped here, excluded from the first Specification.
- `const` of `string` (E4503, Phase 45 rev 19) and calling a `meta function` at run time (E4206): separate decisions, not needed by anything below.

### 1.4 Terminology

| Term | Meaning |
|---|---|
| structural loop | a loop the compiler unrolls: the body is instantiated once per element of a finite compile-time domain (`for type` today) |
| handle | the loop binding of a structural loop; a compile-time entity with no run-time representation |
| field handle | the handle of a `for field` loop (SR-D2) |
| projection | `e.(f)`: the field of `e` that the field handle `f` designates |
| item set | the compile-time set of declarations a `build input` denotes (SR-D3) |
| item handle | the handle of a `for item` loop |
| item-level block | a `when` or `for type` at item position (SR-D4) |

### 1.5 Prior rules this Design builds on

| Rule | Source | Position |
|---|---|---|
| The type checker never executes arbitrary user code | Phase 42 §6 invariant 1; `structural-meta-build.md` §19 | retained |
| `for type` is finite, heterogeneous, resource-bounded unrolling | Phase 42 §6 invariant 4; Phase 35 | retained; extended by two new loop kinds |
| `for type F of T.Fields` binds each field's **type** | Phase 35 rev 3+; `crates/parser/src/stmt.rs` (`parse_for_type`) | retained |
| `T.Fields` requires a struct, class or type parameter (E3501) | Phase 35 | retained |
| Layer C produces declarations through `build generator` | Phase 42 §11 frozen decisions 4 and 7, §9 DoD 3 | **proposed for change** (SR-D7) |
| A `build input` over `items_with_attribute` is the count of the items | Phase 42 banner increment 9; `crates/ty/src/check/mod.rs` (`Item::BuildInput`) | **landed** (SR-D3; Phase 55 rev 12: an item set, `NAME.count`; `for item` is still open) |
| A top-level executable statement is E4314 | Phase 43 | retained; SR-D4 adds two item forms, not statements |
| Generated source from a build action is a Phase 44 `Product` under `.tn-generated/` | Phase 44 rev 17–19 | retained; SR-D6 relies on it |
| Enum introspection is blocked on surface adoption | Phase 42 §13.2 | retained (SR-D8 is deferred) |

## 2. Current behaviour (evidence)

| # | Fact | How it was checked |
|---|---|---|
| F1 | `for type F of S.Fields` yields the field types in declaration order; for `class B extends A` it yields the inherited fields first; `B.field_count()` counts them | ran: prints `i32 i64` and `2` |
| F2 | `for type F of E.Fields` on an enum is E3501 | ran |
| F3 | No expression reaches a field through a loop binding: `s.(F)` is E0002 "expected a field name or tuple index after `.`" | ran |
| F4 | `for field f of S.Fields` is E0002 today (the word `field` is free after `for`) | ran |
| F5 | An attribute is accepted on a field (`struct S { @skip a: u8, }`) | ran |
| F6 | `build input n = items_with_attribute(@a);` makes `n` an **item set** whose `n.count` is the number of items carrying `@a`, counted over the item list of the unit being checked (rev 12; before it, `n` itself was that count as an `i64`) | read `crates/ty/src/check/mod.rs` (`count_item`, `collect_item_set_counts`); fixtures `tests/meta/item_set_count_*`, `build_input.tn`, `items_with_attribute_count.tn` |
| F7 | The name is not a value: `println(n)` is **E5506**; `const N: usize = n.count;` and `[i32; n.count]` are accepted, and `print(n.count)` folds (rev 12) | ran (2026-11-13) |
| F8 | `file(...)` is E4209 "not available in v1"; any other capability name is E4209, a network one E4212 | read `crates/resolve/src/lower.rs` |
| F9 | A `build generator` body is moved to the top level before name resolution; its inputs are only checked to exist; a generator with no input behaves the same | read `crates/resolve/src/loader.rs` (`expand_generators`); ran |
| F10 | A statement in a generator body is one E0002 "expected an item" | ran (after the A01-17 fix) |
| F11 | `when (...) { function f() ... }` and `for type T of [...] { T implements I { ... } }` at item position are E4314 / E0002 | ran (2026-11-10) |
| F12 | Phase 42 §12 lists "Exact `meta function` / `build generator` / `build input` grammar" as open, and the design shows a generator body only as `...` (§30, §60) | read |

## 3. Decisions

### SR-D1 — Direction: extend Layer A; no template language in the compiler

**Status:** Accepted as direction (owner, 2026-11-11: asked for this recommendation to be turned into a specification). The individual surfaces below remain Proposed.

Metaprogramming grows by giving Layer A more to reason about (field values, item sets, item-level selection), not by adding a language that builds declarations from text or tokens.

*Rationale.* A template language can do everything below and more, at these costs: generated names do not exist until expansion, so navigation, renaming and search stop working for them; errors point into code nobody wrote; one template consuming another's output needs the worklist that Phase 42 §13.3 deliberately deferred; and the generated code is hidden from the reader. Extended Layer A works on resolved, typed entities and never invents a name. It is also a prerequisite either way: a template language would need the same reflection data to iterate over.

*Alternative considered.* A template sublanguage in the style of Rust procedural-macro frameworks (interpolation, identifier-building filters, control flow). Rejected for the costs above and because it is what "without macros" excludes.

### SR-D2 — `for field`: field iteration with value access

**Status:** Proposed.

```tn
function show<T>(read value: T): void {
    for field f of T.Fields {
        print(f.name);
        print(value.(f));
    }
}
```

1. `for field NAME of TYPE.Fields BLOCK` is a structural loop over the fields of `TYPE`, in the order F1 describes.
2. `NAME` is a field handle with these members:

   | Member | Kind | Value |
   |---|---|---|
   | `f.name` | `string` constant | the field's declared name |
   | `f.index` | `usize` constant | position in the iteration order, from 0 |
   | `f.Type` | type | the field's type, usable wherever a type is (`f.Type.Size`, `when (f.Type.Copyable)`) |
   | `f.has_attr("a")` | `bool` constant | whether the field declaration carries `@a` |

3. `e.(f)` is the projection. It is a place expression equal in every respect to `e.<that field's name>`: same type, same ownership and access rules, same diagnostics. The static type of `e` must be the domain type of the loop that binds `f`.
4. The body is checked once per field, as `for type` bodies are; `break` leaves the loop.

*Alternatives for the spellings.* The loop: reuse `for type F of T.Fields` and add `F.name` (rejected: `F` is a type, and two fields of one type would be indistinguishable). The projection: `e[f]` (reads as indexing and collides with a user index operator) or `f.of(e)` (reads as a call; hides that the result is a place that can be written or moved).

### SR-D3 — Item sets

**Status:** Proposed. Changes F6.

```tn
build input commands = items_with_attribute(@command);

function dispatch(read name: string): bool {
    for item c of commands {
        if (name == c.name) { c(); return true; }
    }
    return false;
}

const COMMAND_COUNT: usize = commands.count;
```

1. A `build input` over `items_with_attribute(@a)` denotes an **item set**: the declarations that carry `@a`.
2. `NAME.count` is a `usize` compile-time constant.
3. `for item NAME of SET BLOCK` is a structural loop over the set, in a deterministic order (SR-O2).
4. An item handle has `c.name` (`string` constant) and two structural properties, `c.IsFunction` and `c.IsType`. When the item is a function, `c` is usable as that function (called, or taken as a value). When it is a type, `c.Type` is that type.
5. A bare use of the set as an integer (today's meaning) stops being valid (SR-O3).

### SR-D4 — `when` and `for type` at item position

**Status:** Proposed.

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

1. An item-level `when` contributes exactly the declarations of its selected arm; the other arms contribute nothing and are not checked beyond syntax. The final `else` stays mandatory (E4202).
2. An item-level `for type` contributes one copy of its declarations per element, with the binding substituted. Declarations of different iterations must not collide (the ordinary duplicate-definition rule applies).
3. **Stratification.** The predicate of an item-level `when` and the domain of an item-level `for type` must be decidable without any declaration that an item-level block contributes. A dependency in that direction is a compile-time dependency cycle (E4210).
4. Item-level blocks do not nest in v1, and may not contain `import`, `export` of a module, `build input`, or a `meta function` (the restrictions Phase 42 already places on generated output).

*Rationale for 3.* It keeps name collection a single pass: every predicate is decided from declarations written outside item-level blocks, then the selected declarations are added once. No worklist is needed (Phase 42 §13.3 triggers 1 and 2 do not fire).

### SR-D5 — Derived structural types

**Status:** Deferred. Trigger: a concrete consumer that needs a type shaped after another type (the ECS column storage of `generic-type-infrastructure-ecs.md`).

Sketch only, to show the direction stays inside Layer A: field names are **copied** from the source type, never built.

```tn
type Columns<T> = struct for field f of T.Fields { f.name: Array<f.Type> }
```

### SR-D6 — Generation from external data belongs to build actions

**Status:** Proposed. No language rule.

Declarations derived from a file (a schema, an interface description) are produced by a Phase 44 build action that writes `.tn` source under `.tn-generated/`. The generated code is on disk, readable and searchable, and Phase 44 already owns its validity and caching. The `file(...)` capability of F8 is not pursued for in-compiler generation.

*Not verified:* this Design did not run a build action end to end; the claim rests on Phase 44 rev 17–19 as written.

### SR-D7 — Retire `build generator`

**Status:** **Landed** (2026-11-14, Phase 55 rev 15). Changed Phase 42 frozen decisions 4 and 7, invariant 7 and DoD item 3 (Phase 42 rev 23), retired Phase 43's **E4311** (Phase 43 rev 14) and corrected Phase 44's P44.3.u5 producer (Phase 44 rev 20); it landed after SR-D3 and SR-D4, so nothing was lost on the way.

By F9, a generator adds no capability: its declarations can be written at the top level with the same result. With SR-D4 covering conditional and repeated declarations and SR-D3 covering attribute-driven code, the construct has no remaining role. It becomes an error with a migration note (the E3510/E3511/E3514 pattern); `build input` stays.

*As built:* a `build generator` declaration is **E5508** at parsing, anchored at `build`, with a note naming the replacements; the parser consumes the shape (an empty body) so the mistake is one diagnostic, and the AST/printer keep it for recovery and `tn fmt`. The expansion, the budget **E4208**, the forbidden-definition check **E4211** and **E4311** were removed with it.

*Alternative.* Keep the syntax and record it as inert. Rejected: an accepted construct that does nothing is a hazard for readers.

### SR-D8 — Enum variants

**Status:** Deferred to its existing owner (Phase 42 §13.2, Phase 46 follow-up). This Design only fixes the shape so the surfaces stay parallel: a `for variant v of E.Variants` structural loop with a handle, like `for field`.

## 4. Observable behaviour and invariants

1. **No user code runs.** Every construct above is decided from declarations and compiler-known facts. (Phase 42 invariant 1.)
2. **No new names.** A program's set of declared names is the set written in its sources, selected by item-level `when` and replicated by item-level `for type` under the names written in the block. No name is computed from a string.
3. **A structural loop is its unrolling.** A program using `for field` or `for item` behaves exactly as the program in which the loop is replaced by its bodies in iteration order, with each handle member replaced by its constant and each projection by the named field access.
4. **Projection adds no power.** `e.(f)` is accepted exactly where the named access would be; it bypasses no ownership, access or visibility rule.
5. **Determinism.** Iteration order, `count`, and the selected arm of an item-level `when` depend only on the sources, the target and the compiler version.
6. **Budgets.** Structural loops count against the existing structural expansion budget (E3505); a budget overrun is a deterministic error (Phase 42 P42.4.post6).

Permitted divergence: none for valid programs. How the compiler unrolls, caches or orders its work is internal.

## 5. Interactions

| Feature | Interaction |
|---|---|
| `for type` (Phase 35) | unchanged; `for field` and `for item` are sibling loop kinds sharing its budget and `break` rule |
| Type predicates, `where`, `when` (Phase 42) | `f.Type.Property` and `c.IsFunction` are predicate operands; the restricted formula grammar is otherwise unchanged. `build generator` is retired (SR-D7); `build input`/`for item` take its role |
| Ownership and partial moves (Phases 09, 28) | a by-value use of `e.(f)` for a non-`Copyable` field is the partial move the named access would be (E0012 without `--partial-moves`) |
| `read`/`write` access (Phases 11–12) | `e.(f)` through a `read` view is a `read` place; writing through it is E1001, as for the named field |
| Classes (Phases 25–26) | inherited fields are iterated first (F1); projection on a class handle reads the object, as the named access does |
| Modules and visibility (Phase 43) | an item set's membership and what a module may reach through it is SR-O1 |
| Packages and build actions (Phase 44) | SR-D6 relies on `.tn-generated/` products; no change to Phase 44 |
| Public ABI (Phase 53) | `std.dynlib.load<Api>` currently relies on a compiler query (`public_required<Api>`) to enumerate fields; `for field` would let the library express it, but no change is proposed here |
| Enums (Phase 46) | none in the first Specification (SR-D8) |

## 6. Open questions and deferrals

| ID | Question | Impact | Resolution or safe deferral |
|---|---|---|---|
| SR-O1 | **Scope and visibility of an item set.** Which declarations belong (the module, the package), and may a module call a function it could not otherwise name because it reached it through the set? | blocks SR-D3 rules on membership and on calling `c` | owner decision. Options: (a) the declaring module only; (b) the package, restricted to what the iterating module may already access; (c) the package, with the set acting as the grant. Recommendation: (b) |
| SR-O2 | **Iteration order of an item set** across modules | blocks the determinism rule of `for item` | follows SR-O1; recommendation: module path, then source order |
| SR-O3 | **Migration of the bare integer meaning** of a `build input` (F6; three fixtures pin it) | blocks the rule for a bare use | owner decision: error with a note naming `.count` (recommended), or keep the integer reading |
| SR-O4 | **Spellings** `for field`, `e.(f)`, `for item`, `.count`, `IsFunction`/`IsType` | block the syntax rules, not the semantics | owner acceptance of SR-D2/SR-D3 as written, or replacements |
| SR-O5 | **Predicate inputs of an item-level `when`.** The language has no target facts as predicate operands (`target()` is E4209), so today a predicate can test only type properties and constants | limits the usefulness of SR-D4, does not block its rules | safe to defer: SR-D4 is complete over the operands that exist; target facts are a separate addition |
| SR-O6 | **Field-level visibility.** This Design did not establish whether a field can be hidden from another module | none on the rules as phrased (invariant 4) | re-check when the Specification is written; if such a rule exists, state whether hidden fields are iterated |
| SR-O7 | **Attribute arguments on a field handle** (`attr_arg_value`, …) | none: `has_attr` is sufficient for the first Specification | deferred; mirror the `TypeMeta` attribute queries when a consumer needs them |
| SR-O8 | **Tuples** as a `for field` domain | none | deferred; `T.Elements` covers arrays today and tuples have positional access |
