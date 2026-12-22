# Crate review — `mir`

Review of `crates/mir/` (read-only). Every finding cites a line that was read.
No build/test/clippy was run (parallel agents contend on the cargo target lock);
no claim below depends on compiler output.

## 1. Scope and metrics

| File | Lines | Role |
|---|---:|---|
| `lib.rs` | 201 | Crate root: module list, `pub use` surface, 10 tests (5 full-frontend lowering via `build`, 5 `mir::verify` negative cases via `verify_body`). |
| `data.rs` | 1,070 | Pure data model: `Operand` (3), `Rvalue` (95 variants), `Stmt` (23), `Terminator` (4), `LocalDecl`, `AccessDecl`, `MirBody`, `Mir`, `MirResult`, `BodyKey`, `GlobalId`/`StaticId`/`StaticSymbol`/`StorageRef`/`ReadTarget`, `CompilationInstance`. Only logic is `Mir::default_method_body`/`entry_body`. 4 tests. |
| `lower.rs` | 4,515 | The whole lowering: monomorphization driver (`lower`, fixed-point instance discovery, `BodyKey` assignment), `FnBuilder` (26 fields), `lower_stmt`, `lower_expr` (2,168 lines), partial-move lowering, casts/residuals, 13 free helpers. Zero tests. |
| `verify.rs` | 167 | Structural verifier: block/local/operand existence, terminator targets, drop-count/init checks. 6 diagnostics (`E0601`×2 meanings, `E0605`, `E0606`, `E0607`). Zero tests. |
| `dump.rs` | 552 | `--emit-mir` printer for every `Stmt`/`Rvalue`/`Terminator`. Zero tests. |
| `walk.rs` | 255 | Canonical operand walkers: `rvalue_operands` (exhaustive, no `_` arm), `stmt_operands`, `operands` (alias, no callers). Zero tests. |
| `test_support.rs` | 56 | `sample_body()` fixture for downstream unit tests (used by `analyses::db`). 1 test. |
| **Total** | **6,816** | 7 modules, 15 `#[test]` functions, 0 external deps. |

`lower.rs` is 66% of the crate and holds 52 `fn` boundary markers (TM-C2) plus two
closures; `lower_expr` alone is 2,168 lines (2010–4177) with ~120 match arms.

### PROJECT_STRUCTURE.md accuracy

The `mir` row (`docs/PROJECT_STRUCTURE.md:41`) names all seven modules and the
`walk::{rvalue_operands, stmt_operands, operands}` surface. Conforms, with three
observations:

- The row says "MIR/CFG data model (`Mir { bodies }`, `BodyKey`)". `Mir { bodies }` is right, but there is no CFG *type* — `BasicBlock`/`BlockId`/`Terminator` are declared directly in `data.rs` (865–869, 853–863) and the spec's §3 "shared structure with CFG" is satisfied only by the analyses crate re-deriving successors from `Terminator` (`analyses::cfg`). The sibling `hir` row omits its own `report.rs`, so the Middle table's module column is not authoritative anywhere in the workspace; this is drift, not a defect.
- The row omits that `lower.rs` is also the monomorphization *driver* (instance fixed-point, `instance_names`, `destructor_glue`, `BodyKey` minting) — a second responsibility the one-line row hides, and the reason the file is 5.6× the ENG-3.6 cohesion-review threshold.
- The row does not mention `--emit-mir` (`dump`), which is the crate's only user-visible output surface.

The "Key shared types" paragraph (`docs/PROJECT_STRUCTURE.md:44–46`) is
substantively wrong for the crate's own key types; see Finding 6.

## 2. Responsibility and API surface

**Canonical MIR API:**

```rust
pub fn lower(hir: &Hir, cx: &mut TyCtx, instances: &[(DefId, GenericArgs)],
             methods: &HashMap<(DefId, Symbol), DefId>, tables: &mut TypeTables,
             struct_instances: &mut Vec<StructInstance>, defs: &DefTable) -> MirResult  // lower.rs:26
pub fn verify(body: &MirBody) -> Vec<Diagnostic>                                        // verify.rs:10
pub fn dump(mir: &Mir) -> String                                                        // dump.rs:8
pub fn rvalue_operands(rvalue: &Rvalue) -> Vec<&Operand>                                 // walk.rs:10
pub fn stmt_operands(stmt: &Stmt) -> Vec<&Operand>                                       // walk.rs:244
pub fn operands(stmt: &Stmt) -> Vec<&Operand>                                            // walk.rs:253 (alias; 0 callers)
pub fn body_key(owner_path: &str, substs_fp: u64) -> BodyKey                             // data.rs:987
pub fn sample_body() -> MirBody                                                          // test_support.rs:14
```

`lower` is the only entry point with side effects: it *mutates* `cx`, `tables`, and
`struct_instances` (closing the aggregate-instantiation registry at 286) and runs a
fixed-point loop (147–290) that rebuilds all bodies each round.

**What downstream consumes:**

- `driver/src/pipeline.rs:924` → `mir::lower`; `:1042` → `analyses::mir_drops::elaborate` (mutates MIR); `:1048` → `mir_drops::verify`; `:1053–1057` → `mir::verify` per body (the codegen gate); `:1063` → `mir::dump` for `--emit-mir`; `:1267–1271` → `link::cache::unit_key(&body.key, …)`.
- Both backends consume `(&Mir, &BackendInputs)` and read `body.name`, `Rvalue::Call{name}`, `Mir::destructor_glue`, `Mir::instance_names` — all keyed lookups, never iteration (`codegen-c/src/types.rs:170–180`, `codegen-llvm/src/types.rs:212`).
- `analyses` shares `mir::walk` and reads `body.access` + `body.read_spans` (sorted after collection at `codegen-llvm/debug.rs:210`).
- `hir::lower` is the sole producer of every input shape `lower_expr` matches; the coupling is total (no `_` arm in either `lower_expr` or `rvalue_operands`).

**What the crate owns canonically:**

| Fact | Owner |
|---|---|
| Physical storage identity of globals/statics | `data.rs` `GlobalId`/`StaticId`/`static_symbol` |
| MIR body identity for the incremental cache | `data.rs` `BodyKey` + `lower.rs:4495 def_path` / `4509 substs_fingerprint` |
| Monomorphized instance naming | `lower.rs:151–153` (`tn_f{def}_{index}`) |
| "Which operands does this rvalue reference" | `walk.rs:rvalue_operands` (exhaustive) |
| Structural validity before codegen | `verify.rs` |

## 3. Architecture and design assessment

Three decisions are right and should be preserved: (a) `rvalue_operands` is an
exhaustive match over all 95 `Rvalue` variants with no `_` arm, so adding a variant
is a compile error rather than a silent analysis hole — the single best invariant in
the crate; (b) access regions are *metadata* (`MirBody.access: Vec<AccessDecl>`,
`data.rs:921`) rather than statement markers, which is what lets `mir_access` derive
non-lexical regions from liveness without an `EndAccess` insertion pass; (c) the
monomorphization fixed point (lower.rs:147–290) with per-round name rebuilding is
the only design that makes transitive instantiation (`inner<T>` inside a generic
body, Phase 22) workable, and the `missing` channel (494) is the right mechanism.

Three areas need scrutiny.

### 3.1 The statement vocabulary is ~35% dead and the verifier cannot see the rest

`Stmt` has 23 variants. Eight of them — `StorageLive`, `StorageDead`, `ReadAccess`,
`WriteAccess`, `EndAccess`, `Alloc`, `ResolveStorage`, `Nop` — plus `Stmt::SetDiscriminant`
(absent entirely) are **never constructed by any pass in the workspace**. A
repo-wide `rg "Stmt::StorageLive\(|Stmt::ReadAccess|Stmt::EndAccess"` over
`crates/` returns only pattern arms in `verify`, `dump`, and five analyses' walkers.
`register_access` (1035–1055) appends an `AccessDecl` and emits **no marker
statement**; the handle's defining `Rvalue::AccessRef` plus the local's live range
is the whole representation.

Consequences, all verified by reading:

- Phase-06 §4 postcondition 3 ("every `AccessId` has at most one `EndAccess`; the verifier flags duplicates") is **vacuous**: zero `EndAccess` exist, so "one `EndAccess` per `AccessId`" trivially holds and `verify.rs:92` (`Stmt::EndAccess(_) => {}`) checks nothing.
- Phase-06 §5.6 (`StorageLive` in entry, `StorageDead` at exit) and §6 invariant 1 are unimplementable; `verify` cannot check "a read occurs between `StorageLive` and `StorageDead`" because neither marker exists.
- The dead variants are maintained in three places each (`verify.rs:70–101`, `dump.rs:66–91`, and four analyses walkers — `init.rs:396-400`, `mir_liveness.rs:199-203`, `mir_ownership.rs:383-387`, `mir_loops.rs:187-193`) — pure tax, and it inflates the apparent power of the "structural verifier" claim in the phase banner.

This is a *recorded* deviation (`docs/audit/phase-06.md:24,30,38,94`, `docs/audit/phase-11.md:13`), so it is not new; what this review adds is that the
verifier's two "drop" checks are also unreachable in the delivered pipeline
(Finding 4), so the gate at `pipeline.rs:1053` is effectively empty.

### 3.2 The assignment target match is the crate's correctness boundary — and it is a hole

`lower_stmt`'s `HirStmt::Assign` arm (1381–1423) handles exactly four target
shapes: `Local`, `Field`-of-`Local`, `Global`, `Static`. Everything else falls to
`HirExpr::Index { .. } => { self.lower_expr(value); }` (1417–1420, store dropped)
or `_ => {}` (1421, whole statement dropped). `lower_expr`'s `HirExpr::Assign` arm
(4127–4160) repeats the same four shapes and, for an unmatched target, does not
even lower the value. Reachable shapes that hit the hole, verified against the
checker:

- **Nested field** `x.a.b = v` → `Field{Field{Local}}` → the else branch calls `store_field_through_storage`, which returns `false` at 1071–1073 *before* `lower_operand(value, true)` at 1090 — so both the store and the RHS (including any call side effects) vanish.
- **Fixed-array element** `a[i] = v` → `HIR`'s `index_store` (hir/lower.rs:3367–3373) routes only `Slice`/`RawColumn` to `Expr::IndexSet`; `TyKind::Array` is not in that set, so it becomes `Expr::Assign{Index}` and dies at 1417–1420.
- **Tuple element** `t.0 = v` → `Expr::Assign{TupleField}` (HIR produces `TupleField` for `t.0` at hir/lower.rs:4874–4881) → `_ => {}` at 1421, value never evaluated.

No `.tn` test in `tests/` exercises any of the three (a repo-wide search for
two-level `.a.b =` stores and `[i] =` stores on fixed arrays returns nothing; the
only `[n] =` stores in the corpus are slice-based, e.g. `tests/layers/alloc_io_buffered.tn:23`).
This is the highest-value defect in the crate.

### 3.3 `walk::stmt_operands` is not the single owner it claims to be

`walk.rs`'s module doc (3–4) says it is "the single owner of 'which operands does
this rvalue/statement reference?'", and `PROJECT_STRUCTURE.md:87` makes
"Analyses share `mir::walk`" a layering rule. `rvalue_operands` honours that.
`stmt_operands` (244–250) does not: it covers `Assign`, `StoreField`, `StoreEnv`
and returns `Vec::new()` for `GlobalStore { value }` / `StaticStore { value }`,
both of which carry an operand. Two analyses consume the walker and therefore miss
those operands (`mir_access.rs:860`, `mir_drops.rs:318`); a third
(`mir_liveness.rs:188–191`) documents the gap and reads the operand directly, which
is exactly the per-pass copy the layering rule forbids. Because `is_copy` returns
`false` unconditionally (1934–1942), *every* `GlobalStore`/`StaticStore` value of a
consumed local is `Operand::Move` — so the miss is not theoretical.

### 3.4 Decomposition of `lower.rs`

The file has a coherent internal order: driver (26–300), `lower_fn`/`lower_closure`
(302–477), `FnBuilder` core + access/place helpers (479–1125), statements
(1126–1682), partial moves (1683–1911), operands/copyability (1912–2009),
`lower_expr` (2010–4177), helpers (4179–4402), free functions (4404–4515). Six
seams are free of cross-dependencies beyond `self` and are the extraction order:

1. **`lower_conversions.rs`** — `try_cast`/`saturating_cast`/`round_cast`/`wrapping_cast` lowering, 3027–3774 (748 lines of Phase-52 52B decision trees, zero interaction with anything else).
2. **`lower_moves.rs`** — `try_field_move`/`try_index_move`/`try_payload_move` + `extract_payload` + `hir_variant`, 1693–1910 and 4271–4324 (≈270 lines, one concept: Phase 28/54 partial moves).
3. **`lower_predicates.rs`** — `eval_hir_predicate` + `const_operand_value`, 570–694 (Phase 42 Layer A, uses only `cx`/`tables`/`subst`/`const_subst`).
4. **`lower_memory.rs`** — the raw-pointer / memcpy / column / SIMD arms, 2202–2296 and 2481–2703.
5. **`lower_access.rs`** — `coerce`/`projection_retypes`/`bind_place_by_ref`/`place_receiver`/`access_base`-family, 709–1011 + 4445–4465.
6. **`lower_monomorphize.rs`** — `call_name`/`instance_name`/`def_path`/`substs_fingerprint`/`static_id`, 813–863 + 4495–4515.

The remaining ~1,200 lines (`lower_stmt`, `lower_expr`'s call/aggregate/parallel
arms, `lower_stmts`/`switch_to`/`push`) are genuinely `FnBuilder`-state-coupled and
should not be split artificially (ENG-3.0). `lower_fn` (303) and `lower_closure`
(390) are 85 lines of near-identical body construction and should share one
`fn lower_body(...) -> MirBody`. Separately, `lower_stmt`'s assignment arms and
`lower_expr`'s assignment arms are two copies of the same four target shapes —
this duplication *is* the divergence in Finding 2.

## 4. Findings

**[P1 — coordinator escalation] Nested field assignment `x.a.b = v` is dropped and its RHS is never evaluated — crates/mir/src/lower.rs:1389-1403**

> **COORDINATOR VERIFICATION (2026-10-11): CONFIRMED, and escalated to P1.** One
> fixture exercises three dropped-store shapes at once; `tn check` is **silent** and
> **both backends lose the mutation**, so this is a wrong-answer miscompile, not a
> missing feature:
> ```text
> struct Inner { v: i32 } struct Outer { inner: Inner }
> let o = Outer { inner: Inner { v: 1 } };  o.inner.v = 42;  print(`outer=${o.inner.v}`);  → outer=1
> let a: [i32; 3] = [1, 2, 3];               a[1] = 99;      print(`arr=...`);            → arr=1 2 3
> let t = (1, 2);                            t.0 = 7;        print(`tuple=...`);         → tuple=1 2
> ```
> The checker accepts all three, no diagnostic is emitted on either backend, and the
> program prints the pre-assignment values. A silently dropped mutation is the
> highest-severity class in a compiler, so the review's P2 is raised: this belongs at
> the head of the work queue, ahead of every other finding in this document. (The
> review's proposed direction — represent the store, and emit `E0402` for shapes that
> remain unrepresentable — is the right one; the diagnostic half alone would already
> restore user-visible correctness.)

The `Field` arm accepts a store only when `base.as_ref()` is `HirExpr::Local` (1390); every other base falls to `store_field_through_storage(base, …)`, which returns `false` at 1071–1073 unless the base is `Global`/`Static` — and it returns *before* `self.lower_operand(value, true)` at 1090. So `x.a.b = v` emits nothing at all: no store, and the RHS's side effects are lost too. The representation for the fix already exists (`Rvalue::MoveField { path: Vec<DefId> }`, `data.rs:172`; `AccessRef { path }`, 655), so only a path-carrying store statement is missing. No `.tn` test covers a two-level field store. Fix: add a path to `Stmt::StoreField` (or a `StoreFieldPath`), and emit `E0402` for the shapes that remain unrepresentable instead of returning `false` silently.

**[P2] `lower_stmt` and `lower_expr` silently discard `Index`/`TupleField`/other assignment targets — crates/mir/src/lower.rs:1417-1421**

The `Index` arm lowers the value and drops the store (1417–1420, comment: "Indexed stores are not yet represented in MIR"); `_ => {}` at 1421 drops the whole statement, value included. The expression form (4127–4160) repeats the same four shapes and, for an unmatched target, emits nothing at all — diverging from the statement form, which at least preserves RHS side effects. Reachable cases: `a[i] = v` on a fixed array (HIR's `index_store` at `hir/src/lower.rs:3367-3373` routes only `Slice`/`RawColumn`; `TyKind::Array` is accepted by the checker at `ty/check.rs:13571-13614`) and `t.0 = v` (`Expr::TupleField`, `hir/src/lower.rs:4874-4881`). Note the sibling claim that a *tuple-typed `x[i]`* is dropped also holds here, but it is unreachable: `check_index` rejects tuple indexing with E0302 (`ty/check.rs:13629-13635`), so `t[0]` never reaches MIR. Fix: route `Array` bases through `Rvalue::IndexSet` (bounds-checked in both backends already) and add a tuple-element store, or emit E0402 for the rest.

**[P2] `walk::stmt_operands` omits `GlobalStore`/`StaticStore` operands, hiding moves from two analyses — crates/mir/src/walk.rs:244-250**

The module doc (3–4) names `walk` "the single owner of 'which operands does this rvalue/statement reference?'" and `PROJECT_STRUCTURE.md:87` makes it a layering rule, but `Stmt::GlobalStore { value, .. }` and `Stmt::StaticStore { value, .. }` fall into `_ => Vec::new()`. Because `is_copy` always returns `false` (lower.rs:1934–1942), `lower_operand(value, true)` at lower.rs:1405/1413 yields `Operand::Move(local)` for any non-const RHS, so these statements routinely carry a `Move`. `mir_access.rs:860-864` uses the walker to detect moves for E1103 (move during access) and `mir_drops.rs:318-322` uses it to clear drop flags; both therefore miss `g = move x`. Consequence: a local moved into a global keeps its drop flag set, so `DropIfFlag` runs drop glue on a moved-from value. Fix: add the two arms (four lines) and delete the compensating direct read at `analyses/mir_liveness.rs:188-191`.

**[P2] The verifier's drop checks are unreachable in the delivered pipeline — crates/mir/src/verify.rs:139-165**

`verify` runs *after* `mir_drops::elaborate` (`pipeline.rs:1042` then `1053-1057`), and `elaborate` never emits `Stmt::Drop`: it emits one `Stmt::DropIfFlag { local, flag }` per return terminator (`analyses/mir_drops.rs:397-411`). `Stmt::Drop(local)` is constructed only in unit-test fixtures (`mir_drops.rs:657-687`, `lib.rs:191-193`). So E0606 ("dropped more than once") and E0607 ("dropped but never initialized") can only fire on hand-built bodies; the flag locals that `elaborate` adds (`mir_drops.rs:355-364`) are assigned at entry, so E0607 never fires on them either. `verify` does check `DropIfFlag` locals for existence (84–91), which is the only live check. Fix: extend the duplicate-drop accounting to `DropIfFlag` (counting per `(local, flag)` pair), and treat an `Alloc`/`ResolveStorage`/`StorageLive` as a definition for the "initialized" set.

**[P2] `mir::verify` implements none of the spec's own invariants and emits none of the spec's diagnostics — crates/mir/src/verify.rs:10-167**

Measured against phase-06 §6/§7: §6.2 (projection type consistency) — no type check exists anywhere in the crate; §6.1 (local declared once, `StorageLive` before use) — unverifiable, markers never emitted; §6.3 (`Move` only on non-`copy` locals) — impossible, `is_copy` is a constant `false` (lower.rs:1934–1942) so every consumed local is a `Move`; §6.4 (`AccessId` ↔ exactly one `AccessDecl`) — `verify` never touches `body.access`, though `next_access` (1044–1045) is sequential so duplicates cannot occur; §6.5 (`Alloc` places are locals) — `Alloc` never emitted; §6.7 (no `Infer` type) — `rg Infer crates/mir/src` is empty and nothing checks it. Of the spec's four codes, E0602 (duplicate access id), E0603 (malformed aggregate/arity) and E9001 (invalid MIR ICE) have **no emitter in the workspace**, and E0601 is reused with a different meaning ("entry/branch out of range", 34/116) than the spec's "projection type mismatch". The three codes actually emitted (E0605/E0606/E0607) are orphans absent from the phase-06 table. Fix: pick a lane — either implement the §6.2 type check and emit E0602/E0603/E9001, or amend the phase document to describe the checks that exist (spec change, per `AGENTS.md`). Today the pipeline gate is weaker than the banner claims.

**[P2] `BodyKey`'s stability claim is not implemented — crates/mir/src/lower.rs:4509-4515 and :248**

`substs_fingerprint` hashes `format!("{substs:?}")` with `DefaultHasher`. `GenericArgs { types: Vec<TyId>, consts: ConstSubsts }` (`ty/kind.rs:62-65`) and `ConstTerm::SizeOf(TyId)`/`AlignOf(TyId)` (`ty/const_generic.rs:64-67`) render as interning **indices**, which are session-local allocation numbers — the exact category `docs/PROJECT_STRUCTURE.md:44-46` and `data.rs:906-909` forbid in a cache key. Closures are worse: the key is `format!("closure::{}", closure.id)` (248) where `closure.id` is an allocation counter from `hir::lower` (`hir/src/lower.rs:546-547`). Practical impact is hit-rate, not soundness: `link::cache::unit_key` also folds in `program_fp` (`pipeline.rs:1260-1271`), a hash of every source file, so a genuine instantiation change can never collide; but any edit that shifts `TyId` allocation renumbers *every* generic instance's key, and adding an unrelated closure renumbers *every* closure's, which is precisely the "stable across edits elsewhere" property `data.rs:906` advertises. The test `body_keys_are_stable_across_lower_runs` (`data.rs:1034-1040`) only compares two lowerings of identical text in one process, so it does not exercise the claimed property. Fix: fingerprint a canonical spelling (def path + const value), not `Debug` of interning ids, and key closures by their enclosing def path plus an ordinal within it.

**[P2] `--emit-mir` prints session-local indices, so it is unusable as a snapshot oracle — crates/mir/src/dump.rs:11 and :13-16**

`dump` emits `fn {}` with `body.owner.0` (the `DefId` allocation index) and `local {} {}: {}` with `local.ty.0` (the `TyId` interning index). Phase-06 §5.8 specifies a canonical form keyed by *name* (`fn <name>(<args>)`, `%x`), §9 DoD 5 requires `--emit-mir` to be deterministic, and §8's test plan is built on snapshots of exactly these shapes (assignment, field assignment, call, if/else, return). Output is deterministic for identical input, but it is not *canonical*: any edit that renumbers `DefId`/`TyId` changes every line, so no `.expected` sidecar can exist and none does (the only `--emit-mir` assertions in the repo are two substring matches: `driver/tests/mir_markers.rs:52` and `driver/tests/codegen.rs:5702-5706`). Additionally the `access` section prints `access.local` rather than `access.id` (18–23), and `Rvalue::Range` prints the bare word `Range` (475) with no operands. Fix: print `body.name`/`defs.get(body.owner).name` and the source-level type name, then add one `.expected` fixture per phase-06 §8 row.

**[P2] A value-producing `if` is unrepresentable, and both lowering paths silently drop it — crates/mir/src/lower.rs:1427-1454 and :4162-4170**

`lower_expr`'s `Block` arm handles `tail: Some(tail)` (4164–4165), so MIR is written for a value-producing block. But `Terminator` carries no value operand (`Branch { cond, then_block, else_block }`, `data.rs:856-860`) — there is no phi, no join temporary, and no block argument mechanism — so `HirStmt::If` (1427–1454) creates then/else/join blocks and assigns **no result local in either branch**. Independently verified: `hir` never produces `tail: Some` (`rg "tail: Some" crates/hir/src` → 0 matches; `hir/src/lower.rs:3292`, `3310` set `tail: None`; `3484` comments "HIR blocks do not carry a tail"), and the checker unifies branch types for the value form (`ty/check.rs:6909-6927`). So today the path is unreachable and the question is latent; if `hir` is fixed to emit `tail: Some` (hir.md Finding 1), MIR will silently produce `Const::Unit` rather than the value. Fix: decide the join representation (a per-branch `Assign` into a shared join temp, mirroring `lower_short_circuit` at 4214–4262, which already solves exactly this problem for `&&`/`||`) before HIR's `if`-as-expression is fixed, and record it as a phase-06 decision rather than letting the two crates disagree.

**[P3] Eight `Stmt` variants and `Stmt::SetDiscriminant` are dead vocabulary — crates/mir/src/data.rs:833-851**

`StorageLive`, `StorageDead`, `ReadAccess`, `WriteAccess`, `EndAccess`, `Alloc`, `ResolveStorage` and `Nop` have no constructor anywhere in `crates/`, and `SetDiscriminant` (phase-06 §3, needed for enum assignment) does not exist at all — enum writes go through `Rvalue::EnumCtor` + `HasVariant`. Each dead variant is maintained in `verify.rs:70-101`, `dump.rs:66-91` and four analyses walkers. `walk::operands` (253) is a public alias with zero callers in the workspace. Fix: either delete the dead variants (a spec change, since phase-06 §3 lists them) or add a `#[cfg(test)]`-only note in `data.rs` marking which variants the current pipeline produces, so the next reader does not mistake the enum for the reachable vocabulary. Do not delete without the CHANGELOG entry — the phase document is frozen.

**[P3] `is_copy` is a constant `false`, making `Operand::Move` the default transport — crates/mir/src/lower.rs:1934-1942**

The function ignores its argument and returns `false`, with a comment saying the ownership analysis is authoritative and treats a `Move` of a `Copy` local as a copy. That is a coherent design (and `codegen-c`/`codegen-llvm` both match `Copy(l) | Move(l)` identically), but it has two costs: phase-06 §6 invariant 3 is violated by construction and unverifiable, and `--emit-mir` shows `move %l` for `let y = x;` on an `i32`, which makes dumps misleading for anyone reasoning about ownership. `is_copy_ty` (1949–1995) implements the real rule but is only consulted for rvalue temps. Fix: none required for correctness; record the deviation in phase-06 as INVARIANT-3-AMENDED so the spec stops asserting a property the IR cannot have.

**[P3] `lower_fn`/`lower_closure` take 16 parameters each and are near-identical — crates/mir/src/lower.rs:302-318 and :389-401**

Both carry `#[allow(clippy::too_many_arguments)]` and duplicate ~85 lines of `FnBuilder` construction and body lowering (320–349 vs 411–440, 350–364 vs 441–454, 372–386 vs 462–476). ENG-3.5 (≤5–7 parameters) is exceeded 2.3×. `FnBuilder` already exists and holds 26 fields, so the free functions should take a small `LowerCtx` (or `&mut FnBuilder` plus the per-body inputs) and share one `fn lower_body(...) -> MirBody`. One latent divergence is already visible: `lower_closure` stores `ret: closure.body.ret` **unsubstituted** (469) while `lower_fn` substitutes at 370 — harmless today because closures are lowered with an empty `subst` (431), but a trap for whoever monomorphizes closures next.

## 5. Spec conformance

**Governing phases:**

| Phase | Status | Notes |
|---|---|---|
| `phase-06-mir.md` rev 3 (frozen) | **Partial** | See per-rule table below. |
| `phase-05-cfg.md` rev 4 (frozen) | Conforms, devolved | Block/terminator shapes live in `data.rs`; analyses re-derive successors. |
| `phase-09/10/11` (Done) | Conforms except marker model | Access regions and drop flags are derived from liveness + `body.access`, not from `ReadAccess`/`EndAccess`/`StorageDead` statements. |
| `phase-16` (drop glue) | Conforms at the `mir` boundary | `Mir::destructor_glue` (data.rs:937) is the contract; the consumption bug is Finding 3's. |
| `phase-46-patterns-enums.md` rev 18 (frozen, Partial) | Conforms for `mir`'s share | `EnumCtor`, `HasVariant`, `Payload`, `VariantRef::User` all present; patterns are lowered in `hir`, `mir` only emits payload extraction (`extract_payload`, 4271–4324) and the phase-28 move forms. |
| `phase-54-fixed-arrays-const-generics.md` rev 5 (Partial) | Conforms | Const substitution through the call signature and per-node instance keys is real: `const_subst` (217–224), `subst_ty` (795–806), `call_name`'s const terms (836–845), `try_index_move`'s `Rvalue::MoveIndex` (1764–1822), `HirStmt::When`'s `eval_hir_predicate` (1563–1577). The `Array`-element *store* gap is Finding 2, not a const-generics gap. |
| `phase-22` (transitive monomorphization) | Conforms | Fixed point at 147–290 with `missing` at 266–277. |
| `phase-45` (program storage) | Conforms | `GlobalLoad`/`GlobalStore`/`StaticLoad`/`StaticStore`/`StorageAddr` + `read_spans` (515) are consistent and are the crate's best-integrated area. |

**Phase-06 §6 invariants:**

| # | Invariant | Verdict |
|---|---|---|
| 1 | Local declared once, `StorageLive` before use | Vacuous — no `StorageLive` is emitted; nothing to check. |
| 2 | Projections type-consistent | **Not checked.** No type check exists in `verify` or in lowering. |
| 3 | `Move` only on non-`copy` locals | **Violated by construction** (`is_copy` ≡ `false`, lower.rs:1934–1942); unverifiable. |
| 4 | `AccessId` ↔ exactly one `AccessDecl`; duplicates are errors | Holds by construction (sequential `next_access`) but is **not checked**; `verify` never opens `body.access`. |
| 5 | `Alloc` places are locals | Vacuous — `Alloc` never emitted. |
| 6 | `Switch` cases unique | N/A — no `Switch` terminator; `match` is an `if`-chain from `hir`. (Phase-06 rev 2's header claims a `SwitchInt` lowering; no `Switch`/`SwitchInt` string exists in `crates/mir` — recorded as stale banner prose at `docs/audit/phase-06.md:71`.) |
| 7 | No `Infer` type in MIR | **Not checked**, but holds by construction (`ty::check` guarantees non-`Infer` before MIR runs). |

**Phase-06 §4 postconditions:** 1 (every `Place` has a derivable type) — not checked;
2 (read between `StorageLive`/`StorageDead`) — vacuous; 3 (≤1 `EndAccess` per
`AccessId`, verifier flags duplicates) — vacuous, and E0602 has no emitter.
**§9 DoD:** 1 (MIR for every HIR body) — met; 2 (stable printer) — not canonical
(Finding 7); 3 (verifier passes on the corpus) — trivially true given Findings 4/5;
4 (consistent types, no `Infer`) — not checked; 5 (`--emit-mir` deterministic) — met
for identical input but not canonical.

## 6. Test coverage

**In-crate unit tests: 15.** `lib.rs` 10, `data.rs` 4, `test_support.rs` 1. **Zero** in
`lower.rs` (4,515 lines), `verify.rs`, `dump.rs`, `walk.rs`.

| Test | File:line | What it locks |
|---|---|---|
| `lowers_arithmetic` | lib.rs:67 | one function, one binary op → 1 body |
| `if_creates_branch` | lib.rs:74 | `Terminator::Branch` appears |
| `records_access_metadata` | lib.rs:83 | `body.access.len() == 1` for a `read` binding |
| `if_let_is_total` | lib.rs:93 | no lowering error for `if let` |
| `template_is_total` | lib.rs:102 | no lowering error for a template |
| `verify_accepts_well_formed` | lib.rs:148 | a clean body produces no diagnostics |
| `verify_rejects_entry_out_of_range` | lib.rs:160 | E0601 |
| `verify_rejects_unknown_local` | lib.rs:169 | E0605 |
| `verify_rejects_bad_successor` | lib.rs:178 | E0601 |
| `verify_rejects_double_drop_and_uninit_drop` | lib.rs:187 | E0606 + E0607 (both unreachable in the real pipeline — Finding 4) |
| `body_key_distinguishes_path_and_substs` | data.rs:999 | key equality/inequality |
| `global_physical_identity_separates_compilation_instances` | data.rs:1006 | HOST `tn_g7` vs TARGET symbol |
| `static_symbols_carry_the_compilation_instance_axis` | data.rs:1021 | `tn_ls_<owner>_<def>` |
| `body_keys_are_stable_across_lower_runs` | data.rs:1035 | two lowerings of identical text agree |
| `sample_body_is_well_formed` | test_support.rs:53 | the fixture verifies clean |

The `lib.rs` tests drive the entire frontend through `build` (39–64), so they are
end-to-end and slow-ish but shallow: each asserts a *count* or an *absence of
errors*, never a MIR shape. There is no golden/snapshot fixture anywhere for
`--emit-mir` (phase-06 §8's snapshot rows are unmet), and the only end-to-end MIR
assertions in the repo are two substring matches: `driver/tests/mir_markers.rs:52`
(`CancelCheck` count) and `driver/tests/codegen.rs:5702-5706` (`relocate(` and
`, move %`).

**Important behaviour with no test at any level:**

1. **Every dropped assignment target** (Findings 1–2): nested field, fixed-array index, tuple element — no `.tn` fixture, no unit test, no compile-fail case.
2. **`walk::stmt_operands`'s coverage** — no test enumerates the statements it returns operands for, so the `GlobalStore` gap (Finding 3) is invisible.
3. **The monomorphization fixed point** — no test that a transitively-discovered instance (`inner<T>` inside a generic body, Phase 22) gets a body, or that `instance_names`/`destructor_glue` agree.
4. **`dump` determinism/shape** — zero tests in `dump.rs`; nothing pins the format, so the printer can be edited freely and no snapshot will notice.
5. **`BodyKey` stability under edit** — the test lowerings identical text; no test that unrelated edits preserve a key (Finding 6).
6. **`Mir::default_method_body` / `entry_body`** (`data.rs:946-968`) — heuristics (`locals.first()` type test; `defs.get(owner).name == "main"`) with no direct test; a body whose first local is not the receiver would silently select the wrong default body.

## 7. Risks and technical debt

| # | Risk | Trigger / owner per docs |
|---|---|---|
| 1 | `lower.rs` at 4,515 lines with a 2,168-line `lower_expr` and zero tests is the crate's dominant auditability risk; ENG-3.6 (500–800 lines merits cohesion review) and ENG-3.4 (~50–80 lines per fn) are exceeded by 5.6× and 27× respectively, and ENG-3.7 means no tooling flags it. The six seams in §3.4 are free extractions. | Unassigned. |
| 2 | The verifier is the codegen gate and checks only structural existence. Nothing verifies projection types, `Move` legality, access-id identity, or drop correctness on the *delivered* statement form — so "invalid MIR never reaches codegen" rests on the frontend's type checker plus `mir_drops`/`mir_ownership`, not on `verify`. | Recorded in `docs/audit/phase-06.md:93`. |
| 3 | 8 of 23 `Stmt` variants are dead, so the IR overstates what the pipeline produces and every walker maintains unreachable arms. | `docs/audit/phase-06.md:94` (spec-defect). |
| 4 | Three silently-dropped assignment shapes are reachable from accepted source with no diagnostic (Findings 1–2). | Unassigned; `docs/audit/phase-06.md:92` rates it high. |
| 5 | `BodyKey`'s `substs_fp` and closure keys derive from session-local indices, so the incremental cache's per-body keys churn on unrelated edits (hit-rate loss, not miscompilation, given `program_fp`). | `docs/PROJECT_STRUCTURE.md:44-46` is the violated invariant. |
| 6 | `--emit-mir` is not canonical, so the phase-06 §8 snapshot plan cannot be executed as written. | `docs/audit/phase-06.md:96`. |
| 7 | `MirBody.read_spans` is a `HashMap` in the public model (`data.rs:928`); the one consumer that iterates it sorts afterwards (`codegen-llvm/debug.rs:210`) — correct today, fragile by luck. | Pre-existing. |
| 8 | `Terminator` cannot carry a value, so any future value-producing control flow (`if`-as-value, `match`-as-value) needs a join-temp decision that no document owns. | Phase-06 §12 open decisions. |

## 8. Recommendations

1. **[P2, smallest] Close the assignment-target hole with a diagnostic, not silence.** `crates/mir/src/lower.rs:1389-1421` and `4127-4160`: add the two missing target arms that are representable (`Array`/`Vector` base → `Rvalue::IndexSet`, which both backends already bounds-check; nested field → a path-carrying `StoreField`) and emit `E0402` for the rest, matching the phase-06 §5.4 intent and the `hir` review's recommendation 1. ~20 lines, no data-model change for the `IndexSet` route, and it converts three silent wrong answers into either correct code or a visible error.
2. **[P2] Fix `walk::stmt_operands` and delete the compensating copy.** `crates/mir/src/walk.rs:244-250`: add `Stmt::GlobalStore { value, .. } | Stmt::StaticStore { value, .. } => vec![value]`, then remove the direct read at `analyses/src/mir_liveness.rs:188-191`. Four lines; closes a missed-move path in `mir_drops` (drop flag not cleared → drop glue on a moved-from value) and in `mir_access` (E1103 missed). Add one unit test in `walk.rs` enumerating a statement of every variant.
3. **[P2] Make the verifier check what the delivered MIR actually contains.** `crates/mir/src/verify.rs:139-165`: count `DropIfFlag` per `(local, flag)` for the duplicate-drop rule and treat `StorageLive`/`Alloc`/`ResolveStorage` as definitions; then either implement the phase-06 §6.2 projection-type check or amend the phase document (CHANGELOG + rev bump per `AGENTS.md`). Until one of the two happens, the pipeline's structural gate should not be described as more than an existence check.
4. **[P2] Replace `substs_fingerprint` and the closure key with canonical spellings.** `crates/mir/src/lower.rs:4509-4515` and `:248`: hash `def_path(defs, …)` + each `ConstTerm::Value` rather than `format!("{substs:?}")`, and key closures by enclosing def path plus ordinal. Add the test that is missing (`data.rs:1034`): lower two programs that differ only *before* a generic function and assert the generic instance's `BodyKey` is unchanged.
5. **[P2, largest] Extract `lower_conversions.rs`, `lower_moves.rs` and `lower_predicates.rs`.** 748 + ~270 + 125 lines with no cross-dependencies beyond `self` (see §3.4), all three currently untested; the extraction gives each a `#[cfg(test)]` home. Reassess the rest only after — `lower_expr`'s call/aggregate/parallel arms are genuinely `FnBuilder`-state-coupled and splitting them per node would be churn (ENG-3.0).
