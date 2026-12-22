# Phase 55 I1 — `for field` and `e.(f)`: checking and lowering design (note)

> **Status:** implementation design note, 2026-11-12, revision 3 — **closed: D1 is A1, and I1 is
> implemented** (§10 records what was built).
> Not normative: the Specification is
> [`phase-55-structural-reflection.md`](../plans/phase-55-structural-reflection.md) (revision 6)
> and it wins over this note. This note chooses internal strategy, records the alternatives,
> and carries the deep analysis of D1 (A1 vs A2). D3b is settled: **E0301** at the argument.
>
> **Scope:** increment **I1** only — the structural loop `for field f of T.Fields { … }` and the
> projection `e.(f)` — for a **concrete** domain (struct, class, `Box<i32>`). A bare type
> parameter is out of scope (P55-11) and is **E3504** per rev 4. I2–I4 and the amendments to
> Phases 01/35 that I1 needs are listed in §9, not designed here.

> **Revision:** 1 · **Spec:** Phase 55 rev 4 · **Design:** [`structural-reflection-design.md`](structural-reflection-design.md) (SR-D2)

---

## 1. Why this note exists

The Specification is complete for I1, but it constrains the strategy in three places that
rule out the obvious implementation (expand the loop into copies of its body **before** the
type check, the way `build generator` expands). Those three constraints are the reason this
note exists; everything else here follows from them.

| # | Rule | Why a pre-check AST unroll cannot satisfy it |
|---|---|---|
| C1 | §2.1 item 5: `other.(f)` with `other: Q` is **E5503** (resolution/checking) | the base's type is a checker fact; after unrolling there is no projection left to test, and the ordinary unknown-field diagnostic (**E0206**) is what the compiler would report instead |
| C2 | §2.1 item 7: a diagnostic produced while checking one iteration MUST identify the field; the body is checked once **per field** | one AST node has one `NodeId`, and the type map is keyed by `NodeId`; a homogeneous body has one type per node, but a heterogeneous struct gives `v.(f)` a different type per field |
| C3 | §2.1 item 6: the projection has exactly the named access's rules — copy vs move, partial moves, `read`/`write`, initialization, drop | it must become a field access **inside** the type system, not before it, or every one of those rules would have to be re-implemented |

Rev 4 adds two settled points that the design must respect: `break`/`continue` are **E3504**
in both structural loops, and the expansion limit is **per loop** (256 fields, **E3505**).

## 2. What is reused

| Mechanism | Where | Use here |
|---|---|---|
| `ty::type_fields_of(cx, tables, instances, ty)` | `crates/ty/src/meta.rs` | field `(name, TyId)` in declaration order; handles `struct` (with instance substitution), `distinct` base, `class` (via `class_layout`, inherited first) and `PackElement` |
| structural-loop model of `for type` | `ty/src/check/stmt.rs` (`check_for_type_stmt`), `hir/src/lower.rs` (per-element expansion with `comptime_subst`) | the loop is checked and lowered once **per element**; the handle is a compile-time entity with no run-time storage |
| type override in HIR | `Lowerer::ty_of` (`hir/src/lower.rs`) | the hook that will resolve a node's type for the current field (D1) |
| side tables keyed by `NodeId` | `method_calls`, `interface_calls`, `ufcs_rewrites`, `is_variant` | the projection and the handle members fit the same pattern |
| `DefId` + `HashSet<DefId>` marker | `Resolution::explicit_read_bindings` precedent | the handle marker (D2) |

Measured size of the type map's surface: §D1.1 — four method names plus one `Index`, and
three readers outside `crates/ty`.

## 3. Decisions

### D1 — per-field type identity (**CLOSED: A1, implemented**)

The question: where does the checker put the type of a node whose type differs per field, and
how does HIR read it back for the iteration it is lowering? For a homogeneous struct one type
per node suffices; for `struct Row { id: i32, name: string }` the projection `r.(f)` is `i32`
in one iteration and `string` in the other, and so is every node derived from it
(`let x = r.(f);`).

#### D1.1 The measured surface (both candidates)

`Checker::types` is a `HashMap<NodeId, TyId>`. Its **entire** method surface in `crates/ty` is:

| Use | Count | Sites |
|---|---|---|
| `self.types.insert(node, ty)` | 69 | throughout `check/` |
| `self.types.get(&node)` | 6 | `check/expr.rs:289`; `check/mod.rs:7690`, `12775`, `12787`, `13286`, `13926` |
| `self.types.values()` | 2 | `unbound_infers` (`check/mod.rs:387`) and the `record_instance_type` sweep (`check/mod.rs:13950`) |
| `self.types.keys()` | 1 | `canonicalize_inferred_types` (`check/mod.rs:13633`) |
| `self.types[&node]` (`Index`) | 1 | `canonicalize_inferred_types` (`check/mod.rs:13635`) |

All six `get` sites read a node checked earlier in the **same** flow (the base of a field or
call, a call's recorded result, an array element, `expr_type`), so "the value of the current
iteration" is the correct answer for every one of them. Outside `ty`, three readers see the
map: `hir::Lowerer::ty_of` (`lower.rs:1568`), `hir::Lowerer::lower_type_ref` (`lower.rs:6952`,
the annotation lookup that a `f.Type` annotation needs per field) and
`driver::pipeline:1539` (`checked.types.values()` for the backend type list).

#### D1.2 A1 — a layered type map (recommended)

Replace the field's type with a small `TypeMap` newtype that has the **same four method
names** and the same `Index` implementation:

```rust
struct TypeMap {
    base: HashMap<NodeId, TyId>,
    layer: Option<HashMap<NodeId, TyId>>,   // the current field iteration
}
impl TypeMap {
    fn insert(&mut self, node: NodeId, ty: TyId) { /* layer when open, else base */ }
    fn get(&self, node: &NodeId) -> Option<&TyId> { /* layer first, then base */ }
    fn values(&self) -> impl Iterator<Item = &TyId> { /* base then layers */ }
    fn keys(&self) -> impl Iterator<Item = &NodeId> { /* base then layers */ }
}
impl Index<&NodeId> for TypeMap { /* layer first, then base */ }
```

Consequences:

- **All 69 insert sites and the 6 get sites compile unchanged**; the wrapper is the only
  change. This is what removes A1's apparent cost.
- `values()` and `keys()` include the open layer **and** the retained per-field layers, so the
  two invariants that sweep the map keep holding: `unbound_infers` (no `Infer` escapes) and
  `record_instance_type` (every concrete type used reaches the layout/glue records).
  Two small signatures change for this and are compile-checked: `collect_unbound_infers`
  (`check/mod.rs:363`) takes `&TypeMap` for the checker-side call, and the public
  `unbound_infers(&CheckResult)` (`mod.rs:354`) must iterate `types` **plus** `field_types`.
  `canonicalize_inferred_types` must canonicalize the retained `field_types` maps explicitly:
  it runs in `finish`, after the layers are closed, so a layer-aware `insert` would write the
  canonical value into the base and leave the retained layer stale.
- `Checker` gains `field_layer` (or the layer lives inside `TypeMap`) and `field_path:
  Vec<usize>`; `check_for_field_stmt` opens a layer per iteration, checks the body, retains the
  layer under the path, and clears it. Nested loops extend the path, so a node inside two loops
  keeps one type per pair (the key is the path, outer→inner).
- `CheckResult` keeps `types: HashMap<NodeId, TyId>` as the **base** plus
  `field_types: HashMap<NodeId, HashMap<Vec<u16>, TyId>>`; the two external readers compile
  unchanged, and `driver`'s backend list keeps seeing the base (field types are already in it:
  each field's type annotation is a checked `TypeRef` node). Adding the layers to that list is
  cheap insurance if the spike shows a gap.
- HIR: `Lowerer` carries the same `field_path`; `ty_of` and `lower_type_ref` consult
  `field_types` for the current path, then `comptime_subst` as today. Two functions, one field.
- E5501/E5503/E5504 and `f.Type` fall out of the checker's ordinary arms, because the
  projection stays semantic during checking; only the HIR expansion turns it into `Expr::Field`.

Failure modes of A1 are **compile errors or a small, enumerable audit list**: the wrapper's
method set, the three sweep sites, `finish`'s canonicalization, and the two HIR lookups. There
is no identifier bookkeeping to get subtly wrong.

Cost: one newtype, two sweep-helper signatures, the `finish` canonicalization of the
retained layers, two HIR functions, and the per-iteration layer.

#### D1.3 A2 — clone the body per field (fallback)

A2 clones the body once per field, renumbers every `NodeId`, and lets the rest of the compiler
see ordinary code. To stay faithful it must run **after** resolution (to know the field list)
and therefore **resolve the expanded crate a second time** (the clones' ids have no resolution
entries).

| Need | Reality today |
|---|---|
| a mutable AST traversal that rewrites ids | **none exists**: `ast::visit` is read-only, and the AST has **34** `id: NodeId` fields plus the nodes that hold them (`Pat`, `TypeRef`, `Expr`, `Stmt`, `Item`) |
| a second full resolution | resolvable, but it rebuilds `Resolution` and the `DefTable`; every `HashMap<NodeId, …>` in `resolve` (`node_def`, `field_def`, `variant_def`, `type_alias_uses`, `ufcs_rewrites`, 6 maps) is recomputed |
| E5503 after cloning | the projection is replaced by `e.field`, so A2 must keep a marker table `NodeId -> (domain, field name)` produced by the expansion and **merged into the second `Resolution`** (which is rebuilt), or the checker reports E0206 instead |
| per-iteration diagnostics | available: the marker table also gives the field name |
| field data at expansion time | from resolution #1 (the only thing resolution #1 is used for) |

A2's advantage is that `crates/ty` does not change at all: the checker and HIR see ordinary
code and every named-access rule applies for free (C3). Its disadvantages are the mutator, the
second resolution, and a **silent** failure mode: a single `NodeId` field missed by the
renumbering visitor means two clones share an id, so one iteration's type overwrites the
other's — a wrong type or a miscompile with no diagnostic. That is the class of risk a
compiler should avoid; A1's equivalent mistake is a compile error.

#### D1.4 Comparison

| Criterion | A1 (layered map) | A2 (clone per field) |
|---|---|---|
| changes in `crates/ty` | newtype + 4 audited sites | none |
| new pass / second resolution | no / no | yes / yes (full) |
| AST id bookkeeping | none | 34 `NodeId` fields + a mutable visitor that does not exist |
| E5503 | natural (projection survives to checking) | needs a marker merged past a rebuilt `Resolution` |
| `f.Type` per field | natural (layer) | natural (clone substitutes) |
| named-access rules (C3) | free (HIR lowers to `Expr::Field`) | free (already a field access) |
| field-specific diagnostics | per-iteration layer + note | per-clone + note |
| failure if a site is missed | compile error / audited list | **silent** shared-id type mix-up |
| nested loops | path key (memory: a map per path) | clone of clone (bodies multiply) |
| performance | one extra map per iteration | full second resolution + clone of every body |
| effort | ~1 newtype, 2 HIR functions, fixtures | mutator, second resolve, markers, fixtures |

**Recommendation: A1**, with A2 kept as the fallback if the spike finds a checker read that
must see a *different* iteration's type. The six reads measured make that unlikely, and the
spike is cheap: one heterogeneous struct (`i32` and `string`), a projection that feeds a
binding, `--emit-hir` plus a run.

Acceptance for the spike:

1. `struct Row { id: i32, name: string }`; a body with `let x = v.(f);` compiles and lowers
   with `x` typed `i32` in one iteration and `string` in the other (`--emit-hir` shows two
   locals with the two types, or two uses coercing differently);
2. the same loop over a homogeneous struct (`P { x: i32, y: i32 }`) still type-checks (C1);
3. `unbound_infers` reports an unannotated `let` that stays open **inside** a field body
   (proving the layer is swept);
4. `--explain-memory`/`record_instance_type` still record a generic instance used only through
   a projection (C13's `size_of<f.Type>()` covers the type path).

If (1) cannot be met without reworking a checker consumer, A2 becomes the design and this
section is revised before implementation.

### D2 — handle representation (proposed, CLOSED)

`for field` binds its name as a `DefKind::Local` whose `DefId` is recorded in
`Resolution::field_handles: HashSet<DefId>` (mirrored into `TypeTables`). Not a new
`DefKind`: an added variant touches dozens of exhaustive matches for one bit of information,
and the marker set has precedent (`explicit_read_bindings`). A use of the handle as a value
is **E5501**; the checker recognises the two allowed positions before checking the base.

### D3 — member mapping (proposed, CLOSED; one sub-question open)

| Spelling | AST today | Handling |
|---|---|---|
| `f.name` | `ExprKind::Field { base: Path(f), name }` | the checker intercepts a `Field` whose base resolves to a handle **before** checking the base; type `string`, value = the current field's name |
| `f.index` | same shape | type `usize`, value = the current field's position |
| `f.has_attr("a")` | `ExprKind::Call { callee: Field { base: f, "has_attr" }, args: [str] }` | same interception at the `Call`; type `bool`, value = whether the field declaration carries the attribute |
| `f.Type` | a two-segment `TypeRefKind::Path` (`f`, `Type`) | the resolver records `Resolution::field_type_refs: HashMap<NodeId, DefId>` (the handle) when the first segment is a handle; type lowering returns the current field's type, so `f.Type.Size`, `size_of<f.Type>()` and a predicate operand all work |
| anything else | | **E5504** at the member |

**D3b (CLOSED, owner 2026-11-12): E0301 at the argument.** `f.has_attr(x)` with anything
other than a string literal is **E0301** at the argument ("expected a string literal"), not
E5504: E5504 is the unknown *member*, and the argument is an ordinary operand-type error whose
value must be known at compile time. The Specification records the row in §4 (revision 5).

### D4 — projection (proposed, CLOSED)

`ExprKind::Projection { base: Box<Expr>, handle: Box<Expr> }`, with `handle` a `Path`
expression. The resolver binds `handle`; when the resolved `DefId` is not in `field_handles`
it reports **E5502** at the operand (the stage §4 names: resolution). The checker types the
projection as the current field's type and reports **E5503** when the base's type — view
(`read`/`write`) erased — is not the domain of the loop that binds the handle. HIR lowers it to
`Expr::Field { base, name: <current field name>, ty: <current field type> }`, so every
named-access rule (C3) applies without a second implementation.

### D5 — field data (proposed, CLOSED)

`(name, TyId)` comes from `type_fields_of`; the position is the index. **Attributes are not in
the type tables today**: add `TypeTables::field_attrs: HashMap<DefId, Vec<Vec<Symbol>>>`,
aligned with `struct_fields`/`class_layout` (one entry per field, in the same order), filled
where those tables are filled (`collect_struct_types` / class layout) from the field's
attributes. `has_attr` reads it.

### D6 — checking, expansion and diagnostics (proposed, CLOSED with a limit)

- `check_for_field_stmt` (concrete domain): **E3501** if the domain is not a struct/class;
  **E3504** if it is a bare type parameter (P55-11); **E3505** if it has more than 256 fields;
  then one iteration per field with the per-field context (D1) and the handle in scope.
- HIR expands over `type_fields_of` in the same order, setting the field path (D1).
- A diagnostic emitted in iteration *i* is annotated with a note naming that field ("in field
  `cache`"), which is §2.1 item 7; the checker records the error range per iteration for this.
- **Limit:** a field-independent error would be reported once per field. Once the field note
  is attached, duplicates are collapsed to the first (code, span, message), so a
  field-independent mistake is reported once with the first field's note. The §8 fixtures
  exercise field-*specific* errors (C7), where exactly one iteration fails. This limit is
  recorded here and proposed to the Specification as L7.

### D7 — budget and control flow (proposed, CLOSED)

`E3505` is the per-loop 256-field limit (rev 4), counted when the domain is concrete;
`break`/`continue` are **E3504** in the body (rev 4), so the checker needs no jump support —
which is what makes the unrolling model sound.

## 4. End-to-end flow

1. **parse** — `for field NAME of TYPE . Fields { … }` with the three-token lookahead of
   §2.1 item 1 (`for`, `field`, NAME, `of`); `.(` is a postfix operator building
   `ExprKind::Projection`.
2. **resolve** — bind the handle (`field_handles`), resolve the domain type, bind the
   projection operand and the `f.Type` paths (`field_type_refs`), **E5502**.
3. **check** — `check_for_field_stmt` (D2–D7), one iteration per field, per-field context (D1),
   **E3501/E3504/E3505**, members and projections (D3, D4), **E5501**.
4. **hir** — one expansion per field with the field path; projection → `Expr::Field`; members
   → `Expr::Const`/type; drop the loop statement.
5. **mir/codegen** — unchanged: the loop no longer exists by then.

## 5. Diagnostics this design produces

| Code | Stage | Site |
|---|---|---|
| E3501 | check | the domain type ref |
| E3504 | check | the loop (bare type parameter domain; `break`/`continue` in the body) |
| E3505 | check | the loop (more than 256 fields) |
| E5501 | check | the handle use |
| E5502 | resolve | the projection operand |
| E5503 | check | the projection base |
| E5504 | check | the member |
| E0301 (proposal, D3b) | check | a non-literal `has_attr` argument |

## 6. Interactions with prior rules (nothing new is granted)

- **Phases 11/12**: the projection *is* the named access, so a `read` view lends nothing more
  (C3); no access rule is re-implemented.
- **Phase 28**: partial-move gating is unchanged, because the projection lowers to a field.
- **Phase 40**: `trusted` and `address_of` see a normal field access.
- **Phase 42**: no new meta query; `for field` is a structural loop of Layer A, not a `build
  input`.
- **Phase 43**: E4314 is untouched (the loop is a statement, not an item).
- **Phase 35**: the loop shares the structural budget (rev 4).

## 7. Risks

1. **D1 is the only real risk.** Mitigation: the spike above; the fallback (A2) is understood.
2. `f.Type` as a *receiver* (`f.Type.Size`) travels through the type-receiver path, not only
   `size_of`; the D1 field path must be visible while lowering a type, and the checker's
   type-receiver arm must resolve the field type before member lookup. Verify by fixture C13.
3. `class_layout` order (inherited fields first, outermost base first): §6's evidence re-ran
   it; confirm in `layout.rs::compute_class_layouts` before relying on it (C11).
4. Duplicate diagnostics (D6 limit) interact with the corpus harness, which compares expected
   diagnostics per line; new fixtures use field-specific errors only.

## 8. Test plan

§8 scenarios: **C1** (sum over `P`), **C2** (`if` skip, as amended), **C3** (enum domain →
E3501), **C4** (`let g = f;` → E5501), **C5** (`other.(f)` → E5503), **C6** (`f.nope` →
E5504), **C7** (heterogeneous `+` names the field), **C8** (partial move → E0012), **C9**
(`read` view store → E1001), **C10** (no fields, zero iterations), **C11** (class inheritance
order), **C12** (two fields told apart), **C13** (`Box<i32>`, `f.Type`), **C14** (`field`
variable stays an ordinary loop). Plus E3504 (bare parameter, `break`, `continue`) and E3505
(257 fields). Fixtures under `tests/structural/`.

## 9. Implementation order and gates

1. parser/AST/visit/pretty (both forms) — `cargo check` + round-trip;
2. resolve (handle, projection, `f.Type`) — E5502 fixtures;
3. checker (members, E5501/E5503/E5504, E3501/E3504/E3505) — fixtures;
4. D1 spike + HIR expansion — C1, C10, C11, C12, C13;
5. spec amendments **A3** (Phase 35: structural loops share the budget) and **A4** (Phase 01:
   `.(` and the two forms) in the same change set, CHANGELOG first;
6. gates: fmt, clippy `-D warnings`, workspace, corpus, manual examples, `check_status`,
   `reverify`, `audit_consolidate`.

Each step is a separate commit; §7 of the Specification is the acceptance example for step 4.

## 10. As built (2026-11-12)

**D1 = A1, and the spike passed on the first try.** The layered map is
`ty::typemap::TypeMap` (base + a **stack** of open layers + the retained per-field maps), with
`insert`/`get`/`values`/`Index` and `begin_field`/`end_field`/`canonicalize_all`. Two points
that the plan above only sketched:

- the layers are a **stack**, not one layer: nested `for field` loops open one layer each, and
  `get` reads the innermost layer that wrote the node, so a body inside two loops keeps both;
- `CheckResult::field_types` is **path-major** (`FieldPath -> node -> TyId`), the shape the
  checker retains, and HIR's `field_ty(node)` tries the enclosing paths from the innermost
  out. A node of the outer body written *before* the inner loop lives in the outer layer, so a
  single exact-path lookup would miss it;
- a `FieldPath` element is `(loop statement node, field index)`, not the index alone. Two
  *sequential* loops in one function otherwise both key `[0]`, `[1]`, ..., the second loop's
  retained layer overwrites the first's, and the first loop's body lowers against the second's
  types (measured: a `Row` loop followed by a `Derived` loop produced `<error>` at codegen).
  The loop's `NodeId` is stable and both sides read it from the same statement, so the key is
  derivable without a counter. `tests/structural/for_field_two_loops.tn` pins it.

`canonicalize_inferred_types` canonicalizes base, open layers and retained layers together
(`TypeMap::canonicalize_all`), and `unbound_infers` walks both maps, so the two sweeps keep
their invariants. All 69 `insert` sites and the 6 `get` sites compiled unchanged, as measured
in §D1.1; only the two sweep helpers and the `finish` split changed.

**Checker.** `Checker` gains `fields: Vec<FieldContext>` and `field_path: Vec<u16>`.
`check_for_field_stmt` validates the domain (E3501/E3504/E3505), rejects `break`/`continue`
(E3504 through the existing `comptime_body_has_jump`), then checks the body once per field
with a layer open. Each iteration's diagnostics are annotated with `in field <name>` and
collapsed by `(code, span, message)` against the earlier iterations. `check_field` intercepts
a handle's members before checking the base (the handle has no type), `check_call` intercepts
`has_attr`, `check_projection` types `e.(f)` and reports E5503, `check_path` reports E5501,
and `type_receiver_ty` plus `lower_path_type` resolve `f.Type` (the resolver records the path
in `Resolution::field_type_refs`). The place walkers (`place_root_def`,
`is_assignable_place`, `is_write_return_rooted`, `reject_write_of_read_binding`,
`is_place_receiver`) treat a projection as the named access, which is what makes C9 report the
access analysis's **E1001** instead of an E0305 on a non-place.

**Attribute table.** `TypeTables::field_attrs` is keyed by the **field's** `DefId`, not by the
aggregate: a class's inherited fields come from `class_layout` (base first), so a per-aggregate
vector would need a second ordering to stay aligned. `ty::type_field_infos` returns
`FieldInfo { def, name, ty, attrs }` and `type_fields_of` is its projection, so the loop, the
projection and `for type` cannot disagree about the field list.

**Parser.** As specified in §4, plus one pre-existing defect the increment needed: a `.`
inside a type-argument list belonged to the enclosing type receiver, so `size_of<f.Type>()`
parsed as `(size_of<f>).Type()`. `parse_optional_type_args_const` now parses its arguments
with the qualified-path rule restored (the `Type.Size` const-argument reading already had a
branch for both shapes).

**Two shapes the Specification does not name.** A bare `f.has_attr` (the member outside its
called form) is **E5504**, the unknown member of a handle; `f.Type` used as a value is
**E3512**, the existing "a type cannot be used as a value". Neither adds a code; both are
recorded in the CHANGELOG and in Phase 55 rev 6.

**Recorded, not fixed (L7).** A diagnostic produced *after* the body is unrolled - in MIR,
such as E1001, a partial move or E5408 - is reported once per iteration, because the collapse
of §2.1 item 7 lives in the checker. The verdict is unchanged.

## 11. The unrolled body is a scope per iteration (measured 2026-11-13, rev 8)

The loop is unrolled, and §2.1 item 9 makes the unrolled program the definition: each of its
bodies is a block, so a local declared in the body is created, and dropped, once per iteration.
Two defects showed that the implementation did not do this.

**MIR-unrolled loops crashed with two iterations.** `for type F of T.Fields { let y: i32 = 1;
print(y); }` over a two-field struct reported `E9001: local %0 is used after its scope ends`, and
`Handler::emit` turned that unlabelled internal diagnostic into `E9000` (exit 101). Every
expansion was lowered into the same MIR block, so the second expansion's `Copy(y)` came after the
first's `ScopeEnd(y)`, which `check_scope_ends` forbids *within a block* (a real loop body's
iterations are different blocks, which is why no `for`/`while` test ever hit it). `for field` over
a type parameter (route C's `Stmt::ForFieldParam`) had the same shape. `FnBuilder::begin_expansion`
now ends the previous expansion's block with a `Goto` and starts the next expansion in a fresh
block; a previous expansion that ended with `return`/`break` leaves its block terminated and the
next expansion still gets a block. The drops follow: `.1.2`.

**The HIR-unrolled concrete `for field` dropped at the end of the function.** The expansion
appended every iteration's statements to one list, so one MIR scope held two `let`s of the same
local: measured `..` then `21` (both drops after the body, one duplicated), where the correct
output is `left.1right.2`. The new `HirStmt::Block` wraps one iteration; MIR lowers it with
`lower_stmts`, which opens and closes a scope. This is why `begin_expansion` is not needed for the
concrete path: HIR gives the boundary before MIR sees it.

**Closures (fixed in rev 9).** When this section was written, a closure that captures the handle
over a type parameter was an internal `E9002` (rev 8's L8): the body was lowered once, outside the
expansion, so the deferred member found no field. Route A expands per (instantiation, field) and
lowers the closure inside that expansion, so `f.name` is a constant in its body; measured `id`,
`name`, pinned by `for_field_parameter_closure_handle.tn`. L8 is retracted in
`phase-55-structural-reflection.md` rev 9; see §9 of `phase55-p55-11-deferred-domain.md`.

