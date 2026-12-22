# P55-11 — `for field` over a bare type parameter: route analysis (note)

> **Status:** decision note, 2026-11-13, revision 6 — **closed: routes C and A are
> implemented** (C in Phase 55 rev 7, A in rev 9). Not normative: the Specification is
> [`phase-55-structural-reflection.md`](../plans/phase-55-structural-reflection.md) (revision 9,
> §2.1 item 2 and item 7, and the P55-11 row of §3) and it wins over this note.
>
> **Scope:** the deferred domain of I1. Everything else of I1 is implemented (commit
> `825dcdd2`); a bare type parameter as the `for field` domain is **E3504** today.

---

## 1. What the Specification asks for

§2.1 item 2 makes a type parameter instantiated with a struct or a class a valid domain, and
item 7 says what makes it work: "When *Type* is a type parameter, the body is checked at each
instantiation." The two §7 examples are written that way — a generic `same_fields<T>` that
compares `a.(f)` with `b.(f)`, and a generic `show<T>` that prints `v.(f)`.

## 2. Measurements (compiler @ `825dcdd2`)

1. **MIR already monomorphizes a structural loop per instance.**
   `HirStmt::ForTypeFields { of, var_def, body }` (`crates/mir/src/lower.rs:2444`)
   substitutes `of`, reads `ty::type_fields_of`, and re-lowers `body` once per field with
   `subst[var_def] = field_ty`. The *expansion* machinery a deferred field loop needs
   therefore exists and is the same one `for type` uses.
2. **A `Param` is strict, not a wildcard.** `for type F of T.Fields { let x: F = 0; }` inside
   a generic function is **E0301** `mismatched types: expected F, found _`. A body checked
   once against `T` cannot be silently permissive.
3. **A `Param`-typed value has no textual form.** `print`/`println` of a value of type `T`
   inside a generic body is **E0313** ("this value has no textual form"), because the form is
   chosen while checking. `print(size_of<T>())` is fine (the value is `usize`).
   ⇒ `println(v.(f))` and `a.(f) == b.(f)` — the two §7 examples — **cannot** be checked once.
   The field's type has to be known when the body is checked.

Measurement 3 is the decisive one: any route that types the body once (with `Param`, with a
symbolic type, or with `Unknown`) either rejects the canonical examples or accepts bodies it
never verified.

## 3. Routes

### A — per-instantiation re-check (the Specification's wording)

| Piece | Where | What |
|---|---|---|
| 1 | `hir` | `Stmt::ForFieldParam { of, handle, body }` and unresolved `Expr::ForFieldProjection` / `ForFieldMember`, because HIR runs **after** `finish` and lowers a generic body once |
| 2 | `mir` | the expansion arm: `subst_ty(of)`, `type_field_infos`, one body per field, resolving the projection's field `DefId`/type and the members to constants (the `ForTypeFields` shape) |
| 3 | `ty` | `finish` re-checks each recorded deferred loop once per discovered instance: bind the function's generics and parameters from the instance, open a layer keyed by *(instance, path)*, check the body — in a **fixpoint**, because re-checking can discover instances |
| 4 | `ty`/`hir` | placeholder types for the projection and `f.Type` that HIR carries and MIR overwrites (they must never reach codegen) |
| 5 | policy | a diagnostic that repeats per instance, and the interaction with L7 |

Cost: AST/HIR/MIR + checker, ≈ 400–700 lines, and the fixpoint (termination, instance
discovery order, duplicate diagnostics) is the real risk. This is a phase increment, not an
I1 tail.

### B — a symbolic `FieldOf(param, index)` type (rejected)

Every kind-inspecting site would need a rule: textual form (E0313 today), coercion, layout,
drop, `==`, iterators. Measurement 3 shows the first obstacle is the textual form, and a
symbolic type would make bodies that are valid at *every* instantiation fail. It buys nothing
A does not give.

### C — the restricted generic form, now

Accept `for field f of T.Fields` when the body uses only the field-independent members:
`f.name`, `f.index` and `f.has_attr("…")`. Reject `v.(f)` and `f.Type` with a specific
diagnostic that names P55-11 (instead of today's blanket E3504 on the domain).

| Piece | Where | What |
|---|---|---|
| 1 | `hir` | the same `Stmt::ForFieldParam` marker as A |
| 2 | `mir` | the same expansion arm as A; the members become constants from the field list |
| 3 | `ty` | the checker accepts the parameter domain, types the members, and reports the projection / `f.Type` as deferred |

No checker fixpoint, no placeholders, no spec item 7 work. Cost ≈ 150–250 lines. **Every body
it accepts is well-typed for every instance**, so it creates no unchecked hole. It is also a
strict subset of A's mechanics: A later only *lifts* the restriction, and the marker already
exists.

What it delivers on its own: generic field-name enumeration and attribute-driven descriptions
(`for field f of T.Fields { if (!f.has_attr("skip")) { print(f.name); } }`), which is the half
of the feature that does not need the field's type.

## 4. Recommendation

**C now, A next.** C is the part of P55-11 that the current checker can verify honestly, it
reuses the `for type` expansion path, and it does not foreclose A — it builds the marker and
the MIR arm A needs. A stays the target of §2.1 item 7 and becomes a phase increment with its
own note.

## 5. Decision (taken 2026-11-13: route C)

The owner chose **route C**. As built: `Stmt::ForFieldParam` in HIR (the loop is expanded at
monomorphization, as `Stmt::ForTypeFields` already is), `Expr::ForFieldMember` for the three
members, MIR resolves each against the instantiated field list, and the 256-field budget is
enforced where the count is known - at monomorphization. P55-11 remains DEFERRED for the
projection, `f.Type`, and §2.1 item 7's per-instantiation check (route A).

The options that were on the table:


1. Accept **C** as the interim surface (Specification rev 7: "with a type parameter as the
   domain the body may use only the members that do not depend on the field's type; the
   projection and `f.Type` are **E3504** until P55-11 lands"), and schedule **A** separately.
2. Or go straight to **A** (no interim surface; the domain stays **E3504** until then).
3. Or keep the domain **E3504** and leave P55-11 where it is.

Under (1) the P55-11 row stays DEFERRED with a narrower statement of what is missing (the
projection and `f.Type` over a parameter), and §2.1 item 7 keeps its wording for A.

## 7. Why route A is its own increment: the ordering (measured 2026-11-13)

Three facts make route A a small refactor of `finish`, not a local addition.

1. **Instance identity is not stable where the re-check would need it.** `Checker::instances`
   is append-only while items are checked, and `canonicalize_inferred_types` *rebuilds* it
   (dedup by `(def, canonical args)`) - so an ordinal taken before that dedup does not name
   the same instance afterwards, while HIR iterates the final `CheckResult::instances`.
   A path key must name the final list.
2. **The re-check creates new literals and inference variables.** `finish` runs
   `default_packs` -> `default_numeric` -> `canonicalize_inferred_types` (14137-14142) and the
   integer-literal validation only at 14218. Before `default_numeric` the instance arguments
   may still be open (`Infer`); after `canonicalize` the literals the re-check creates are
   never defaulted and the debug postcondition ("no `Infer` survives") fires.
3. **Binding a function for an instance is more than its parameters.** `check_fn` fills
   `local_types` from `tables.fn_sigs` - the **parametric** types - and a faithful re-check
   must bind `local_types` to the substituted parameter types, `param_tys` to the instance
   arguments (so an annotation `T` lowers to the concrete type), and restore `ret_stack`,
   `current_callable`, `loop_depth`, `trusted_depth`, plus the enclosing `reducers`,
   `parallel_scopes` and `sync_ok` when the loop sits inside a `parallel` or `reduce`.

**Proposed order** (to be implemented and measured step by step):

1. `finalize_instances()` early in `finish`: the dedup+canonicalization currently inside
   `canonicalize_inferred_types` (13972-13988), run once over the completed list.
2. The re-check iterates a **snapshot** of that list (stable indices); instance keys are the
   snapshot position. Instances the re-check discovers are *appended*, so they get later
   indices and HIR - which iterates the final list - expands them too. Nested deferred loops of
   a newly discovered instance are re-checked by continuing past the snapshot end.
3. `default_numeric` and `canonicalize_inferred_types` run again for what the re-check
   created (both are rebuilds; the second pass over an already-canonical map is the identity).
4. The literal validation and the `open_lets` sweep then see the re-check's nodes, which is
   what they already do for every node - provided the re-check runs **before** them.

The concrete path of `for field` (route C's shape, `FieldPath` keyed by `(loop, index)`) already
proves steps 1-4 for a monomorphic body: the only new axis is the instance, and it is an outer
path element.

## 8. Route A attempted and reverted: HIR lowers one body per *definition* (measured 2026-11-13)

A full implementation of route A was written and measured; the checker half works, the lowering
half cannot be done in HIR. It was reverted rather than half-landed, and route C stays in the
tree (commit `e9fa759b`).

**What worked (the checker half).** The item pass records the loop instead of checking it; after
`canonicalize_inferred_types`, `finish` checks it once per instantiation - binding `param_tys`,
the value parameters (`local_types`, substituted), `ret_stack`, `current_callable`,
`loop_depth`, `trusted_depth`, and the enclosing `reducers`/`parallel_scopes`/`sync_ok`/narrowing
scopes - and once per field into a layer keyed by `[Instance(i), Field(loop, j)]`. Measured
before the revert: `e.(f)` and `f.Type` type-checked per instance, `same_fields` (the §7 example)
ran, a field-specific error carried the note `in field name` once, and the 256-field budget
reported E3505 per instance. What it creates is picked up by the `default_numeric` /
`canonicalize_inferred_types` / literal passes that follow it.

**Why the lowering cannot follow in HIR.** `HirFn` is **one per definition** and MIR
monomorphizes that body per instance (`crates/mir/src/lower.rs:233`: `pending` (def, substs) ->
`hir.functions.iter().find(|f| f.def == *def)`). Expanding the deferred loop in HIR therefore
writes *every* instance's field list into the one generic body, and MIR then copies all of it
into each instance: measured with `names(Pair)` then `names(Single)`, each call printed
`left right only`. A per-instance expansion needs a per-instance *body*.

**The shape route A must take.** One `HirFn` per instantiation of a function that contains a
deferred loop: a key on `HirFn` (e.g. `instance: Option<GenericArgs>`, compared by equality so
the `pending` order does not matter) and a MIR lookup that prefers it, with an internal error -
never a silent empty expansion - when MIR needs such a function for an instance HIR did not
lower. The HIR-level expansion code written here (per instance, then per field, with
`FieldStep::Instance` and the concrete field list read from the instance's layer) can be reused
as-is inside that per-instance body.

The alternative - expanding in MIR - fails for a different reason: MIR has no `NodeId`s on HIR
nodes, so the per-(instance, field) types the checker recorded cannot be looked up from there,
and a derived node (`let x = v.(f); x + 1`) would keep the placeholder type.

## 9. Route A landed, with one body per definition (2026-11-13, rev 9)

The blocker of §8 was real and the shape it named - one `HirFn` per instantiation - is not
what landed. MIR lowers a function's body once per instantiation, so the body needs to contain
**only** that instantiation's expansion; a per-instance `HirFn` is one way to get that, but a tag
is enough: HIR expands the loop once per (instantiation, field) and wraps each instantiation in
`Stmt::InstanceExpansion { instance, body }`, and MIR keeps the block whose tag matches the body
it is lowering and skips the rest. The function body stays one per definition - no `HirFn`
change, no per-instance clone, no duplicated closures - and a deferred expansion that reaches a
body with no instantiation is an internal E9002 rather than a silent empty expansion.

Why this works where the first attempt failed: the first attempt lowered **all** instances into
the one body (`left right only` twice); the tag makes the selection happen where the instance is
known (`FnBuilder`, which now carries its index in `Inst`), not where the body is built.

The checker half is as measured in §7, with two additions: a nested loop is checked only for
the instantiation of the loop enclosing it (both domains are parameters of the same invocation),
and the enclosing `refinements`, `reducers`, `parallel_scopes` and `sync_ok` are restored.

**A closure that captures the handle now works.** It is lowered inside the expansion, so its body
sees the field context and `f.name`/`f.index`/`f.has_attr` are constants there, and the
projection is the named access. Measured: `for field f of T.Fields { let g = () => f.name; }`
prints `id`, `name`. Rev 8's L8 (an internal E9002) is retracted, and a fixture pins it
(`tests/structural/for_field_parameter_closure_handle.tn`). Closures are lifted once per
(instantiation, field); that is more lifted bodies than a concrete domain produces, which is
acceptable for a structural loop with a handful of fields and instances.

