# Phase 54 — generic-args migration design (type identity carries const arguments)

Status: design note for review. Basis: the frozen Phase 54 spec
(`docs/plans/phase-54-fixed-arrays-const-generics.md`) §2.3 item 5 and §5's cross-phase
obligation ("Phase 22 — admit const substitutions into type/monomorphization identity"); the
implementation draft §8/§9. This note proposes the migration only; it changes no frozen rule by
itself (the Phase 22 revision is a **separate** spec change recorded when the migration lands).

## 1. Problem

A generic application's identity is `def + type substs` today:

- `TyKind::Struct(def, substs: Vec<TyId>)`, `TyKind::Enum(def, substs)`,
  `TyKind::Class(def, substs)`, `TyKind::Interface(def, substs)` — const arguments have nowhere
  to live, so `Array<T, 3>` and `Array<T, 4>` would be the *same* type. That violates §2.1
  item 1 ("`Array<T, 3>` MUST NOT equal `Array<T, 4>`").
- The instance registry (`ty::tables`: `StructInstance`, `push_struct_instance`,
  `record_instance`, `register_new_instances`) dedups on the same `def + type substs`.

A registry-only fix (keep `TyKind` as-is, stash const args elsewhere) is **unsound**: type
*equality* would not see `N`, so the aliasing would remain in the checker itself. The const
channel must be part of `TyKind`.

## 2. Approach — one `GenericArgs` value per application

Introduce, in `ty::kind`:

```rust
pub struct GenericArgs {
    pub types: Vec<TyId>,      // today's `substs`
    pub consts: ConstSubsts,   // ty::const_generic::ConstSubsts
}
```

and change the four variants to carry it:

```rust
TyKind::Struct(def, GenericArgs) | Enum | Class | Interface
```

Rationale: one wrapper keeps "type args and const args travel together" true by construction,
so no call site can add a const argument without it being part of identity. It also makes the
`MonoInstanceId` (§3) a straight projection of the variant.

Rejected alternative: add a third tuple field (`Struct(def, Vec<TyId>, ConstSubsts)`). It is the
same edit volume but leaves the two lists independently constructible and easy to desync.

## 3. Identity key

`ty::const_generic::MonoInstanceId { def, types: Vec<TyId>, consts: ConstSubsts }` (already
landed, `0d86df0`) becomes the dedup key:

- `push_struct_instance` / `record_instance` take the `MonoInstanceId` and dedup on it.
- `register_new_instances` walks the same key.
- The physical/back-end symbol continues to derive from the same key (so two instances differing
  only in `N` get distinct symbols — §2.3 item 5 / §2.9 item 3).

## 4. Substitution

`ty::cx::substitute_type` currently maps a type parameter to a `TyId`. It must also map a
**const parameter** (a `DefKind::GenericParam` whose `ast::GenericParam.const_ty` is `Some`, per
54.2) to a `ConstValue`, inside a generic application's `consts` and inside any const position
that identity depends on. This is the point where 54.2's carried kind becomes load-bearing: the
resolver marks const parameters (`res.const_params`), and substitution consults that set.

## 5. Ripple (what must change together)

- `crates/ty`: every `TyKind::Struct/Enum/Class/Interface(_, substs)` construction and match
  (check lowering, `layout`, `meta`, `tables`, `const_`); `substitute_type`; the registry.
- `crates/hir` / `crates/mir`: generic-application lowering and monomorphization carry the args.
- `crates/codegen-c` / `codegen-llvm`: instance symbol naming / metadata read the const args
  (no new *surface*, but symbols must not collide across `N`).
- `crates/ast`/`parser`: nothing new here — 54.2 already parses `const N: usize`.

## 6. Sequencing (each step keeps the workspace green)

1. **Pure refactor:** introduce `GenericArgs` with `consts` always empty, and mechanically change
   the four variants and their sites. No behavior change; the full gate must stay green.
2. **Const channel:** make `consts` populated by the resolver/checker for a `const N: usize`
   parameter used as a length (`Array<T, N>`); key the registry on `MonoInstanceId`. Unit-test
   that two `N` values produce two instances.
3. **Acceptance (§27):** a generic `f<T, const N: usize>` instantiated at two `N` values creates
   two concrete instances (observable via `--emit-mir`/`--explain-*` or emitted symbols).
4. **Diagnostics (54.5):** E5401/E5402/E5406/E5407 at the argument boundary.

## 7. Open questions for review

1. **Step 1 shape.** Is a one-shot mechanical refactor of the four `TyKind` variants acceptable
   as a single commit, or should it be crate-by-crate (`ty` first, then consumers)?
2. **`GenericArgs` vs a named `Substs`.** Is `GenericArgs` the right name/place in `ty::kind`
   (next to `TyKind`), or does the project prefer a dedicated module?
3. **Interface/class substs.** `TyKind::Interface`/`Class` currently reuse the struct path for
   arguments; confirm they should carry the same `GenericArgs` (they should, for one identity
   rule).
4. **Evaluation boundary.** Step 2 needs a const *expression* (e.g. `N + 1`) evaluated to a
   `ConstValue`; the frozen `ty::const_generic::normalize` covers the algebra — confirm it is the
   intended evaluator (no second evaluator, per §2.3 item 1).

## 8. Test plan

- `ty` unit tests: `MonoInstanceId` dedup; `GenericArgs` equality including a differing `consts`.
- Registry: two `N` values → two `StructInstance`s; equal canonical `N` → one.
- Directive/gate: full `.tn` suite stays 935/935 after step 1 (pure refactor); the §27 acceptance
  fixture after step 3; `cargo fmt` + `clippy -D warnings` clean each step.
