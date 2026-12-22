# Crate review — `ast`

## 1. Scope and metrics

| File | Lines | Role |
|---|---:|---|
| `crates/ast/src/lib.rs` | 13 | Module root, `pub use node::*` / `visit::int_literal_value`, module docs. No tests. |
| `crates/ast/src/node.rs` | 1176 | The data model: `NodeId`, `Access`, `StorageIntent`, `Item` (16 variants) and every declaration record, `TypeRef`/`TypeRefKind`/`TypeSegment`/`ConstExpr`, `Stmt`/`StmtKind` (18 variants), `Expr`/`ExprKind` (25 variants), `Pat`/`PatKind` (9), `MatchArm`, `Attribute`/`AttributeArg`/`ConstValue`, `BinOp`/`UnOp`/`Literal` |
| `crates/ast/src/visit.rs` | 90 | Helper impls: `Crate::flatten_exports`, `Item::unexport`, `Item::visibility`, `PredicateExpr::span`, `LifecycleState::as_str`, `int_literal_value`. **No traversal/visitor.** |
| **Total** | **1279** | |

`docs/PROJECT_STRUCTURE.md` (Frontend table) lists exactly these three modules and the
responsibility "AST mirroring surface syntax (`NodeId` + `Span` per node)". The file list is
accurate. Two claims in the docs overstate what is here:

- The `visit.rs` name implies traversal support that does not exist (see §4, finding 1) —
  this is the only place where the table's module list is misleading rather than merely
  terse.
- `docs/IMPLEMENTATION_PLAN.md` §1.3 lists `ast/` as "nodes + visitors"; same issue.

## 2. Responsibility and API surface

Pure data + a handful of derived accessors. The crate depends only on
`span::Span` and `symbol::Symbol` (`node.rs:3-4`) — no `diag`, no `lexer`, no `parser`, so
the layering rule (frontend only, no cycles) is respected.

Produces the whole frontend data model. Consumed by `parser` (constructor), `pretty`
(printer), and downstream `resolve`/`ty`/`hir`/`ffi-gen` (readers).

Public entry points:

- Types: `Crate`, `Item`, `TypeRef`, `Stmt`, `Expr`, `Pat`, `Block`, `Param`, `FieldDecl`,
  `VariantDecl`, `MethodDecl`, `FnDecl`, `StructDecl`, `EnumDecl`, `ClassDecl`,
  `InterfaceDecl`, `ExtendBlock`, `ImplementsDecl`, `OverloadDecl`, `DistinctDecl`,
  `ConstDecl`, `GlobalDecl`, `ImportDecl`, `CImportDecl`, `ExportDecl`, `InternalDecl`,
  `TypePredicateDecl`, `BuildInputDecl`, `BuildGeneratorDecl`, `MatchArm`, `Attribute`,
  `GenericParam`, `ConstExpr`, `TemplatePart`, `FieldInit`, `ElseResidual`, `ParallelLet`,
  `ParallelOptions`, `ContractClause`, `StatePredicate`.
- Enums: `Access`, `StorageIntent`, `Visibility`, `ExternAbi`, `Item`, `TypeRefKind`,
  `StmtKind`, `ExprKind`, `PatKind`, `ForKind`, `ForDomain`, `Literal`, `BinOp`, `UnOp`,
  `PredicateExpr`, `BuildCapability`, `ConstValue`, `AttributeArg`, `CombineOp`,
  `ReduceCombine`, `SpawnKind`, `RegionRequest`, `ContractKind`, `LifecycleState`,
  `ParallelLet`.
- Functions/methods: `Crate::flatten_exports` (`visit.rs:11`), `Item::unexport`
  (`visit.rs:31`), `Item::visibility` (`visit.rs:40`), `PredicateExpr::span` (`visit.rs:50`),
  `LifecycleState::as_str` (`visit.rs:68`), `int_literal_value` (`visit.rs:80`),
  `CombineOp::{combine, span}` (`node.rs:159/178`), `ReduceCombine::{compound, builtin, bit}`
  (`node.rs:121/135/148`), `Keyword`-free `TokenKind`-free by design.

There is no `NodeId`-addressing arena: every node owns its children by value
(`Box`/`Vec`), which keeps `Clone` cheap-ish and avoids the arena/index discipline the
middle crates use. That is a deliberate, documented trade-off (HIR is where the rewrite
happens) and it is consistent.

## 3. Architecture and design assessment

**Node model.** Every node carries `id: NodeId` + `span: Span` and the parser allocates ids
monotonically from a caller-supplied base (`crates/parser/src/lib.rs:164`), so several files
parse into one crate with globally unique ids (Phase 43). `NodeId(pub u32)` is `Ord`/`Hash`,
usable as a map key (`ty/src/tables.rs:358-360`).

Errors are representable in the two places the parser needs them —
`ExprKind::Error` (`node.rs:1042`) and `TypeRefKind::Error` (`node.rs:748`) — plus a
`sym("<error>")` placeholder name convention. Patterns have no `Error` variant; pattern
recovery degrades to `PatKind::Wild` (`crates/parser/src/pat_ty.rs:795`), which is a sound
choice (a wildcard never binds) but it means a recovered pattern is indistinguishable from a
user's `_` downstream.

**NodeId/Span discipline.** Spans are byte offsets in one file; every constructor site I
read merges child spans into the parent rather than recomputing from tokens, so containment
(phase-01 §6 invariant 1) holds structurally. Two soft spots: `TypeRefKind::Access` wrappers
reuse the inner type's span, dropping the `read`/`write` qualifier from the span
(`crates/parser/src/pat_ty.rs:457-480`, `node.rs:741-744`), and `StmtKind::Let.name` becomes
a placeholder when a pattern is set (`node.rs:809-821`, §4).

**Coverage of the current surface.** The model is complete for everything the parser can
produce today:

- Phase-46 patterns/enums: `PatKind::{None, Enum, Or}` (`node.rs:1149`, `1167`, `1174`),
  `MatchArm::{is_else, guard}` (`node.rs:1129-1143`), `Literal` sub-patterns.
- Phase 30.5/32/36/40/49 attributes: `Attribute`/`AttributeArg`/`ConstValue` with a
  structured (never raw-string) value space (`node.rs:433-456`).
- Phase 54 const generics: `GenericParam::{is_pack, const_ty}` (`node.rs:483-496`),
  `TypeRefKind::Const` + `ConstExpr::meta` for `T.Size`/`T.Align` producers
  (`node.rs:739`, `node.rs:769`).
- Phase 47 structured concurrency: `ParallelOptions`, `ParallelLet`, `CombineOp`,
  `ReduceCombine`, `SpawnKind`, `RegionRequest` (the latter two are *derived* by the checker
  into `ty::TypeTables`, not stored on the node — `ty/src/tables.rs:358-360`).
- Phase 49 FFI: `ExternAbi` on `FnDecl`/`GlobalDecl`/`TypeRefKind::Func` (`node.rs:733`).

**Visitor completeness: the crate has none.** `visit.rs` is 90 lines of scalar helpers. See
§4 finding 1.

## 4. Findings

`[P2] `visit.rs` contains no traversal; ~40 exhaustive node matches are hand-maintained downstream — crates/ast/src/visit.rs:1`

The module named for visitation (`visit.rs:1`, listed as `ast`'s traversal module in
`docs/PROJECT_STRUCTURE.md`) implements only `flatten_exports`/`unexport`/`visibility` and
two scalar helpers. Every consumer therefore walks the tree by hand: `match &stmt.kind` /
`match &expr.kind` appear ~35 times across the workspace — 15 in `crates/ty/src/check.rs`
(lines 30, 47, 186, 197, 2023, 2047, 4006, 4033, 4849, 6127, 6139, 6643, 7325, 9708, 9944),
8 in `crates/hir/src/escape.rs`, 6 in `crates/hir/src/lower.rs`, plus
`crates/resolve/src/lower.rs`, `crates/pretty/src/{stmt,expr}.rs` and
`crates/build/src/buildtn.rs`. Concrete consequence: adding one `ExprKind` variant requires
editing five crates by hand, and a missed arm in a non-exhaustive-by-construction helper
silently drops a subtree (that is how `collect_free_expr` at `hir/src/lower.rs:5660` can
disagree with `lower_expr` at `hir/src/lower.rs:2906` for the same node). Fix: add the
canonical walkers this module is named for — `visit::{walk_expr, walk_stmt, walk_item,
walk_pat, walk_ty}` returning child `&Expr`/`&Stmt`/`&TypeRef`/`&Pat` references — and
convert the leaf-collecting passes (`escape`, `collect_free_expr`, `buildtn`) onto them.
This is an `ENG-2.4` violation (a parallel implementation where a canonical one belongs).

`[P3] Two AST variants are unreachable from the parser but still handled by consumers and the printer — crates/ast/src/node.rs:973`

`ExprKind::TypeApply` (`node.rs:973`) is documented as `name::<T>` explicit type arguments,
but the parser never constructs it: the `::<…>` postfix branch produces `ExprKind::Error`
and reports E3510 (`crates/parser/src/expr.rs:328-345`). Six downstream sites still match it
(`hir/src/lower.rs:3148`, `hir/src/lower.rs:4412`, `hir/src/escape.rs:150`,
`resolve/src/lower.rs:1965`, `resolve/src/loader.rs:1301`, `ty/src/check.rs:6655`), and the
printer emits the removed `::<` surface for it (`crates/pretty/src/expr.rs:42`). Same shape
for `Literal::Unit` (`node.rs:1083`): `()` parses to `ExprKind::Tuple(vec![])`
(`crates/parser/src/expr.rs:475-481`), so the `Unit` variant is dead, yet `ty`/`hir` carry
arms for it (`ty/src/check.rs:7419`, `hir/src/lower.rs:5536`). Fix: either delete both
variants and their handler arms, or make the printer not emit a form the parser rejects.
Leaving them means every future change to the type-argument surface must consider a node
kind nothing produces.

`[P3] `StmtKind::Let` uses a sentinel `Symbol` for the unused destructuring name — crates/ast/src/node.rs:809`

When a destructuring pattern is present the parser stores `name: sym("<tuple>")`
(`crates/parser/src/stmt.rs:339-345`) and the field's doc says "`name` is then unused". A
`Symbol` placeholder for "absent" is exactly the parallel-`bool`+`Option` state `ENG-2.3`
warns about: a consumer that reads `name` without checking `pat` resolves an identifier
called `<tuple>` instead of failing loudly. Fix: make the field `Option<Symbol>` (or, cheaper,
name it `placeholder_name` and add a debug assertion at the two construction sites).

`[P3] No canonical `Item::span()` accessor — crates/ast/src/node.rs:191`

`PredicateExpr` has `span()` (`visit.rs:50`) and `LifecycleState` has `as_str()`, but `Item`
does not, even though `Item` has 16 variants that all carry a span. The parser therefore
keeps a private 18-arm `item_span` (`crates/parser/src/lib.rs:292-313`) that any future
consumer must re-derive. Fix: move that function into `impl Item { pub fn span(&self) -> Span }`
in `visit.rs` and have the parser call it (no behavior change, and it lands next to
`unexport`/`visibility`, which are the same kind of derived view).

`[P3] `MethodDecl` cannot carry attributes, unlike every other declaration — crates/ast/src/node.rs:611`

`StructDecl`, `EnumDecl`, `VariantDecl`, `FieldDecl`, `FnDecl`, `ConstDecl`, `GlobalDecl`,
`DistinctDecl` and `ClassDecl` all have `attributes: Vec<Attribute>`
(`node.rs:408`, `468`, `479`, `427`, `522`, `316`, `332`, `418`, `661`); `MethodDecl`
(`node.rs:611-634`) does not, and the parser cannot attach one: `at_method_start`
(`crates/parser/src/item.rs:629-636`) only recognises `function`/`virtual`/`override`, and
`parse_method` never calls `parse_attributes`, so `class C { @fast_math function m(): void {} }`
fails with E0002 "expected a field name". The gap is currently unreachable (no fixture in
`tests/` puts `@` on a method), which is precisely why it is a trap rather than a bug. Fix:
add the field and a `parse_attributes` call at the head of `parse_method`, or record the
restriction in the phase-32 attribute spec.

## 5. Spec conformance

Phase-01 §3.2's `TypeRefKind`/`Stmt`/`ExprKind`/`PatKind` sketches are all present and
extended in the documented direction (rev 2 additions `Assign`, `Move`; rev 3 `TryElse` +
`ElseResidual`). Conformance notes:

- §3.3 "Every node has a `NodeId` and `Span`" — holds for all node types; the two `TypeRef`
  wrappers that reuse a child's span (§4) still *have* an id and span, only a coarser one.
- §3.3 "`if` and `Block` are expressions; `while`/`loop`/`for` are statements" — holds
  (`ExprKind::{If, Block}` `node.rs:1021/1020` vs `StmtKind::{While, Loop, For}`
  `node.rs:839/848/894`).
- §3.3 "`else` may be a block or a nested `if` (represented structurally, not by desugaring)"
  — holds (`StmtKind::If.els: Option<Box<Stmt>>` `node.rs:827`, `ExprKind::If.els`
  `node.rs:1024`).
- §3.2 `Stmt.For { binding: Symbol, kind: Of|In }` was narrowed by rev 2 to a full pattern;
  the AST carries both `binding` and `pat: Option<Pat>` (`node.rs:894-904`), with `binding` a
  placeholder when `pat` is set — same sentinel issue as §4 finding 3, one variant up.
- **`match` is missing from the expression kinds.** Phase-01 frozen decision 9 (rev 2) says
  "`match` is an expression with `=>`, comma-terminated arms, an optional `if` guard, the
  canonical final `else` arm, and `|` or-patterns". The AST has only `StmtKind::Match`
  (`node.rs:835-838`) and no `ExprKind::Match`, so match cannot appear in expression
  position; the phase-01 banner records this as remaining work
  ("`match`-as-expression with guards/`else`/`|` (Phase 42)") while
  `docs/IMPLEMENTATION_PLAN.md:167` marks Phase 1 "Done". Guards/`else`/`|` have since landed
  (phase-46 revs 6-8), so the only residue is the expression position — the roadmap row is
  stale relative to frozen decision 9.
- **Struct-literal shorthand is unrepresentable in practice.** §3.2 defines
  `StructLit { fields: List<{ name, value: Option<Expr> }> }` and rev 2 freezes
  `Position { x, y }`; `FieldInit.value: Option<Expr>` exists (`node.rs:1064-1068`) but the
  parser never leaves it `None` (`crates/parser/src/expr.rs:558-562`). See the parser review.

## 6. Test coverage

**Zero unit tests in this crate** — no `#[cfg(test)]` module in `lib.rs`, `node.rs` or
`visit.rs`. For a pure data type that is defensible (`ENG-4.3`: tests should not mirror the
implementation), but three invariants that *are* contracts have no test anywhere:

- `NodeId`/`Span` containment (phase-01 §6 invariant 1). Nothing asserts
  `child.span ⊆ parent.span` for a parsed crate. A property test over the
  `tests/**/*.tn` corpus (parse → walk → assert containment using the walkers recommended in
  §4) would pin invariant 1 cheaply.
- `int_literal_value` (`visit.rs:80`) has no unit test for the radix/`_` paths
  (`0x_FF`, `0b1_0`, overflow → `None`).
- `Item::visibility`/`unexport`/`flatten_exports` are exercised only indirectly, through
  pipeline behavior in `driver` tests; there is no direct test of nested
  `export internal struct S` unwrapping.

Snapshot coverage of the AST itself lives in `pretty`'s round-trip tests
(`crates/pretty/src/lib.rs:59-199`) and the directive-driven corpus (`tests/parser/`,
`tests/lexer/`). There are no insta-style snapshot files in the repo (no `insta` dependency),
despite phase-01 §8 listing "snapshot | AST for `struct`, `enum`, `function`, all statements"
as a category.

## 7. Risks and technical debt

1. **Five parallel hand-written walkers.** The highest-leverage debt in the frontend: every
   grammar addition is a five-crate edit, and divergence between the walkers is already
   possible (`hir/src/lower.rs:2906` vs `hir/src/lower.rs:5660`). No owner assigned; trigger
   is the next `ExprKind`/`StmtKind` addition.2. **Sentinel symbols** (`"<tuple>"`, `"<error>"`, `"invalid"`) as stand-ins for absent data
   in three node kinds (`node.rs:809`, `item.rs:814`, `item.rs:886`). They are loud in
   diagnostics and invisible to the type system.
3. **Unreachable variants** (`TypeApply`, `Literal::Unit`) keep dead handler arms alive in
   six downstream sites and one printer branch that emits a removed surface form.
4. **No span-containment test**, so the one invariant every later phase depends on
   (diagnostics, incremental `BodyKey` reproduction) is unpinned.

## 8. Recommendations

1. Add `visit::{walk_expr, walk_stmt, walk_item, walk_pat, walk_ty}` to `crates/ast/src/visit.rs`
   and migrate `hir::escape`, `hir::collect_free_expr`, and `build::buildtn` onto them
   (largest risk reduction per line changed).
2. Add `impl Item { pub fn span(&self) }` in `visit.rs` and delete the private `item_span`
   duplicate in `crates/parser/src/lib.rs:292`.
3. Add a span-containment property test over the `tests/**/*.tn` corpus
   (parse → walk → assert every child span is inside its parent's). Directly pins phase-01
   §6 invariant 1, which nothing currently checks.
4. Decide the fate of `ExprKind::TypeApply` and `Literal::Unit`: delete them plus their
   handler arms, or produce them from the parser. Leaving them costs six live match arms and
   one unparseable printer branch.
5. Give `MethodDecl` an `attributes` field (or record the restriction in the phase-32
   attribute spec), and unit-test `int_literal_value` for the radix/underscore/overflow paths.
