# I3 - item sets and `for item`: implementation design (note)

> **Status:** implementation design note, 2026-11-14, revision 3 - **I3 is implemented**: the
> item set, its member list and `NAME.count` (rev 2) and the `for item` loop with its handle (rev 3).
> Not normative: the Specification is
> [`phase-55-structural-reflection.md`](../plans/phase-55-structural-reflection.md) (revision 14,
> §2.3 and the §4 rows) and it wins over this note.
>
> **Scope:** I3 only (§2.3 items 1-8). I1, I2 and I3 are implemented; I4 landed in Phase 55 rev 15
> (the `build generator` retirement, note `phase55-i3-item-sets.md` is not about it).

## 1. What §2.3 asks

An item set is `build input NAME = items_with_attribute(@attr);`. Its normative content, in the
parts this increment can land separately:

1. it is **not a value**; `NAME.count` and `for item c of NAME` are its uses, anything else is
   **E5506** with a note naming `.count` (item 1);
2. its members are the declarations carrying `@attr` in the declaring module, plus `internal`/
   `export` ones from another module of the same package (item 2);
3. `NAME.count` is a `usize` compile-time constant, valid wherever a const is (item 3);
4. the loop visits the members, binds a handle, and the handle is not a value (items 4-5);
5. a use the member's kind does not allow is **E5505** (item 6);
6. two counters share the §2.1 budget, and an empty set is zero iterations (item 7);
7. the set is local to its module and cannot be exported or imported (item 8).

## 2. As built (rev 12): the set and `.count`

**The set is not a value.** `Checker::check_path` reports **E5506** for a path that resolves to
`DefKind::BuildInput`, with the note naming `.count`; `check_field` intercepts `NAME.count` before
the base is typed (a set has no type) and reports E5506 for any other member.

**One member list, computed once** (rev 13). `Checker::build_tables` calls
`collect_item_set_members` before any initializer is folded, so `const N: usize =
items.count;` works even when the set is declared after it. The list is
`TypeTables::item_members` (`set -> Vec<ItemMember>`), built with §2.3 item 2's rule
(the declaring module, plus `internal`/`export` declarations of another module of the
same package) and item 4's order (module path, then source order); `ItemMember`
carries the member's `DefId`, name and kind (function / type / other). Two details of
the *as built* rule: visibility is read from `Resolution::exported`/`internal`, because
the flat crate the checker sees has its wrappers stripped (`flatten_exports`), and the
module path from `Resolution::def_qualified` (empty in the single-file path, where the
whole set is one module and the order reduces to source order). `item_set_counts` is
the list's length, the single value for every position that reads it:

| Position | Reader |
|---|---|
| a runtime expression (`print(items.count)`) | `check_field` types it `usize`; HIR `lower_field` folds it to `Expr::Const`, as `T.Size` folds |
| a `const` initializer | `eval_const_expr`'s `Field` arm |
| an array length / const-generic argument | `lower_const_meta`, by the `count` member of `ConstExpr::meta` |
| resolution of that `ConstExpr` | `resolve_const_expr` resolves the operand in the **value** namespace (a type path would be E0202) |

The rule is the previous one for *which declarations can carry the attribute* (every item kind
with an `attributes` list), now applied to a member list rather than a count. **L10 is closed**
(rev 13): `tests/modules/item_set_members/` pins that a private declaration of another module is
not a member.

## 2a. As built (rev 14): the loop and the handle

**One body copy per member, as `for field` does.** `StmtKind::ForItem` carries the handle's node, the
domain as a path expression (`of`) and the body. Resolution binds the handle (`define_binding`,
`DefKind::Local`), records it in `Resolution::item_handles` and skips nothing else: the domain is
resolved as an ordinary expression, because the set is a value binding in the name table (section 3),
and the checker reads `res.def_of(of.id)` instead of typing it (a path to a set would be E5506).

`check_for_item_stmt` reads `TypeTables::item_members[set]`, enforces the budget (**E3505**, > 256)
and the jump rejection (**E3504**), then checks the body once per member inside `ItemContext
{ handle, member }`. Each iteration opens the same per-iteration type layer `for field` uses
(`TypeMap::begin_field` + `FieldStep::Field { loop_node, index }`), so `c.Type` and every node derived
from it are retained per member and HIR - which pushes the same path - reads them. The loop node is
part of the key, so two sequential loops, and a `for item` nested in a `for field` in either
direction, stay distinct.

**The handle members** are intercepted in `check_field` before the base is typed: `name` is `string`,
`IsFunction`/`IsType` are `bool`, `Type` is a type (as a value it is E3512, as for `f.Type`), and
anything else is **E5504**. `c.Type` in a type position is `resolve_type`'s `item_type_refs` (the same
shape as `f.Type`), lowered by `lower_path_type`; as a type receiver (`c.Type.Size`) it goes through
`type_receiver_ty`. A non-type member there is **E5505**. HIR folds `c.name`/`c.IsFunction`/`c.IsType`
to constants and reads `c.Type` from the retained layer.

**Calling the member.** When the member is a function, `c` denotes it (item 5): `check_path` returns
the member's `Func` type, and `check_call` intercepts a path callee that names a handle - a member
that is not a function is **E5505**; a generic member goes through `check_generic_call` (which records
`call_substs` under the callee's node, exactly where HIR reads them). HIR's call lowering takes the
callee's definition from the `ItemContext` (not from `res.def_of`, which names the handle), so `c()`
lowers as a direct call to the member.

**Per-member `when`.** `when (c.IsFunction)`/`when (c.IsType)` are predicate operands over the
handle, so `resolve_predicate` records them in `Resolution::item_property_refs` (not as types) and the
checker's `eval_predicate` answers them from the `ItemContext`. `check_stmt`'s `when` arm then checks
only the selected arm (item 6's "the unselected arm is not checked for that member"), and HIR lowers
only that arm when every predicate is a literal; a predicate that is not decided there (a
comparison the checker could not decide) keeps the ordinary all-arms path, which is what MIR selects
from anyway. A `when` that reads no handle is untouched.

## 2b. As built (rev 16): locality

**The set is local to its module** (item 8), with **E5509** at the two sites that could otherwise
publish it. In `Resolver::define_item`, the `export` and `internal` arms inspect the direct inner
item: `export build input` and `internal build input` push E5509 at the declaration, before the
inner item is defined (the declaration is still defined, so a rejected program keeps a coherent
symbol table). In `Resolver::resolve_imports`, a binding whose target def is
`DefKind::BuildInput` pushes E5509 at the import and is then bound normally, so the use resolves
and the import is the only diagnostic there. The two sites do not overlap on one declaration: a
program that publishes and imports a set reports one diagnostic per site (C31).

## 3. Recorded limitations

- **L10** closed in rev 13 (the member list above).
- **L11** (Specification): `NAME.count` is not spellable directly as a predicate operand; the
  predicate grammar resolves an operand through the type namespace, so `const C = NAME.count;
  when (C == 2)` is the accepted form.
- **L12** (Specification): a function member used as a *value* (`let f = c;`) is subject to the
  function-item rule - **E4924** for an internal function - so only an
  `extern(C)`/`extern(native)`/`extern(public)` member materializes. `c(args)` is unaffected.
- The declaration is still a value definition in the resolver's value namespace (so a duplicate
  `build input` name is E0203 with `let`/`const`), which is what `for item` will look up.
