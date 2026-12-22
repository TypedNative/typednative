# Crate review — `hir`

Review of `crates/hir/` (read-only). Every finding cites a line that was read.
No build/test/clippy was run (parallel agents contend on the cargo target lock);
no claim below depends on compiler output.

## 1. Scope and metrics

| File | Lines | Role |
|---|---:|---|
| `lib.rs` | 115 | Crate root: module list, `pub use` surface, 5 lowering unit tests over the full frontend (`lower_text`). |
| `data.rs` | 1,051 | HIR data model: `Hir`/`HirFn`/`ClosureFn`/`Body`/`LocalDecl`/`Stmt`/`Expr` (84 `ExprKind` variants), `Callee`, `ParallelStorage`, `Const`, `VariantRef`, `ElseResidual`, `HirPredicate`, `ConstOperand`, `LoopKind`. No logic, no tests. |
| `lower.rs` | 5,761 | All lowering: items, closures, statements, expressions, patterns (flat + recursive decision tree), `for`/`for type`, `call`, fields, coercion, vector/matrix/SIMD builtins. Zero unit tests. |
| `escape.rs` | 1,319 | Closure escape/capture analysis (`closure_escape_scan`, `capture_usage`, transitive `call_edges` fixpoint) and Phase 21 `check_regions` + `expr_locals`. 3 unit tests. |
| `report.rs` | 300 | `--emit-hir` dump (`dump`, shape only) + `expr_type`. No tests. |
| **Total** | **8,546** | 5 modules, 8 `#[test]` functions. |

### PROJECT_STRUCTURE.md accuracy

The `hir` row (`docs/PROJECT_STRUCTURE.md:37`) lists the "HIR data model + lowering/desugar (`lower`) + closure capture analysis + region checks (`escape::check_regions`) + dump." Conforms, with two observations:

- **The row statement "lowering (`lower`) + closure capture analysis" understates how large the surface has grown.** `lower.rs` is 5,761 lines with 60 `fn` boundary markers (TM-C2) and no decomposition into submodules; it is not a "lowering" module in the sense the row's sibling cells imply.
- **The row omits that `lower.rs` is also the sole owner of the Phase 46 pattern decision tree and the Phase 47 pooled-`parallel for` outline materialization** — the latter (1–415, 695–770, 978–996) is outline-plumbing that lands in the *middle* node responsible for nothing parallel-shaped.

`report.rs` is NOT listed in the PROJECT_STRUCTURE row's module table (which names `lib.rs`, `data.rs`, `lower.rs`, `escape.rs`), though `report.rs` does exist (300 lines). The `builtins` row naming is accurate at time of writing and has since drifted.

The `Middle` table says `escape.rs` owns "closure capture analysis + region checks (`escape::check_regions`)". The region checker is real (833–926); the closure-capture analysis is real and two-phase. The "dump" is in `report.rs`, not the row's `lib.rs`. Minor.

## 2. Responsibility and API surface

**Canonical HIR API:**

```rust
pub fn lower(crate: &ast::Crate, check: &CheckResult, defs: &DefTable, res: &Resolution) -> Hir   // lower.rs:15
pub fn check_regions(hir: &Hir) -> Vec<Diagnostic>                                                // escape.rs:833
pub fn dump(hir: &Hir) -> String                                                                   // report.rs:8
pub fn expr_type(expr: &Expr) -> TyId                                                              // report.rs:207
```

`lower` takes typed AST + resolution + type tables (all borrows) and returns `Hir { functions, closures }` with **no error channel**: HIR lowering cannot fail on a checked program (Phase 4 postcondition "typed non-`Infer`"). Defensive diagnostics that do exist inside lowering (E0401, E0402) are therefore unreachable from the public API unless called by another path; the two mentions are code comments (2186, 1289).

**What downstream consumes:**

- `driver/src/pipeline.rs:903` → `hir::lower`, then `hir::escape::check_regions` (905), then optionally `hir::dump` (912) for `--emit-hir`.
- `mir/src/lower.rs:7` consumes `hir::{Callee, Const, Expr, Hir, HirAccess, HirFn, Stmt}` — the *whole* data model is `pub` in data.rs and pattern-matched by MIR lowering. This is the crates' central coupling: any `Expr` variant added to HIR must be handled in `mir::lower`'s 2,160-line match (2010–4176) or MIR emits `Expr::Error` semantics.
- `hir::report::expr_type` is used from within `lower.rs` itself (compound-assignment rhs width) and from `mir` (indirect-callee parameter access, 2931).

**What each crate owns canonically:**

| Fact | Owner |
|---|---|
| "no surface construct survives HIR" | `hir::lower` (Pattern/if-let/while-let/for-of/for-in/templates/`?` all desugar here) |
| Access-intent materialization (`read`/`write`/`move` → `LocalDecl.access`) | `hir::lower` + `hir::data::hir_access` |
| Closure capture *kinds* (ByCopy/ByMove/ByRead/ByWrite) | `hir::lower::lower_closure` (785–934) using `escape::capture_usage` (636) and `escape::closure_escape_scan` (19) |
| Closure escape classification (non-escaping + transitive rule) | `hir::escape` (603–631) |
| Region escape (E2101) | `hir::escape::check_regions` (833) |
| "no surface-only nodes remain" invariant | HIR holds it by construction; there is **no** HIR structural verifier (contrast `mir::verify`) |

Notably **`hir` has no verifier**. `mir` has `verify.rs`; `hir` does not, despite phase-04 §9 DoD 4 ("HIR passes a structural validator that every `Expr.ty` is present and non-`Infer`") and §6 invariant 1 ("HIR is fully typed"). This is a genuine gap in the crate's responsibility split.

## 3. Architecture and design assessment

HIR's core architecture decision is right and consistent with Phase 4 frozen decisions: it is **strictly structural desugaring into statements** — `Expr` trees of `Stmt` lists, no places, no operand taxonomy. Everything else (`for`, `match`, closures, `try … else`, structural `for type`) reduces into `Stmt::Loop`/`If`/`Let`/`Assign`/`Expr` plus a deliberately small set of *primitive semantic handles* (`HasVariant`, `Payload`, `Len`, `ReadElement`, `Is`, `Range`, `TryElse`, `EnvLoad`/`EnvStore`, `ParallelFor`). That keeps the MIR boundary narrow and the HIR body shape close to MIR (phase-04 §10 risk 1) — the good news is that this works: the MIR lowering's `Block`/`If`/`Loop`/`Return`/`Let` handling is short and unremarkable for the 90% of source shapes.

Three areas need scrutiny.

### 3.1 Desugaring completeness

The Phase 4 §2 list is complete except one hole and one deliberate deferral.

Complete and sound:
- Templates → `Expr::Format` (3213–3227), no `Template` survives.
- `?`/`try … else` → `Expr::TryElse` + `ElseResidual` (3242–3251, 3427–3500), including the three residual shapes.
- `if let` / `while let` → flat test + payload bind (1643–1704, 1706–1763); the Phase 4 §6 invariants 3 and 4 (scrutinee evaluated once, temp lives to branch end / iteration end) hold because the scrutinee temp is allocated *outside* the loop body for `if let` and *inside* `iter_stmts` for `while let`, exactly matching the spec shapes.
- `for … of` / `for … in` → `Stmt::Loop` with `Len`/`ReadElement`/index arithmetic (2250–2418); no implicit move of the collection holds, Phase 4 invariant 5 (`for write` gets a `HirAccess::Write` *local* and other forms a read local, 2311–2319).
- Optional shorthand / `Ok`/`Err` / closures → `MaybeCtor`/`ResultCtor`/`Closure { captures }`.
- Phase 46 rev 12 recursive decision tree (`lower_conjuncts`, 2048–2192) is present, shares one runtime body per `Or` (2217–2247), handles nested products/`Or`/literal/`None`/`Result`, and routes `if let`/`while let`/`match` through the same entry points.

The hole: **assignment targets on elements** (`lower_expr`'s `Expr::Assign` arm, 3329–3411, and `Stmt::Assign` handling at 1381–1403 for the field form). For `HirExpr::Index` targets, the lowering must consult the base kind: it routes `Slice`/`RawColumn` bases to `IndexSet` (3382–3395) — the only element-store representation in MIR — and otherwise routes to `Expr::Assign { target: HirExpr::Index }` **which `mir::lower_stmt` explicitly throws away** (`mir/src/lower.rs:1417–1420`: "Indexed stores are not yet represented in MIR"). See Finding 2.

The deferral (already recorded as SPEC-GAP at 2375–2377 and in phase-04 rev 3): `continue` in a `for` jumps past the latch *and* the store-back; `break` exits before the store-back. Both drop a mutation.

### 3.2 Pattern lowering

Two-tier by design (phase-46 rev 12 preserves flat-form codegen verbatim):

- **Flat** one-level matcher (`flat_pattern_test`, 2802–2832; `bind_pattern`, 2598–2716; `bind_payload`, 2718–2760) for `Variant(...)`, `Result(...)`, tuple-with-leaf-elements, literals, `none`, wildcard/binding. Uses a `match (v)` arm chain in MIR; guards handled by re-lowering the remaining arms into the guard's `else`.
- **Recursive decision tree** (`lower_conjuncts`, `pattern_needs_tree`, `materialize_projection`, `lower_or`) for nested products and nested `Or`, plus the literal refutable-at-depth fix (rev 15, `pattern_mentions_literal` 1916–1925, used to suppress the final-arm fallback shortcut at 1822 and 1850).

The design is sound and the polymorphic entry (`flat` list built once at 1785–1796, both conditional and `match` callers sharing it) is the right factoring. The weakness is **`lower_conjuncts` duplicates the arm body per alternative** (`ctx.fail.to_vec()` clones a lowered statement list at 2100, 2131, 2164, 2182; `lower_or` at 2230–2246 clones the *entire remaining work* per alternative), so an `Or` at a nested position with a large arm body multiplies emitted IR by the alternative count. The code documents the trade-off (2046–2048) — acceptable for `patterns are small`, but it is a real code-size blowup and no test guards the bound.

### 3.3 Escape / region checker

`closure_escape_scan` (19–631) is the most careful code in the crate. It does three things in order: (a) collect let-bound closure candidates including through nested items and control flow (23–78), (b) classify uses — direct callee is non-escaping, any other use escapes (81–137), (c) a **transitive fixpoint** over intra-body closure-call edges (`call_edges`, 367–599) using a "late context" propagation so a closure called only from an escaping closure is itself marked escaping (603–631). This implements phase-17 rev 3 §5.2 correctly, including the `try … else` handler edge — pinned by the dedicated test at 1280–1319.

`capture_usage` (636–825) decides mutated/moved with two dedicated walkers (one for expressions, one for blocks) so a mutation inside an `if`/`try … else` is seen.

`check_regions` (833–926) is a scope-stack E2101 check over owned locals with the Phase 47 `TaskScope`/`Spawn` walk-through at 877–887.

The escape scan is **over-approximate in the safe direction for statements but incomplete for two expression forms** (Findings 4 and 5): a `let f = || …` bound inside a `task_scope`/`spawn` body is a candidate, and a closure called only from inside a `spawn` body is not marked escaping — because `scan_stmt` has no `TaskScope`/`Spawn` arm (289–356, falls to `_ => {}` at 355) and `call_edges`' `walk_stmt` likewise (486–585, `_ => {}` at 584). Same shape for `Await` in `expr_children` (141–192, `_ => {}` at 189). These are walker-coverage bugs with a soundness direction (an escaping closure may be treated as non-escaping → the wrongly-`ByRead`/`ByWrite` capture invariant can be violated).

### 3.4 The 5,761-line `lower.rs` decomposition

The file is one `impl Lowerer` block with 60 `fn`s. It *does* have a coherent, if flat, internal order: item-level (114–304), closure/pooled-for plumbing (306–1010), statement-level (1236–1627), pattern-level (1643–2860), expression-level (2904–3415), `try` residual (3427–3500), type-member / type-set / predicate (3501–3948), call (3949–4820), field (4821–4901), vector/matrix/SIMD builtins (4902–5486), type refs (5487–5540), and free-variable walkers (5541–5761).

That ordering is the saving grace, and it is why I judge the decomposition as **cohesive-but-oversized** rather than incoherent. Three module seams are clearly present and have no cross-dependencies beyond `self`:

1. **`lower_vec.rs`** — `lower_vec_math_builtin` (4902), `lower_explicit_matrix_ctor` (5070), `vec_elem` (5051), `matrix_col_ty` (5059), `lower_component_math` (5219), `lower_simd_builtin` (5103), `scalar_math` (5276), `lower_matrix_binary` (5391), `mat_shape`, `mat_vec_mul_hir`, `zero_const`, `is_vec_ctor_name`, `is_mat_ctor_name` — 585 lines of Phase 30/31 SIMD builtin desugaring with zero interaction with pattern lowering.
2. **`lower_pattern.rs`** — 1643–2860: `lower_if_let`, `lower_while_let`, `lower_match`, `lower_match_arms`, `lower_conjuncts`, `lower_or`, `lower_for`, `lower_for_protocol`, `lower_for_index_protocol`, `bind_pattern`, `bind_payload`, `destructure`, `bind_pattern_value`, plus the classifiers and `payload_type`/`element_type`. 1,220 lines of one concept.
3. **`lower_type_member.rs`** — 3501–3948: `is_type_receiver`, `lower_type_member`, `lower_type_property`, `lower_type_set_lit`, `type_set_elems`, `lower_predicate`, `const_pred_operand`, `predicate_operand`. 447 lines.

The remaining 2,500 lines (`lower_stmt` 383, `lower_expr` 511, `lower_call` 815) are genuinely coupled to `Lowerer`'s state, so splitting them would be artificial. Extract seams 2 and 3 first (they are also the two regions where the SPEC-GAP markers and E0401/E2509 boundaries live, so a module boundary improves the spec-traceability story). ENG-3.6 says 500–800 lines "merecem revisão de coesão, sem fragmentação automática" — 5,761 is 7× the line-cohesion target and 2× the lower bound of the file-size goal, and per ENG-3.7 the metrics are not automated, so this should be recorded as an explicit baseline exception rather than left implicit.

Two smaller decomposition concerns:

- `fn lower_expr` is 511 lines with ~50 match arms, most of which are mechanical `let v = self.lower_expr(x); let ty = self.subst_ty(ty); self.assign_temp(ty, Rvalue::…)`. Each arm is 5–12 lines. That is well past ENG-3.4 but the repetitive shape is honest work; splitting per-node would be churn.
- `fn lower_call` (3949–4820, 871 lines) has grown 8 callee kinds + `lower_args_coerced` + `maybe_wrap_interface` + `lower_contextual_variant`. This one *does* mix responsibilities (built-in method dispatch for vector/SIMD/atomic/shared/type-member vs. user callee resolution), and is the second-best extraction candidate after the pattern module.

## 4. Findings

**[P2] Value-typed `if` expressions lower to `Const::Unit` — crates/hir/src/lower.rs:3296-3313**

`ast::ExprKind::If` in expression position lowers to `Expr::Block { stmts: [Stmt::If { … }], tail: None, ty }`. The `Stmt::If` arm at 3287–3295 does the same for `Block`, so **no `tail: Some(..)` is ever produced by `hir`** (`grep 'tail: Some'` in `crates/hir/src/` returns nothing). Meanwhile `mir/src/lower.rs:4166-4170` handles the `Some` case by lowering it. The `ty` on the node is the checker's unified type of both branches, so MIR receives a temp whose declared `ty` is e.g. `i32` but whose rvalue is `Operand::Const(Const::Unit, ty)`.

Concretely, `let v = if (c) { 1 } else { 2 };` type-checks (`crates/ty/src/check.rs:6909-6927` unifies the branch types into the expression type) and every reachable path lowers the *condition* to a `Terminator::Branch` and the *value* to `()` — silently producing `0`/garbage for any non-`bool` result, with no diagnostic. Fix: `tail: Some(Box::new(Stmt::Expr(…)))` on the value position, i.e. for the `if`-as-expression arm set `tail` to the join block's value (which requires the join block to be value-producing, matching the Phase 5 `if`/block-are-value-producing decision). Short of that, emit an E0402-style error so the hole is at least visible.

**[P2] Tuple element assignment is silently dropped — crates/hir/src/lower.rs:3362-3411**

`x[i] = v` where `x` is a tuple-*typed* value (or any base that is not `Slice`/`RawColumn` and has no element place) falls into the `Expr::Assign` arm of the `IndexSet` match at 3382–3395 and, being unmatched, produces `Expr::IndexSet` with `target` as a plain `Expr::Assign { target: HirExpr::Index, … }` — the form MIR discards (Finding 2). Phase 54 §2.7 item 2 is not the cause here (that is the fixed-array element case, itself gated by `try_index_move`), but the same class of silent store loss applies. This is the asymmetry of the narrow-coverage design: `Slice`/`RawColumn` element stores are represented, everything else is dropped without a diagnostic. Fix: emit `E0402` (already the phase-04 defensive code for "lowering cannot represent this") for every non-`Slice`/`RawColumn` index-store target, so the user gets an error instead of a silently dropped mutation.

**[P2] `for write` store-back is skipped by `break` and by `continue` — crates/hir/src/lower.rs:2379-2397**

`store_back` (2390–2396) is pushed *inside* `loop_body` after the user body, so it executes only on the fall-through path. `continue` (MIR `Goto(header)` / HIR `Stmt::Continue` reaching the loop header) jumps past it, and `break` (the `els` of the generated `Stmt::If` at 2411–2414) exits before it. The comment at 2375–2377 marks this as the SPEC-GAP and phase-04 rev 3 §5.5 records it as a recorded gap ("A user `break` exits before the store-back; `continue` in a `for` is a pre-existing separate lowering defect").

Priority differs from the spec's framing: `continue` losing a store-back is **incorrect code, not only an unimplemented form** — `for write x of xs { if (bad) continue; x += 1; }` produces a program where the mutation is lost without any diagnostic. Fix: place the store-back after the `loop_body` `If` (executed on both the then-fall-through and after the loop's natural exit), or — the cheaper, deterministic fix — make `continue` in a `for` lower to a targeted jump to the store-back, not to the header. Which of the two is chosen is a spec decision for phase-04; what is not acceptable is the silent loss.

**[P3] The escape scan's two walkers omit `Await` — crates/hir/src/escape.rs:189 and 355**

`expr_children`'s fallthrough arm at 189 (`_ => {}`) returns no children for `ast::ExprKind::Await`, and `scan_stmt`'s fallthrough at 355 has no `TaskScope`/`Spawn` arm. `collect_free_expr` in `lower.rs` handles both (`Await` at 5692, `TaskScope`/`Spawn` at 5568–5572), which shows the omission is an oversight rather than a design choice. Consequence: a closure literal that is *only* reachable through an `await` operand or a `spawn` body is never classified escaping, so phase-17 rev 3's transitive E1701 invariant is not enforced on that path. Fix: add the arms (two four-line matches). Low priority only because `await` is lowered inline in v1 (`lower.rs:3255`), which keeps the frame alive; the fix is trivial and removes the dependence on that v1 property.

**[P3] `Stmt::Assign` to a projected target lowers the value but discards the store — crates/hir/src/lower.rs:3305-3411**

The `Expr::Assign` arm produces `target` via `lower_expr` for `Field`/`Index` targets and a single `Expr::Assign` node. MIR's `lower_stmt` handles `Local`, `Field`-of-local, `Global`, `Static` (mir/lower.rs:1383–1416) and **drops every other target shape** — including a projected `Field` whose base is not a local, `Index`, `TupleField`, `EnvLoad`-derived, and `PlaceAddr`-style paths. Because the value *is* still lowered (side effects preserved) but the store is not, this is a silent wrong-answer rather than an error. MIR's `store_field_through_storage` (mir/lower.rs:1065–1124) covers only the one-level storage case; there is no statement form for a store into a projected non-storage place at all. Fix: either emit E0402 for the unhandled target shapes, or — for the projected-field case — keep the existing `Rvalue::AccessRef` target-mutable convention and route the assignment through a projected store. The missing MIR statement form is the real blocker, so the diagnostic is the smallest coherent change.

## 5. Spec conformance

**Governing phases (in precedence order):**

| Phase | Status | Notes |
|---|---|---|
| `phase-04-hir.md` rev 3 (frozen) | **Done** as landed; **one unlanded DoD** | See "Evaluation vs DoD" below. |
| `phase-05-cfg.md` rev 4 (frozen) | Done, devolved to `mir` | The CFG is built in `crates/mir`, not `crates/hir` — the phase-4 HIR crate does not own it. This is consistent with `phase-05` §1 ("MIR replaces `CfgOp` with the full statement set") and with PROJECT_STRUCTURE's `mir` module list; no discrepancy. |
| `phase-09-whole-local-move.md` rev 3 (frozen) | Done | The `move`-binding path (access kinds → MIR `Operand::Move`) is HIR-side and conforms. |
| `phase-17-closures.md` rev 3 (frozen, **Partial**) | Conforms modulo Finding 4 | Capture kind assignment (821–839) implements §5.2 verbatim; the E1701 invariant is a `debug_assert` only (836–839) and is unreachable in release. |
| `phase-21-regions-arenas.md` (Done) | Conforms | E2101 at 941–943. |
| `phase-28-partial-consuming-moves.md` rev 6 | Conforms for the HIR share | I2/I4/I5/I7 HIR lowering landed; the boundary diagnostics E2509 are emitted by `mir` (see its review), not here. |
| `phase-46-patterns-enums.md` rev 18 (frozen, Partial) | Conforms | rev 10/12/13/15/16 lowering is all present; E0401 relaxed at the correct points. |
| `phase-54-fixed-arrays-const-generics.md` | Conforms | `array_len_nodes` const-folding at 3114–3128 implements §2.8 item 4. |
| `phase-47-async-parallel.md` rev 57 (Partial) | Conforms for HIR's share | The `parallel`–region lowering is sequential schedule + markers, matching the spec's frozen stage-gate mode. |

**Evaluation against phase-04 §9 DoD:**

| DoD | Verdict |
|---|---|
| 1. "All desugarings snapshot-tested" | **Not met.** See §6. No `.expected` sidecar for any desugaring. |
| 2. "Structural invariant checks pass (no surface nodes; temporary lifetimes)" | **Not met as a check.** No HIR invariant checker exists; only 8 lower-level unit tests assert shapes by hand. |
| 3. "`--emit-hir` output is deterministic" | Met (`dump` walks vectors in order). |
| 4. "HIR passes a structural validator that every `Expr.ty` is present and non-`Infer`" | **Not met.** No such validator; `Expr::Error(ty)` is a legal terminal node for `Path` misses (2996). |

**Phase-04 §6 invariants:**

| # | Invariant | Verdict |
|---|---|---|
| 1 | Fully typed | Holds by construction from the checker, but is unverified (DoD 4). |
| 2 | No surface-only construct | Holds; `Template`/`IfLet`/`WhileLet`/`ForOf`/`ForIn` are absent. |
| 3 | `if let` scrutinee once, lives to branch end | Holds (1652–1658). |
| 4 | `while let` scrutinee per iteration, dropped at iteration end | Holds (1718–1741) — `pre`+`init` are inside `iter_stmts`. |
| 5 | `for...of` never implicitly moves | Holds (2311–2319). |
| 6 | `Ok`/`Err` → `ResultCtor` | Holds (3314–3318). |
| 7 | Every closure has a capture list | Holds. |
| 8 | HIR preserves type refinement vs. access declaration | Holds (`LocalDecl.access` and `narrow`/`pattern_extraction` are distinct types). |

**Phase-46 §2 "pattern binding rule" and §3 `TypedPattern`:** the surface keeps its own pattern source (`ast::Pat`) and lowers each construct into ad-hoc recursion, rather than normalizing to a shared typed pattern first (phase-46 §2 "Sources keep two modes … that normalize to one `TypedPattern`"). Since HIR is fully lowered by the time MIR runs, the *observable* behavior is equivalent — but the spec's normalization step is implemented by two different code paths (`bind_pattern`/`flat_pattern_test` and `lower_conjuncts`/`lower_or`) instead of one, which is a documented structural deviation rather than a semantic one. The phase-46 test plan's `unit | TypedPattern normalization` row has no corresponding HIR test.

## 6. Test coverage

**In-crate unit tests: 8 total.** `lib.rs` 5, `escape.rs` 3, and **zero** in the three files that carry the logic (`lower.rs` 5,761 lines, `data.rs` 1,051, `report.rs` 300).

| Test | File:line | What it locks |
|---|---|---|
| `lowers_simple_function` | lib.rs:67 | one function, one param |
| `lowers_for_of_to_loop` | lib.rs:74 | a `Stmt::Loop` is produced |
| `lowers_if_let_to_has_variant` | lib.rs:80 | a `HasVariant` node appears |
| `lowers_while_let` | lib.rs:89 | `Loop` + `HasVariant` |
| `lowers_template_to_format` | lib.rs:99 | a `Format` node appears |
| `region_local_confined_is_ok` | escape.rs:1268 | no E2101 |
| `region_local_escaping_is_e2101` | escape.rs:1274 | E2101 |
| `try_else_handler_call_contributes_an_escape_edge` | escape.rs:1280 | the transitive closure-escape fixpoint through a `try … else` handler |

These are *presence* assertions (`contains_loop`, `has_variant`, `has_format`), not structural snapshots. `tests/hir/desugar.tn` (34 lines) exercises `for of`/`for in`/`while let`/`if let`/`loop` under `--emit-hir` and asserts only "no diagnostics" — it is a smoke test, not a snapshot fixture. There is **no `.expected` sidecar file anywhere in the repository** for `--emit-hir` (`grep -- '*.expected' tests/` returns only `closures/*.expected` and the codegen `.expected` sidecars, none for HIR).

**Important lowering behaviour with no test at any level:**

1. **`if`-as-expression value** (Finding 1) — no `.tn` test exists with `let v = if …` in a `.tn` fixture. Search of the tests directory for `= if (` returns zero matches, so the defect is either unreachable-by-convention or completely untested; either way it is unverified.
2. **The decision tree** (`lower_conjuncts` 2048, `lower_or` 2217, `pattern_needs_tree` 1903, `bind_pattern_value` 1963) — no unit test. The nested-payload / tuple-subpattern / nested-`Or` shapes that phase-46 rev 12 names are covered only by `.tn` run-pass/compile-fail fixtures (per the phase document's evidence list) and only through the *'output matches'* oracle, never through the HIR shape.
3. **The pooled `parallel for` outline materialization** (320–686) — no unit test. `tests/parallel/parallel_for_pooled.tn` and `parallel_reduce_pooled.tn` cover the observable result only; the seed/join/cell arithmetic, the `$cells`/`$k`/`$acc`/`$workers` local set, and the combine-fold are untested in isolation.
4. **`let reduce` combine routing** (`reducer_combine` 990, `combine_identity` 695, `counter_loop`/`counter_step`) — covered only by `.tn`.
5. **The `try … else` lowering with the `Bind`/`Fallback` residuals** (3429–3500) — no test.
6. **`lower_type_member` / structural `for type` / `When` expansion** (1331–1347, 1482–1620, 3501–3948) — covered only by `tests/meta/`, `tests/typepack/`.
7. **The `Access` handle materialization contract from phase-04 §5.8** — no direct test; it is asserted only indirectly by `mir`'s `records_access_metadata` test.
8. **`Escape` walker gaps** (Findings 3 and 4) — no negative test that a `spawn`-only-reachable closure escapes.

## 7. Risks and technical debt

| # | Risk | Trigger / owner per docs |
|---|---|---|
| 1 | `lower.rs` at 5,761 lines is a productivity and auditability risk; no automated metric (ENG-3.7) currently flags it, and per ENG-3.6 it "merece revisão de coesão". The pattern module (1,220 lines) and the type-member module (447) are free-seam extractions. | Unassigned. |
| 2 | The full-surface `Expr`/`Stmt` data model is `pub`, so every variant added here is a hard requirement on `mir/src/lower.rs:2010–4176`. The coupling is *total*, not layered. | Pre-existing architecture (phase-05 §10 "CFG/MIR divergence"). |
| 3 | Two elided lowering paths (`if`-as-expression value; tuple/projected assignment) produce silent wrong answers. Both are untested. | Unassigned. |
| 4 | `debug_assert!` for the E1701 invariant (836–839) means a release build silently accepts an escaping by-reference capture if the escape scan is wrong — which Findings 3/4 make possible. | Phase 17 §7: "enforced as an internal invariant (assertion + regression tests), not reported". |
| 5 | `Stmt::Parallel`'s `one_node` + `ParallelNode { canonical_id: 0 }` lowering (mir/lower.rs:1514–1515) collapses a whole pooled body's statements into one DAG node, and HIR's `Stmt::Parallel` node list already *lost* the source shape for the serial case — canonical node identity is an analysis-layer concern expressed in the lowering layer. This makes the HIR→MIR boundary fuzzier than the crate boundary implies. | Phase 47 §13: DAG analysis is `analyses`. |
| 6 | `for`+`continue` code loss (Finding 2) is load-bearing for any real code; no design owns it. | Recorded as a SPEC-GAP at 2375. |

## 8. Recommendations

1. **[P2, smallest] Fix the two silent drops with an E0402 defensive diagnostic.** `crates/hir/src/lower.rs:3382–3395` (index-store target not `Slice`/`RawColumn`) and the fall-through of the `Expr::Assign` arm. This is a ~10-line change, no data-model work, and converts two silent wrong answers into visible errors — the phase-04 §7 defensive code already exists for exactly this purpose.
2. **[P2] Fix `if`-as-expression.** `hir/src/lower.rs:3296–3313`: make the join block value-producing and set `tail: Some(...)` (the `mir` side at 4166 already consumes it). Then add `tests/hir/if_expr.tn` asserting the *stdout*, which would have caught the defect.
3. **[P3, small] Close the two escape-scan walker gaps.** `escape.rs:189` and `escape.rs:355`: add `Await` to `expr_children` and `TaskScope`/`Spawn` to `scan_stmt` (matching `lower.rs:5692` and `5568`). Two four-line matches; removes the dependence on `await`'s v1 inline lowering for the E1701 invariant.
4. **[P2] Add the missing structural snapshot oracle for `--emit-hir`.** There are zero `.expected` HIR sidecars; phase-04 §9 DoD 1 is unmet. Start with one fixture per desugaring (template, `?`, `if let`, `while let`, `for of`, `for in`, or-pattern, nested-product pattern, closure) and reuse the existing codegen sidecar mechanism in `crates/driver/tests/codegen.rs`.
5. **[P2, largest] Extract `lower_pattern.rs` and `lower_type_member.rs`.** 1,220 + 447 lines with no cross-dependencies beyond `self`; both are also where the SPEC-GAP markers live, so the extraction improves spec traceability. Only after that reassess `lower_expr`/`lower_call` (which are genuinely `Lowerer`-state-coupled and should not be split artificially, per ENG-3.0).
