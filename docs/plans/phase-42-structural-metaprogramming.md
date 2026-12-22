# Phase 42 — Structural Metaprogramming: Meta Evaluation + Build Generation

> **Revision:** 27 · **Spec:** frozen
> **Implementation status:** Done (with recorded deferrals) — detalhes e histórico: [`docs/status/phase-42.md`](../status/phase-42.md)

> **Rev 27 (2026-11-19, spec change; implemented):** the loop variable of a `for type` has a constant member `E.index` (Phase 35 rev 12), and §3 (P42.3.u7) makes it an operand of a const comparison in a type predicate. Together with rev 26's type identity, a library rejects a component named twice: `for type A of Cs.Elements { for type B of Cs.Elements { when (A == B && A.index < B.index) { compile_error("..."); } else { } } }`. The element-index decision of §12 is closed. No other rule changes. Implemented 2026-11-19: `ConstCompare` operands are classified (`ty::classify_predicate_operand`) as type, const or `E.index`; two types lower to `HirPredicate::TypeIdentity` and are decided at monomorphization on canonical types (a type against a const, or an ordering between types, is E4203 in the checker); `E.index` is `ConstOperand::Literal` where HIR expands the loop and `ConstOperand::LoopIndex` where MIR does, from the `loop_index` map set by the five `for type` arms; the parser reads `E.index` as a path operand and the resolver resolves its base. Fixtures `tests/meta/{type_identity,for_type_index,dup_pack_index,query_distinct_ok,query_duplicate_e4215}.tn`, `tests/typecheck/{type_vs_const,type_ordering}_e4203.tn`, `type_index_not_loop_var_e3513.tn`. Recorded: `A < B` between two bare type names parses as generic arguments (E0002) before it can be E4203; `<=`, `>`, `>=` reach E4203.
>
> **Rev 26 (2026-11-19, spec change; implemented):** §3 (P42.3.u6) gives **type identity** to the comparison operators of a type predicate: `A == B` is true exactly when the two operands denote the same type after substitution, `A != B` is its negation, and an ordering operator between types, or a type against a const operand, is **E4203**. Before, `when (A == B)` between two type names was accepted and always false (gap A42-11), so the arm was silently never taken. The operands are type expressions (a path, a generic instance, a tuple), including the variable of a `for type` loop and a pack element, with `compile_error` (rev 25) a library can now reject a given type; rejecting a component named twice also needs an element index, which is left open (§12). No other rule changes.
>
> **Rev 25 (2026-11-19, spec change; implemented):** §4 specifies `compile_error("message")`, which the spec only showed in an example (audit row P42.4.u4: it is not a builtin, so today it is **E0201**). It is an expression statement with one string-literal argument, allowed only inside an arm of a `when` or the body of a structural `for` (`for type`, `for field`, `for item`); it fires when that arm is selected or that body is instantiated - per instantiation in a generic declaration - and reports **E4215** at the call with the message as the diagnostic text. Any other use is **E4216**. The first consumer is the library `Query<...Cs>` of BLK-3 (a component written twice). No existing rule changes. Implemented 2026-11-19: the builtin `compile_error` (both prelude lists), `Expr::CompileError` in HIR, the E4215 report in the MIR lowering of a selected arm, and the E4216 position check (`structural_depth`, reset by a closure). Fixtures `tests/meta/compile_error_*` and `tests/typecheck/compile_error_*`. Recorded: duplicate detection in a pack needs a type-equality predicate, and `when (A == B)` is accepted and always false (gap A42-11).
>
> **Rev 24 (2026-11-14, spec change; specified, not implemented):** §14 makes the target facts of
> Phase 33 §13 compiler-known values: operands of a type predicate, of a `const` initializer and of a
> Layer B computation, with string literals and `==`/`!=` on strings added to the predicate operands. A
> predicate over target facts alone is decided before any declaration is resolved (no **E4210**). This
> closes Phase 55's P55-05 in the specification; P55-07 (calls in predicates) is unchanged. No existing
> rule changes.
>
> **Rev 23 (Phase 55 rev 15, I4):** **`build generator` is retired.** Layer C is `build input`
> only: the item set over the declaration graph, whose members are selected and repeated by Phase
> 55's item-level `when`/`for type` (§2.2-§2.3). The syntactic pre-pass
> (`resolve::loader::expand_generators`) is removed, and so are its diagnostics: **E4208**
> (generation budget) and **E4211** (forbidden generated definition) - and **E4311**, whose only
> emitter it was (Phase 43 rev 14) - are retired, their numbers not reused. A `build generator`
> declaration is **E5508** at parsing (Phase 55 §2.4), with a note naming the replacements.
> Amended: §2 (in/out of scope), §3's Layer C sketch, §6 invariant 7, §7, §8's run-pass row, §9's
> DoD item 3, §10, §11 decisions 4 and 7, §12, and §13.3.
> **Rev 22 (A42-05, A42-10):** rev 22 text only, no behaviour change: **E4205** is retired as unreachable: a type predicate formula accepts no calls (a call in the formula is a syntax error, E0002), so a meta function can never be used in structural type reasoning. **E4208** (generation budget) is covered by the loader unit tests that pin the budget path (`expand_generators_with_budget`). The status banners no longer say the language has no const generic parameters: it has them (Phases 47 and 54, `ConstTerm`), and what stays deferred for meta is the surface in §13.1.
> **Rev 21 (A44-08): §13.3 records how generator output relates to Phase 44's generated-source validity (P44.3.u5). The single-pass expansion produces no `Product` and persists nothing, so it has no validity state to keep and does not feed the `GenerationState`; that is correct while the expansion is recomputed per compilation and cannot create a namespace root (**E4311**). The trigger to register generator output as a product is the one already listed for the semantic cache: persisting generated output across builds. No behaviour change.
> **Rev 20 (A42-07):** §13.1 gains two rows for the surfaces the Done banner did not cover: the semantic compile-time cache keyed by semantic instance (P42.3.u3/u4) and the transactional generation commit with observed-dependency tracking (P42.5.6/7). Each has an owner and a trigger, and both stay deferred. What exists: a generator's expansion is all-or-nothing within the crate (A42-08); what does not: persistence across builds. No behaviour change.


> **Rev 19 (A42-09):** the Layer B evaluator folds array values: the repetition `[v; N]`, a read `a[i]` of a folded array, and a store into an element or field of a folded local (`t[i] = e`, `t[i] ^= e`, `p.f = e`, any depth). A store the evaluator cannot perform (an index past the end, an unfoldable operand) ends the evaluation, so the initializer is **E4213** instead of folding a constant that skipped the store. The canonical `make_crc_table()` example of §4 now works end to end with a `const` holding the table (Phase 45 rev 17).
> **Dependencies:** Phase 35 (structural type system), Phase 36 (properties)
> **Inputs:** structural properties, type packs, attributes, const-parametric
> type constructors, target/feature configuration
> **Outputs:** `meta function` value evaluation; `build input` item sets (declaration
> generation through `build generator` is retired in Phase 55 rev 15); `type predicate`; a
> unified compile-time query/dependency
> graph with an iterative worklist; budgets and cycle diagnostics.
> **Estimate:** 10–16 weeks

---

## 1. Objective

Give TypedNative powerful metaprogramming **without turning the type checker into
a general interpreter**. Three layers with different power and different trust:

```text
A — Structural Type System    compiler-owned reasoning; no user-code execution
B — Meta Evaluation           bounded, deterministic computation over explicit inputs; produces values
C — Build Generation          explicit declaration generation; sandboxed, capability-based, dependency-tracked
```

The central invariant:

> The type checker never executes arbitrary user code. Structural reasoning is
> compiler-owned; Meta and Build run in explicit, sandboxed, dependency-tracked
> evaluation contexts whose resolved outputs become inputs to later semantic
> analysis.

Layer A is specified in Phase 35; this phase owns Layers B and C and the
unified compile-time architecture.

---

## 2. Scope

**In scope**
- **Layer A completion** (shared with Phase 35): `where`, exhaustive `when`,
  `for type`, and `type predicate`.
- **Layer B — Meta Evaluation**: `meta function` declarations; deterministic,
  no ambient authority, resource-bounded; produces values only (never
  declarations); may feed topologically-later const-parametric declarations.
- **Layer C — Build Generation**: `build input` capabilities only (an item set over the
  declaration graph); declarations are selected and repeated by Phase 55's item-level blocks.
  The `build generator` form is retired (Phase 55 §2.4); declared vs. observed dependency
  tracking and dynamic revalidation stay deferred.
- **Architecture**: one unified compile-time query/dependency graph with an
  iterative worklist; uniform cycle diagnostics; convergence budgets; query
  behavior (memoizable, dependency-tracked, cycle-detectable, incrementally
  invalidated).

**Out of scope**
- General-purpose comptime execution during type checking (forbidden).
- Network access in Build Generation v1.
- Layer C generating new declarations other than by `build input` + item-level blocks: the
  `build generator` form that did it is retired (Phase 55 §2.4).
- Merging the layers into one execution model.

---

## 3. Data model

<a id="P42.3.u1"></a>
<a id="P42.3.u2"></a>
<a id="P42.3.u3"></a>
<a id="P42.3.u4"></a>
```text
TypePredicate  = boolean formula over compiler-known properties
                 ( property, literal, !, &&, ||, parentheses,
                   other predicates, interface satisfaction,
                   const comparisons over compiler-known values,
                   type identity between two types (rev 26) )

MetaFn         = { id, type_params, const_params, params, ret }   // values
MetaCacheEntry = { instance{ fn, type_args, const_args, value_args,
                             target, features, compiler_semver },
                   result, observed_dependencies }

BuildGenerator = { id, inputs: DeclaredInputSet, body }           // declarations
BuildInput     = capability object (file/items_with_attribute/target/…)
BuildCacheEntry = { generator_instance, generated_output,
                    declared_inputs, observed_dependencies,
                    compiler_context_fingerprint }

CompileTimeQuery = sum {
    ResolveDecl, FieldsOf, LayoutOf, Property, EvaluateMeta,
    EvaluateConst, RunGenerator, GeneratedDeclarations,
}
```

<a id="P42.3.u6"></a>
**Type identity (rev 26).** A comparison in a type predicate whose operands are both *types* is a type-identity test,
not a const comparison:

- `A == B` is true exactly when `A` and `B` denote the **same type** once the instantiation is substituted
  (nominal types are equal by definition and arguments, a primitive by kind, a tuple, array, slice and `T?` by their
  parts); `A != B` is its negation. It is decided at the instantiation, like every predicate: while an operand is a
  still-unsubstituted parameter it is undecided, and a `when` arm is never selected on an undecided predicate.
- An operand is a *type* when it resolves in the type namespace to a type, a type parameter, the variable of a
  `for type` loop or an element of a pack; it is a *const* when it is an integer literal, a const parameter or a
  `const` declaration. Two types are an identity test, two consts a const comparison (Phase 54 §2.4); **a type against a
  const, or an ordering operator (`<`, `<=`, `>`, `>=`) between two types, is E4203.**
- Identity is the language's one notion of type equality, not structural similarity: `Unit` and another empty
  struct are different types, and an alias is its target.

```text
for type E of Cs.Elements {
    when (E == Unit) { compile_error("a component must not be Unit"); }
    else { }
}
```

Identity alone does **not** detect a component named twice: the pair loop `for type A ... for type B ...` also
compares every element with itself. The position test that completes it is `E.index` (P42.3.u7, rev 27).

<a id="P42.3.u7"></a>
**Element index in a predicate (rev 27).** `E.index`, for the variable `E` of a `for type` (Phase 35 rev 12), is a
compile-time `usize` constant of each unrolled copy, so a predicate may compare it like any const operand
(`==`, `!=`, `<`, `<=`, `>`, `>=` against another const operand). With type identity (P42.3.u6) a pack can be checked
for a repeated element:

```text
for type A of Cs.Elements {
    for type B of Cs.Elements {
        when (A == B && A.index < B.index) { compile_error("a component is listed twice"); }
        else { }
    }
}
```

The test fires once per later duplicate, at the second occurrence's copy; an element is never compared with itself
because `A.index < B.index` is false there. Each loop is bounded by its own budget (E3505), so the pair costs at most
the product, and that product is an ordinary structural expansion.

<a id="P42.3.u5"></a>
Budgets: `StructuralExpansionDepth`, `StructuralExpansionBudget`,
`GenericInstantiationBudget`, `MetaStepLimit`, `MetaRecursionLimit`,
`MetaMemoryLimit`, `MetaEvaluationCountLimit`, `MaxMetaEvaluations`,
`MaxGeneratedDeclarations`, `MaxGeneratedBytes`,
`MaxCompileTimeDependencyNodes`, `MaxCompileTimeWorklistSteps`.

---

## 4. Interfaces

<a id="P42.4.u1"></a>
<a id="P42.4.u2"></a>
<a id="P42.4.u3"></a>
<a id="P42.4.u4"></a>
```text
# Layer B
meta function make_crc_table() -> [u32; 256] { … }
const CRC_TABLE = make_crc_table();

meta function buffer_size(target: Target, features: Features) -> usize { … }
const BUFFER_SIZE: usize = buffer_size(target, features);
const BUFFER: [u8; BUFFER_SIZE] = [0; BUFFER_SIZE];

# Layer C
build input commands = items_with_attribute(@command);

# Layer A (Phase 35)
function relocate<T>(write dst: T, move src: T) where T.Movable
{
    when (T.TriviallyRelocatable) { raw_memmove(dst, src); }
    else { T.move_into(dst, src); }
}

# diagnostics
compile_error("T is not movable");   // allowed inside `when`/`for type`
```

**`compile_error` (rev 25).** `compile_error("message");` is a **diagnostic**, not an executed call: Layer A
still never runs user code.

- *Form.* An expression statement with exactly one argument, a string literal. Its type is `void`; the rest of the
  arm is checked as usual, so the error is the only consequence.
- *Position.* Only inside a block that belongs to a `when` arm (including `else`) or to the body of a structural
  `for` (`for type`, `for field`, `for item`), at any depth of that block but not inside a closure. Anywhere else, a
  non-literal argument, a wrong arity, and the item-level `when`/`for type` of Phase 55 (an arm there holds items, not
  statements) are **E4216**.
- *When it fires.* Exactly when its arm is **selected** or its loop body is **instantiated**: the `else` arm only when
  every predicate before it is false, and a structural loop once per element it unrolls. An unselected arm is parsed and
  never checked for it. In a generic declaration the selection is per instantiation, so the diagnostic is reported when
  an instantiation selects the arm, with a note naming the instantiation (`in f<i64>`); a generic that nothing
  instantiates, or whose instantiations never select the arm, reports nothing.
- *Diagnostic.* **E4215**, anchored at the call, with the literal as the message. Compilation fails; nothing is
  generated for the failing instantiation.

```text
function first<T>(read x: T): void {
    when (T.Size == 0) { compile_error("a zero-sized value has no first byte"); }
    else { print(1); }
}
```

**Postconditions**
<a id="P42.4.post1"></a>
- Layer A never executes user code.
<a id="P42.4.post2"></a>
- Layer B is deterministic over explicit inputs and has **no** ambient authority
  (no filesystem/network/clock/randomness/process/environment/OS/FFI).
<a id="P42.4.post3"></a>
- Layer B produces values; declarations are Layer C's responsibility.
<a id="P42.4.post4"></a>
- A `meta function`'s own signature may not depend on unresolved Meta execution.
- Layer C uses only explicitly declared capabilities and is transactional.
<a id="P42.4.post5"></a>
- Generated output is type-checked only after it is incorporated into the query
  graph.
<a id="P42.4.post6"></a>
- Every budget overrun is a deterministic compilation error, not a hang.

---

## 5. Algorithm

<a id="P42.5.1"></a>
1. **Declaration shells & initial graph.** Parse declaration shells; build the
   initial query graph of `ResolveDecl`/`FieldsOf`/`Property`/`EvaluateMeta`/
   `RunGenerator` nodes.
<a id="P42.5.2"></a>
2. **Worklist.** Repeatedly resolve every *ready* A/B/C query. When Layer C
   produces ordinary declarations, add them and discover new dependencies;
   repeat until stable.
<a id="P42.5.3"></a>
3. **Cycle/budget validation.** If unresolved work remains, report a uniform
   compile-time dependency cycle, missing dependency, or resource-limit error;
   report generator errors with their span.
<a id="P42.5.4"></a>
4. **Layer B evaluation.** Evaluate `meta function` bodies in a sandbox with
   explicit inputs only; cache by semantic instance key
   (`DefId`+`Substs`+const/value args+target+features+compiler semver); store
   observed dependencies.
<a id="P42.5.5"></a>
5. **Staging.** A fully resolved top-level Meta constant with a statically
   declared const-compatible type may parameterize later declarations (array
   lengths, SIMD lanes, matrix dims, const generics, alignment).
<a id="P42.5.6"></a>
6. **Layer C generation.** Run generators with their declared capability inputs;
   on success commit outputs and observed dependencies atomically; on failure
   discard new outputs and preserve the previous valid state.
<a id="P42.5.7"></a>
7. **Revalidation.** On subsequent builds, revalidate previously observed
   dependencies; reuse the cache if valid; otherwise rerun and transactionally
   replace the observed dependency edges (removing edges no longer observed).
8. **Hand off.** After convergence, normal semantic analysis proceeds; Layer A
   remains available as a query subsystem during type checking and
   monomorphization.

---

## 6. Invariants

1. The type checker never executes arbitrary user code.
2. Layer A is entirely compiler-owned and structural.
<a id="P42.6.3"></a>
3. `where` expresses structural input constraints; `when` expresses exhaustive
   structural selection; every `when` chain ends with `else`.
<a id="P42.6.4"></a>
4. `for type` is finite, heterogeneous, resource-bounded structural unrolling.
<a id="P42.6.5"></a>
5. Type predicates form an acyclic dependency graph, checked when declarations
   are resolved (never lazily at point of use).
6. Layer B executes user code but produces values, not declarations; no ambient
   authority; deterministic over explicit inputs; step/recursion/memory bounded.
<a id="P42.6.7"></a>
<a id="P42.6.7b"></a>
7. Layer C may generate declarations; receives only explicitly declared
   capabilities; has no ambient authority; v1 cannot generate new Meta/Build
   definitions.
<a id="P42.6.8"></a>
8. A/B/C share one compile-time dependency/query graph; structural queries
   issued during B/C resolution participate in it.
9. Compile-time dependency cycles are reported uniformly.
10. Resolution is an iterative worklist/fixed-point process; generated output is
    committed transactionally; observed dependencies are re-recorded after every
    successful generator run and obsolete edges removed.
<a id="P42.6.11"></a>
11. Meta cache keys include type/const/value arguments and use semantic identity
    (`DefId`/`TyId`/`Substs`), never textual names.
<a id="P42.6.12"></a>
12. Network access is unavailable to Build Generation in v1.
<a id="P42.6.13"></a>
13. Structural properties are not user-implemented interfaces; plugins cannot add
    new fundamental `T.SomeProperty` semantics.

---

## 7. Diagnostics

| Code | Meaning |
|---|---|
| E4201 | `where` constraint not satisfied |
| E4202 | `when` not exhaustive (missing final `else`) |
| E4203 | type predicate grammar violation (rev 26: a type against a const, an ordering operator between two types) |
| E4204 | type predicate dependency cycle |
| E4205 | *(retired, rev 22)* meta function used in structural type reasoning: unreachable, a type predicate accepts no calls (E0002) |
| E4206 | Meta/Build layer violation (e.g. B calling C, A calling B/C) |
| E4207 | Meta evaluation budget exceeded |
| E4208 | (retired, Phase 55 rev 15) Build generation budget exceeded - the generator form is gone; the number is not reused |
| E4209 | Build generator observed an undeclared dependency / missing capability |
| E4210 | compile-time dependency cycle |
| E4211 | (retired, Phase 55 rev 15) generator attempted a forbidden declaration - the generator form is gone; the number is not reused |
| E4212 | network capability unavailable in v1 |
| E4213 | a const initializer is not a compile-time constant |
| E4214 | a const-position name is not a declared const |
| E4215 | `compile_error("message")` fired: its `when` arm was selected or its structural-loop body instantiated (rev 25) |
| E4216 | `compile_error` misplaced: outside a `when` arm or structural-loop body, in a closure, at item level, with a non-literal argument or a wrong arity (rev 25) |

---

## 8. Test plan

| Category | Cases |
|---|---|
| run-pass | `type predicate DenseCompatible<T>` composition; type identity `A == B` / `A != B` over a pack and over generic arguments (rev 26); the duplicate-pack check with `A.index < B.index` (rev 27); `when`/`for type` structural serialization over `T.Fields`; Meta table/const feeding an array length; item sets (`.count`, `for item`) and item-level blocks contributing declarations |
| compile-fail | E4201–E4212 (each diagnostic); rev 26: E4203 for a type against a const and for `<` between two types; E4215/E4216 (rev 25: the selected arm, the unselected arm that stays silent, the generic reported per instantiation with its note, `for type` over a pack, each misplaced form) |
| unit | Meta determinism and cache-key identity; predicate DAG acyclicity; dependency revalidation/transactional commit; budget accounting |
| tooling | query graph is dependency-tracked/cycle-detectable; generated AST indexed as normal declarations |

---

## 9. Acceptance (DoD)

1. Structural specialization (`where`/`when`/`for type`/type predicates) works
   with no user-code execution; Phase 35 Layer A is complete.
<a id="P42.9.2"></a>
2. `meta function` computes values deterministically, sandboxed and budgeted, and
   can feed a later const-parametric declaration through staging.
<a id="P42.9.3"></a>
3. `build input` item sets select declarations by capability, and item-level `when`/`for type`
   repeat them; no network access is involved. (`build generator` is retired, Phase 55 §2.4.)
<a id="P42.9.4"></a>
4. Compile-time dependency cycles and budget overruns are reported deterministically.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Layer-boundary erosion (A calling B/C) | Explicit invocation matrix + E4205/E4206. |
| Unbounded expansion/execution | Budgets at every layer; deterministic diagnostics. |
| Cache/invalidation bugs | Semantic-identity cache keys; transactional commit; re-record observed dependencies. |
| Item-block repetition blow-up | the per-loop **E3505** budget (Phase 55 §2.1 item 10). |
| Tooling regressions | Layer A stays execution-free; B/C caches exposed to the LSP. |

---

## 11. Frozen decisions

1. Three distinct layers A/B/C; the type checker never executes arbitrary user
   code.
2. Layer A is compiler-owned structural reasoning (`where`/`when`/`for type`/
   type predicates) and is not user-extensible.
3. Layer B (`meta function`) produces values only, with no ambient authority,
   deterministic over explicit inputs, and budget-bounded.
4. Layer C is `build input` only: an item set over the declaration graph, whose members are
   selected and repeated by item-level blocks (Phase 55 §2.2-§2.3). The `build generator` form
   is retired (Phase 55 §2.4).
5. `build input` capabilities are object-capability style
   (`schema.read_text()`, not `std.fs.read("…")`).
6. Network access is unavailable to Build Generation in v1; downloads belong to
   package management/build orchestration.
7. Declaration generation is retired with `build generator` (Phase 55 §2.4); an item-level
   block only repeats ordinary declarations, and an `import` or a nested block inside one is
   **E5507** (Phase 55 §2.2 item 5).
8. A/B/C share one compile-time query/dependency graph with a unified worklist
   and uniform cycle diagnostics.
9. Meta arguments use semantic identity (`DefId`/`TyId`/`Substs`) in cache keys.
<a id="P42.11.13"></a>
13. (rev 9; resolved in rev 15) Staging into SIMD lanes/matrix dimensions (`vec<T, N>`) needed a grammar decision because a bare identifier in a type-argument slot is ambiguous between a type parameter and a `const` name. Resolution: the trailing numeric argument positions of `vec`/`simd`/`mat` (indices 1 for `vec`/`simd`, 1–2 for `mat`) are parsed as `const` names or integer literals; all other positions remain type arguments.

10. Structural properties are not user-implemented interfaces; plugins may add
    lints/attribute consumers/build tooling, not new fundamental properties.

---

## 12. Open decisions

- Exact `meta function` / `build input` grammar (settled in practice by Phase 55; the
  `build generator` form is retired).
- Whether `requires <condition>` contracts land here or in Phase 40.
- Whether `type predicate` is available before Phase 42 (Phase 35 lists it).
- Query-engine implementation (custom vs Salsa-like); the spec only requires the
  architectural behavior.
- Incremental-compilation boundary with Phase 29 (deferred).
- Exact capability set exposed to Build Generation beyond files/attributes/target.
- ~~An element index for `for type`~~ - decided in rev 27 (`E.index`, P42.3.u7, Phase 35 rev 12).

---

## 13. G10 disposition — blocked surfaces and single-pass boundary (rev 18)

Recorded by gap-closure package **G10** (Phase 42 after G07/G14). No code
changes: each item names its owner, dependency, and trigger. The only surface
whose *technical* blocker was removed is enum introspection, and it remains
blocked on **surface adoption**, not on layout.

### 13.1 Blocked-surface disposition

| Surface | Exact blocked construct | Owner / dependency | Trigger |
|---|---|---|---|
| Const generics | a const generic parameter in type position: `[T; N]` with an in-scope generic `N`; `vec<T, N>`/`simd<T, N>`/`mat<T, R, C>` with a generic `N`/`R`/`C`; a `where` clause over such a parameter | **G14** — adopt the fixed-array/const-generics Design (historical draft identifier 47) as a numbered specification | that specification is adopted and frozen; `ty::GenericParam`/`Substitution` then gain the const kind (the pack encoding precedent is phase-35 frozen decision 7) |
| Method `where` / generic methods | a `function`/`extension` method with its own type/const parameters and a method-level `where` | **Phase 48 / G14** — generic methods + extensions, which depend on const generics | Phase 48 is adopted/frozen after the const-generics spec; method-level use of the existing Phase 42 predicates then follows |
| `T.Variants` / `meta.enum_*` | enum introspection: `for type V of E.Variants`, `meta.enum_count<T>()`, `meta.enum_variants<T>()`, `meta.enum_index(Variant)` | **Phase 46 follow-up (G07 remaining) with Phases 35/42** | the enum-introspection **surface** is adopted (spelling + variant-descriptor API + list-valued result); layout is no longer a blocker |
| Semantic compile-time cache | a cache of `meta function`/predicate results keyed by semantic instance (`DefId`/`TyId`/`Substs`), P42.3.u3/u4 | **Phase 42**, with the worklist below | the same trigger as the worklist, or a measured evaluation cost that repeats within one build |
| Transactional generation commit with observed dependencies | committing generated outputs and re-recorded observed-dependency edges atomically, and revalidating them on a later build, P42.5.6/7 | **Phase 42 / Phase 44** (build-graph cache) | incremental invalidation of generated output across builds (§13.3 trigger 3) |
| Unified query/worklist | a general memoized compile-time dependency graph with an iterative worklist | **Phase 42** — single-pass v1 is the accepted boundary | a cross-generator dependency, generated-item ordering/circularity, or required incremental invalidation appears (§13.3) |

### 13.2 `T.Variants` / `meta.enum_*` — why it is not implementable yet

Enum layout landed (Phase 46 G07 core): `ty::TypeTables::enum_variants`
(`crates/ty/src/tables.rs:27`) maps an enum `DefId` to its variant `DefId`s in
lexical order, `ty::layout::enum_layout` (`crates/ty/src/layout.rs:245`)
computes the tag+payload layout, and `ty::meta::enum_discriminant`
(`crates/ty/src/meta.rs:29`) already returns the lexical ordinal. The actual
blocker is now **surface adoption**, because no frozen phase adopts the
introspection surface:

- Phase 35 §3 lists `Enum.Variants` as a `for type` domain but does not define
  what the loop variable denotes; the implemented `for type` model binds a
  *type* substituted through `comptime_subst` (a `DefId → TyId` map in
  `crates/hir/src/lower.rs`), and a variant is a value-level `DefId`, not a
  type. `docs/design/structural-meta-build.md` §17 is likewise schematic.
- The Phase 46 companion draft
  (`docs/design/typednative_phase_46_user_defined_enums_full_match.md` §24–§28)
  proposes `meta.enum_count<T>()` / `meta.enum_variants<T>()` /
  `meta.enum_index(Direction.East)` but states the spelling "may be refined"
  and that the variant descriptor/query API "belongs to Phases 35/42".
- The proposal also needs surfaces the tree does not have: a `meta.` namespace
  (all current `TypeMeta` queries are bare names routed through
  `ty::meta::meta_field_of`), a list-valued meta result (`MetaResult` is
  `Int | Str | Bool`), and a variant-designator argument for `enum_index`
  (current query arguments are a constant `int`/`str` or a type).

The proposed rule that `enum_index` returns the lexical ordinal, distinct from
any runtime discriminant, is consistent with the already-implemented
`ty::meta::enum_discriminant`. Implementing the provisional surface now would
freeze a spelling the design explicitly left open and create exactly the
surface drift the design-conformance registry tracks. The bounded,
ready-to-implement core is a single compiler-owned integer query over
`tables.enum_variants` (`enum_count`, and `enum_index` given a variant
designator); it lands with the adopted spelling, not before.

### 13.3 Single-pass v1 boundary

> Rev 21 (A44-08): generator output is not a Phase 44 `Product` and is not recorded in the `GenerationState`; see the validity note at the top of this document.

**Retired (rev 23, Phase 55 rev 15).** There is no declaration generator any more: a
`build generator` declaration is **E5508** at parsing, and the syntactic pre-pass, the
generated-declaration budget **E4208**, the forbidden-definition check **E4211** and
**E4311** are gone. Declaration selection is `build input` (an item set) plus Phase 55's
item-level `when`/`for type`, which expand ordinary declarations before resolution.

What the retired generation **did** (kept as history):

- `build generator` bodies were expanded by a syntactic pre-pass that moved every
  declaration in the body to the end of the crate before resolution and checking.
- The expansion was deterministic and order-fixed (source order), budgeted by **E4208**,
  rejecting generated modules/imports/exports (**E4311**) and new Meta/Build definitions
  (**E4211**), and committing transactionally per generator.

What it did **not** provide:

- **Cross-generator dependencies.** A generator body was a fixed syntactic list; it could
  not read another generator's generated output.
- **Iterative convergence / fixpoint.** §5 step 2's worklist and §5 step 7's
  revalidation are not implemented. Generation happens once, before resolution.
- **Semantic dependency tracking / invalidation.** `CompileTimeQuery`,
  `BuildCacheEntry.observed_dependencies`, transactional commit, and
  re-recorded dependency edges (§3, §4, §5) are specified but absent. The
  existing `Session`/`AnalysisDb` incremental cache keys on the build-graph/
  action layer, not on the semantic compile-time query graph, and does not
  satisfy this requirement.
- **Uniform cycle diagnostics across A/B/C.** Direct `meta function`
  self-recursion is **E4210**; indirect recursion terminates via the budget
  **E4207**; there is no general dependency-cycle detector.

**Worklist trigger (explicit).** Introduce the unified query/worklist only when
one of these is real, not speculatively:

1. a generator (or `const`/`meta` evaluation) must consume a declaration
   produced by a *different* generator — a cross-generator edge;
2. generated declarations become order-dependent or mutually referential (the
   fixed source-order, pre-resolution expansion cannot converge);
3. incremental invalidation of generated output must survive across builds,
   i.e. Phase 29/44 orchestration needs semantic dependency edges rather than
   the build-graph cache.

Until one occurs, single-pass generation is the accepted v1 boundary. This
matches G10: "Design a unified query/worklist only when incremental generation
or cross-generator dependencies require it."

### 13.4 Spec gaps / conflicts recorded (not resolved)

1. **`T.Variants` vs `meta.enum_*`.** The Phase 35/42 banner names
   `T.Variants` (a `for type` property domain); the Phase 46 draft names
   `meta.enum_*` (a namespaced query family). Both are proposals; neither is
   frozen. The adopted spelling is an open decision owned by the Phase 46
   follow-up with Phases 35/42.
2. **`TypeMeta` data model omits variants.** Phase 35 §3 `TypeMeta<T>` lists
   `fields, generic_arguments, interfaces, attributes` but no variant list;
   §4 lists `property_of(…) -> Bool | enum | List<TyId>`. Enum introspection
   therefore needs either a new `variants` member or a separate query family.
3. **`meta.` namespace / turbofish spelling.** The Phase 46 draft writes
   `meta.enum_count<Direction>()`. No `meta.` namespace exists in the tree, and
   the frozen direction removed general `::` turbofish (**E3510**) in favour of
   type-as-receiver. The query spelling is unresolved.
4. **`T.Variants` domain binding.** `structural-meta-build.md` §16–§17 and
   Phase 35 §2 list `Enum.Variants` as a `for type` domain, but the model binds
   a type while a variant is not a type. The binding semantics are undefined.
5. **const-generics draft filename.** The fixed-array/const-generics Design is
   `docs/design/typednative_phase_47_fixed_arrays_const_generics.md`, but its
   historical identifier conflicts with the frozen async Phase 47; G14 owns
   renumbering (already recorded in `docs/design/README.md`; restated here for
   ownership).

---

## 14. Target facts as compiler-known values (rev 24)

**Status: implemented (2026-11-21).** A predicate accepts `target.<fact> <op> <literal>` (`PredicateExpr::Target`, parsed in `parse_target_predicate`, decided by `ty::eval_target_compare` in the checker and in the HIR lowering, never E4210); a string fact compares with `==`/`!=` against a string literal, `pointer_bits` with any comparison against an integer, and a string against an integer or an ordering between strings is E4203. `when (target.os == "windows")` is valid at item and statement position. A `const` initializer reads a target fact (the evaluator folds string equality). A `meta function` taking the target as an input (item 4, second sentence) is unchanged. Tests: `tests/target/target_facts_*.tn` and `crates/driver/tests/target_facts.rs`.

<a id="P42.14.1"></a>
1. **Compiler-known values.** The target facts of Phase 33 §13 (`target.os`, `target.arch`,
   `target.abi`, `target.pointer_bits`, `target.endian`) are compiler-known values in the sense of §3.
   They are read-only, they are explicit inputs of the compilation (the target is already part of the
   `MetaCacheEntry` instance key), and so Layer B keeps its rule of no ambient authority.

<a id="P42.14.2"></a>
2. **Predicate operands.** A type predicate formula (§3) may use a target fact as an operand, a string
   literal as an operand, and `==` / `!=` between two strings; the integer comparisons already accepted
   apply to `target.pointer_bits`. `&&`, `||`, `!` and parentheses are unchanged. A predicate over target
   facts needs no type, so `when (target.os == "windows") { ... }` is valid wherever `when` is
   (Phase 55 §2.2, item and statement position). Comparing a string with an integer is **E4203**.

<a id="P42.14.3"></a>
3. **Decidable first.** A target fact depends on no declaration, so a predicate over target facts alone
   is decided before any declaration is resolved. It is never **E4210** (a predicate that depends on a
   declaration an item-level block contributes).

<a id="P42.14.4"></a>
4. **`const` and Layer B.** A `const` initializer and a `meta function` may read a target fact; the
   value folds like any compiler-known value. The explicit `target: Target` input of §4 is unchanged.

<a id="P42.14.5"></a>
5. **Interactions.** Phase 55 P55-05 closes in the specification (Phase 55 rev 18); P55-07 - calls such
   as `f.has_attr(...)` in a predicate - is unchanged. The static `if` (Phase 03 §5.12) uses the same
   evaluator.

<a id="P42.14.6"></a>
6. **Not specified.** String ordering, concatenation, and `target.has_feature(...)`.

