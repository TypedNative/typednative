# I2 - item-level `when` and `for type`: implementation design (note)

> **Status:** implementation design note, 2026-11-13, revision 4 - **both forms are
> implemented**, including the type-derived domain (L9 closed, Phase 55 rev 17).
> Not normative: the Specification is
> [`phase-55-structural-reflection.md`](../plans/phase-55-structural-reflection.md) (revision 17,
> §2.2 and the §4 rows) and it wins over this note.
>
> **Scope:** I2 only (§2.2 items 1-8), plus the L9 projection that §4 blocked. I1 is implemented; I3 and I4 are not started.

## 1. What must be implemented

§2.2 gives two item-position forms:

```
when (PREDICATE) { ITEMS } else when (PREDICATE) { ITEMS } else { ITEMS }   // final else mandatory (E4202)
for type NAME of DOMAIN { ITEMS }                                          // DOMAIN = [A, B, ...] or T.Fields / .Interfaces / .GenericArguments / .Elements
```

and five rules that constrain the implementation:

- item 2: a contributed declaration is an **ordinary declaration of the enclosing module** -
  resolved, checked, exported and imported like a written one;
- item 3: the predicate/domain is decided **from declarations no item-level block contributes**
  (a dependency the other way is E4210), and must not name an item set;
- item 4: the **unselected arms are parsed but not resolved or checked**, and produce no
  diagnostic other than a syntax error;
- item 5: no nested block, no `import`, no `build input`, no `meta function` (E5507);
- item 6: collisions are the ordinary E0203.

The informative example (§7) is:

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

## 2. What the tree does today (measured 2026-11-13, `827dfcaa`)

- `when (usize.Size == 8) { function ... } else { function ... }` at item position:
  **E4314** at the `when` ("a top-level executable statement is not allowed"), because
  `Parser::at_top_level_statement` (`crates/parser/src/item.rs:117`) classifies `when` by
  `at_when_statement` and the item loop reports E4314 before `parse_item` runs.
- `for type T of [i32, i64] { ... }` at item position: **E0002** ("expected `;` after expression
  statement") - the `for` is parsed as a statement, its domain as an expression.
- The statement forms inside a body work: `when` statements are decided by the checker, and
  `for type` statements are expanded at monomorphization (I1 and Phase 35).

## 3. Blocker A: the predicate and the domain need type facts that exist only after `resolve`

The pipeline is (single module, `crates/driver/src/pipeline.rs:669-694`; multi-module
`:611-694`):

```
parse -> expand_generators (AST only) -> resolve (DefIds) -> ty::check_configured (:788) -> ...
```

`ty::check_configured` builds the `Checker` (`crates/ty/src/check/mod.rs:545`), whose
`check_items` (`:2706`) runs `collect_item_types` (`:1670`) and then checks bodies. So the
`TypeTables` a structural predicate reads (`T.Copyable`, `T.Size`, `.Fields`, \u2026) exist only
inside the checker, i.e. **after** `resolve` has already walked the items and assigned every
DefId (`crates/resolve/src/lower.rs:640`).

Three rules collide here:

- item 4 forbids resolving the unselected arms, so the **selection must be known before
  `resolve`** walks the items;
- item 2 makes a contributed declaration an ordinary one, so the selected items must be in the
  crate that `resolve` sees (they need DefIds, exports and a place in the module graph);
- item 3 lets the predicate read written declarations, whose properties (`.Copyable`, `.Size`)
  are exactly what the checker computes after `resolve`.

Measured consequence: there is no stage today that has both a resolved name space and the type
facts. `when` statements avoid this only because they live in a body, where the checker is
already running.

**Shape A (recommended).** Two-phase resolution:

```
parse -> expand_generators -> resolve (silent, discarded) -> collect type facts of the written items
      -> decide the blocks -> splice the contributed items -> resolve (final) -> check
```

The first resolve exists only to give the predicate evaluator names and types; its diagnostics
are discarded and re-emitted by the final resolve (the same input produces them once). Programs
without item-level blocks are untouched (the expansion is a no-op), so no DefId snapshot moves.

The pieces: a `ty` entry that builds a `Checker`, runs `collect_item_types` on the written items
and evaluates the predicates/domains with the checker's own evaluator (`eval_predicate`,
`type_field_infos`); the parser/AST items; a splice step; and the pipeline call in both paths
(the multi-module one re-runs `resolve_modules_in_configured`, which also re-runs the module
graph).

## 4. Blocker B: `for type` replicates declarations, and the element has no faithful source spelling

`for type NAME of DOMAIN { ITEMS }` contributes a **copy** of `ITEMS` per element, with `NAME`
replaced by the element (§2.2 item 2, Design SR-D4 item 2). The element is:

- an **AST type** for the bracketed list `[A, B]` - spliceable directly;
- a **`TyId`** for `.Fields` (a `FieldInfo.ty`, `crates/ty/src/meta.rs` `type_field_infos`),
  `.Interfaces` (an interface type), `.GenericArguments` and `.Elements` - with no AST form.

A copy also needs fresh `NodeId`s (a `NodeId` names exactly one node, the invariant `expand_generators`
already protects by *moving* its body instead of cloning it, CR-resolve-09 - here cloning is the
point, so the copies must be re-parsed or re-numbered).

The obvious bridge is the type's textual name. Measured (`F.type_name()` over a struct's
fields):

```
i32 | string | Box<i32> | [i32; 3]
function(i32) -> i32 | i32? | [i32] | Color | usize
```

`type_name` (`crates/ty/src/meta.rs:1730`) is a **display**, not a printer: a `Slice<i32>` field
came out as `[i32]`, which is not the same type (and does not parse back as one). So
"spell the element, re-parse it, splice it" is not faithful for every type, and a real
`TyId -> ast::TypeRef` projection does not exist (the checker keeps no source form for a type it
derived from a field declaration or an instantiation).

Three ways out, with their costs:

| Shape | What it does | Cost / risk |
|---|---|---|
| **B1** | Splice the element as an AST type: direct for the list domain; for the type-derived domains, add a faithful `TyId -> ast::TypeRef` projection (nominal types, builtins, generics, `?`, slices, arrays, function pointers, pointers) and re-parse nothing | a new projection in `ty`/`ast` that must agree with the parser; `Distinct`/aliases need care (the projection names the type, not the alias it was written with) |
| **B2** | Keep the block in the AST and give the checker a per-element **item instantiation** (the mechanism generic instances already use: one `DefId`, a substitution per element) | the resolver would have to resolve the block's items once and the checker/HIR would need per-instance item bodies and per-instance conformance entries; the largest change, and it changes how `implements` blocks are identified |
| **B3** | Restrict v1: `for type` over the **bracketed list only** (a spec change of §2.2 item 1), and/or the predicate to operands the resolver can decide | smallest, but it removes the `.Fields`-style domains the Design's SR-D4 exists for; needs the owner's spec change |

B1 is compatible with shape A of §3 and is the only one that keeps the spec as written.

## 5. Recommendation and open questions

Recommended: **A + B1** - two-phase resolution with the predicate evaluator reused from the
checker, and an AST splice whose element comes from a new `TyId -> ast::TypeRef` projection for
the type-derived domains. The pieces are separable, so the increment can land in this order:
(1) parser/AST/pretty for the two forms; (2) the expansion for `when` and the list domain, with
A's pipeline; (3) the projection and the type-derived domains; (4) E5507/E4210/E0203 coverage and
the conformance fixtures.

Open questions for the owner:

1. Accept the two-phase pipeline of §3 (a silent first resolve whose diagnostics are
   re-emitted by the final one), or restrict I2 so that one resolve suffices?
2. For `for type` over a type-derived domain, accept B1's projection (the element is spliced as
   the *type it denotes*, so an alias or a `distinct` name in the source is not preserved), or
   take B2/B3?
3. Does the first resolve count as observable? It runs the resolver twice on the same written
   items; the note assumes that has no user-visible effect (no diagnostic, no cache key, no
   DefId of the delivered program).

Until 1 and 2 are answered, I2 stays **not started**, and the current behaviour (E4314 / E0002
at item position) is what the Specification's "Nothing is implemented" evidence row still
records.

## 6. Step 1 (syntax) was written, measured, and reverted (2026-11-13)

The parser/AST/printer half of the plan was implemented and compiled:

- `ast::Item::ItemWhen(ItemWhenDecl)` and `Item::ItemForType(ItemForTypeDecl)` (arms of items,
  optional final `else`, the domain as `(Vec<TypeRef>, ForDomain)`), `Item::span`, and
  `ast::visit::walk_item` recursing into the nested items;
- `Parser::at_item_level_block` (a `when` at item position is always the block; `for type` is
  recognized through the contextual `type` identifier plus a name, exactly as the statement form
  is), `parse_item_when`, `parse_item_for_type`, `parse_item_block`, and the domain parser
  factored out of the statement form (`parse_for_type_domain`); `at_top_level_statement` returns
  false for the two forms so the item loop no longer reports E4314;
- `pretty`: `print_item_block`, `print_for_domain` (shared with `StmtKind::ForType`), the two
  item arms and `item_span`; `resolve` and `ty` gained the "expanded before resolution" arms
  that keep their matches exhaustive.

It builds, and it **cannot land alone**. Measured:

1. **Accepting the syntax without the expansion loses the declarations.** `resolve::define_item`
   (`crates/resolve/src/lower.rs:582`) has no arm for a block, so a `when` would be skipped and
   its `function helper` would not exist: the program compiles with the wrong diagnostic (E0201
   at the use) instead of the current E4314. Parser acceptance and expansion have to be one
   change set.
2. **`for type` needs N copies with distinct `NodeId`s.** A `NodeId` names exactly one node -
   the invariant `expand_generators` protects by *moving* the generated body instead of cloning
   it (CR-resolve-09). The block's items already own their ids; the first copy could keep them
   and the other N-1 need either a deep renumbering pass over every node kind or a re-parse of
   the item's source span with a starting node counter. Neither exists.
3. **The predicate evaluation has no public seam.** `Checker::eval_predicate`
   (`crates/ty/src/check/mod.rs:9961`) is private and needs a built `Checker`;
   `collect_item_types` (`:1670`) is private; `check_configured` (`:545`) builds the checker
   inline in a ~130-field literal. A "collect types only" entry point (or a shared constructor)
   is a prerequisite for both shape A and the `when`-only subset.

A `when`-only landing is separable in principle, but it still needs (3) plus shape A's pipeline,
and it would be a partial I2 that the Specification must say is partial. The whole step is
recorded here rather than committed so the tree keeps the specified behaviour (E4314/E0002) until
the increment can land whole.

## 7. As built: the `when` form (rev 2, Phase 55 rev 10)

The `when` half of §5's plan landed. The shape differs from §3 only in where the two resolutions
sit, and it is worth recording because `for type` will reuse it.

**Pipeline** (`crates/driver/src/pipeline.rs`): when a crate has an item-level block, the first
resolution is a **probe** whose diagnostics are discarded - it cannot see the declarations the
blocks contribute, so it necessarily reports the contributed names as unknown. The probe's
`defs`/`res` are handed to `ty::expand_item_blocks`, the selected arms are spliced into the crate,
and the **second** resolution is the one the program sees. A crate with no block takes exactly
the old path (the probe does not run). The multi-module path probes a clone of the module crates
and expands the originals, so the one real resolution is also the only one that rewrites them.

**Facts and selection** (`crates/ty/src/check/mod.rs`): `check_configured`'s ~130-field checker
literal became `Checker::new` (the same values, now shared), so the expansion can build a checker
and run the prelude - `build_tables`, `collect_alignments`, the class layouts and the conformance
passes - without checking a body. Its diagnostics are cleared (the second resolution reports them
again), and the expansion returns only its own. Predicate operands are typed with the checker's
own `record_predicate_types`, and the arm is chosen with `eval_predicate`; `None` (undecidable)
is **E4210**, never a silent fall through to `else`, because that is exactly the "depends on a
contributed declaration" case §2.2 item 3 names. `E5507` covers the item-5 restrictions, and the
spliced items keep their parser-assigned `NodeId`s (the block is removed, so nothing is aliased -
which is why `when` needs neither the projection of §4 nor a renumbering pass).

**`for type` still needs §4.** The elements of a type-derived domain are `TyId`s and
`type_name` is a display (`Slice<i32>` prints as `[i32]`), so the projection is a prerequisite;
and a replication of N > 1 copies needs N distinct `NodeId`s, which the block's own ids cannot
provide. Both are L9 in the Specification.

## 8. As built: the `for type` form (rev 3, Phase 55 rev 11)

The bracketed list landed without the projection of §4, because its elements are already AST
`TypeRef`s: the loop is a **syntactic repetition**, so it runs before resolution and needs no type
facts at all.

**Two passes, not one.** `when` and `for type` are separate expansions with different needs.
`ty::expand_item_for_types` is a free function over the crate and a `&mut u32` counter; it takes no
`DefTable` and no `Resolution`, so a crate that uses only `for type` never runs the probe (and
keeps one resolution). `ty::expand_item_blocks` keeps the `when` path, with the probe and the
checker prelude of §7. A block may not contain the other form (item 5, **E5507**), so the two
passes never have to interleave; `for type` runs first and each pass reports the nesting.

**The renumbering** (`crates/ast/src/rewrite.rs`, `ast::expand_body`): a copy is a complete subtree,
so every node of it takes a fresh id from the compilation-wide counter. The counter is the parser's
`next_node`, captured when the synthetic prelude extension is injected and threaded across modules
by discovery (`discover_next_node`), so ids stay unique in the merged crate as well as per module.
Renumbering the *first* copy too is deliberate: it means the expansion never has to reason about
"the block is removed, so its ids are free", and any later AST consumer sees one uniform rule.
The pass covers every node-bearing field of `Item`/`StmtKind`/`ExprKind`/`PatKind`/`TypeRef`/
`ConstExpr`/`PredicateExpr` and the structs around them. A missed field would alias the ids of two
copies, which is why it is written as one exhaustive `match` rather than a selective walk.

**The replacement** is lexical over the block's items. `T` is replaced where it names a type: a
`TypeRef` path (so an annotation, a field, a parameter, a return type, a type argument, a predicate
operand), a struct literal's `path`, a struct pattern's `path`, and an `ExprKind::Path` - which is
how a constructor call (`T(0)`), a variant path (`T.V`) and a type receiver are spelled. Everything
else keeps its text. A declaration that binds `T` - a generic parameter, or a nested `for type`
(which is legal inside a function body of the block) - shadows the loop within its own subtree,
which is the lexical rule the Specification's "replaced by the element" implies. Measured while
building it: a local *value* named `T` also shadows the type in expression position, so the
replacement of `ExprKind::Path` is a name rule, not a type rule; the note records it because the
Specification does not.

**What is not implemented** is exactly §4: a type-derived domain. The parser accepts only `[`
after `of` at item position (`Parser::at_item_for_type`), so `for type T of P.Fields { … }` is
still read as the executable statement it is today and keeps **E4314**. That is L9, and closing it
is the projection plus re-parsing-free substitution - the renumbering half is already here.

## 9. As built: the type-derived domain (rev 4, Phase 55 rev 17 - L9 closes)

The projection of §4 is written: `ty::item_type_ref` maps a checked type back to the `TypeRef` the
body needs, and the expansion runs **after the probe resolution** instead of before it.

**One new pass, after resolution.** `ty::expand_item_type_domains` builds the same checker prelude
`expand_item_blocks` uses (`expansion_checker`, shared by the two), lowers the domain `TypeRef`,
collects the element `TyId`s - `type_fields_of` for `.Fields`, `type_interfaces_of` for
`.Interfaces`, `type_generic_args_of` for `.GenericArguments`, and a `TyKind::Tuple`'s elements for
`.Elements` - projects each element and calls `ast::expand_body` once per element, exactly as the
list pass does. The 256-element budget is **E3505**. Because the domain is a type, the resolver now
resolves the head of an item-level `for type` (`Item::ForType` resolved nothing before, since the
list expansion removed it first), and the pipeline runs the probe whenever a derived block is
present (`has_derived_item_for_type`), not only for `when`.

**What the projection covers.** A primitive, `char`, `bool`, `string`, `()`, a struct/class/enum/
interface/distinct with its type arguments, a tuple, a slice (`[T]`), an optional and
`Ptr`/`NonNull`/`Pinned`/`RawColumn`. A const-generic argument, a bare type parameter, an inference
variable, a function or closure type and a symbolic array length have **no faithful source form**
(`type_name` is a display: `Slice<i32>` prints `[i32]`, which is not a type), so they are **E3501**
at the loop with a note, and the repetition is not attempted. The generated nodes carry a
placeholder id and the loop's span; the renumbering of §8 replaces the id, and the span is what a
diagnostic about the substituted element points at.

**Measured along the way.** The domain of an item-level `for type` was never resolved (the list pass
runs first and removes the item), so the first attempt lowered it to `TyKind::Error` and expanded
zero copies silently; resolving the head fixed it, and the `Error`/`Unknown`/`Infer` case now
reports **E3501** instead of producing nothing.


