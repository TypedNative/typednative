# Crate review — `ty`

## 1. Scope and metrics

`crates/ty/` is the type-system crate of the compiler: interning, the item-level
type tables, the checker, const-eval, layout, metadata and ABI validation.
Measured with `Get-Content … .Count` (all files under `crates/ty/`):

| File | Lines | Role |
|---|---:|---|
| `src/lib.rs` | 53 | Module list + the crate's public re-export surface (54 `meta::*` items, 14 `layout::*`, 23 `tables::*`, …) |
| `src/kind.rs` | 238 | `TyId`, `TyKind` (39 variants), `FnSig`/`FunctionAbi`, `GenericArgs`, `ExternFn`/`ExternGlobal`, swizzle + pack access codes |
| `src/cx.rs` | 868 | `TyCtx`: interner arena (`kinds: Vec<TyKind>` + `interned: HashMap`), inference-var states, `unify`/`resolve`/`default_numeric`, `substitute_type`, `canonicalize_type`, `materialize_type_consts` |
| `src/tables.rs` | 1002 | `TypeTables` (83 `HashMap`/`HashSet` fields), `CheckResult`, `StructInstance`, interface/class/vtable helpers, `is_copy`, the instance registry (`push_struct_instance`/`record_instance`/`register_new_instances`) |
| `src/check.rs` | 17,971 | The checker: ~14,014 implementation lines + a 1,957-line `#[cfg(test)]` module (89 tests) |
| `src/const_.rs` | 167 | `ConstVal` (folded compile-time values), `ConstIneligible`, `fixed_address_of`, `const_eligible_of` |
| `src/const_generic.rs` | 426 | Phase 54 const core: `ConstValue`/`ConstTerm`, `normalize`, canonical equality, `ConstSubsts`, `MonoInstanceId` (11 unit tests) |
| `src/layout.rs` | 589 | `size_align`/`align_of`, aggregate and enum layout, `is_concrete`, row-major matrix dims, `type_guid_of` |
| `src/meta.rs` | 1,372 | `MetaField`/`MetaResult`, `T.*` property mapping, `type_copyable`, `type_properties`, `derive_relocation`, `derive_thread_properties`, `needs_drop`, `requires_traced_storage`, `typeinfo_flags`, field/attr/interface introspection, `type_name` |
| `src/abi.rs` | 822 | Phase 49A: target profiles, `direct_compatible`/`native_direct` allow-lists, `@symbol` extraction, extern fn/global and `@repr(C)` record validation |
| **Total** | **23,508** | 10 files, 9 modules + `lib.rs` |

**Documentation gap (recorded as instructed).**
`docs/PROJECT_STRUCTURE.md:39` describes `ty` as "`lib.rs`, `kind.rs`, `cx.rs`,
`tables.rs`, `check.rs`, `const_.rs`, `layout.rs`, `meta.rs`" — 7 modules plus
`lib.rs`. It **omits `abi.rs` and `const_generic.rs`** (822 + 426 = 1,248 lines,
5.3% of the crate). The "Owns" column also stops at "reflection metadata": it
names neither Phase 49 ABI/layout validation (`abi.rs`) nor the canonical
const-value model that Phase 54 §2.3 makes part of generic identity
(`const_generic.rs`). `src/lib.rs:7` is stale in the same direction: it says the
crate "Follows `docs/plans/phase-03-type-system.md`", while the crate now carries
Phase 22, 35–38, 45–50, 51 and 54 behaviour.

## 2. Responsibility and API surface

**What the rest of the compiler consumes** (all re-exported from `lib.rs`):

- `check` / `check_with` / `check_configured` → `CheckResult { cx, tables, types,
  errors, call_substs, instances, struct_instances, method_calls, … }`. The
  driver calls `ty::check_configured`; the unit tests call `ty::check`.
- `TyCtx` + `TyId`/`TyKind` — the type identity every later stage keys on. The
  backends receive `&ty::TyCtx` and `&ty::TypeTables` inside their narrow
  `BackendInputs` records (`codegen-llvm/src/lib.rs:31-44` explicitly notes
  "`CheckResult` itself no longer crosses the backend boundary"), so `ty` respects
  the layer-1 rule in `docs/PROJECT_STRUCTURE.md` §Layering.
- `layout::{size_align, align_of, check_size_align, is_concrete, enum_layout,
  enum_payload_tys, enum_repr, type_guid_of}` — the single layout owner
  (phase-22 §5.2; phase-32 `layout_of`).
- `meta::*` — `type_fields_of`, `type_copyable_of`, `derive_relocation_of`,
  `derive_thread_properties_of`, `needs_drop_of`, `typeinfo_flags_of`,
  `requires_traced_storage_of`, `type_attrs_of`, `type_attr_args_of`,
  `type_name`, `property_of`, `meta_field_of`, `enum_variant_count`, … each with a
  `*_of` raw-parts twin so codegen/MIR can call them without a `CheckResult`.
- `tables::{find_field, find_concrete_method_in, implements_interface,
  interface_closure, is_subclass, is_copy, builtin_type_def,
  register_new_instances, push_struct_instance}`.
- `const_::{ConstVal, fixed_address_of, const_eligible_of,
  const_ineligible_reason_of}` and `const_generic::{ConstTerm, ConstSubsts,
  normalize, as_value/as_usize, materialize_const_term, MonoInstanceId}`.
- `abi::{direct_compatible, native_direct, validate_extern_fn,
  validate_extern_global, validate_repr_c_record, TargetProfile}`.

**Canonical ownership it holds:** type interning and identity (`TyCtx::mk`),
inference-variable binding, the type tables and their instance registries,
checking and diagnostics, const-eval (`ConstVal` + `meta function` execution),
layout/size/align, structural/relocation/thread property derivation, and FFI
direct-value classification.

**Boundaries it respects:** `Cargo.toml` depends only on `span`, `symbol`,
`diag`, `ast`, `resolve` — no `hir`/`mir`/`analyses`/backend edge, so the
foundation→frontend→middle ordering holds and no cycle exists (ENG-2.2, ENG-3.8).
No `ast`/`hir` value is re-exported to backends. `ty` does not write files, spawn
processes or render diagnostics (rendering stays in `driver/src/main.rs`).

**Boundaries it stretches:**

1. `ty` exposes `TyCtx::type_count`/`TyCtx::type_at` (`crates/ty/src/cx.rs:75-82`)
   so `tables::register_new_instances` can walk "types interned at or after index
   N". That makes the append-only `kinds` arena a cross-crate protocol: any phase
   that interns substituted types after the checker's closure (MIR lowering does)
   must call `register_new_instances` or the aggregate registry silently misses
   instances (the exact G19/G20 defect class phase-22 rev 4 records).
2. `TypeTables` is a public struct with 83 `pub` fields and `CheckResult` has 30
   `pub` fields. `ty` cannot change any of them without touching every consumer,
   so the "canonical owner" is also a wide, unversioned ABI.
3. `abi.rs` is `ty`'s only module that reasons about *targets*; it deliberately
   duplicates `pkg::native::TargetAbi` because `ty` cannot depend on the
   build/packaging crate (`abi.rs:76-78`). A second, smaller target classification
   therefore exists (ENG-2.1 tension, justified in the comment).

## 3. Architecture and design assessment

**Data structures and invariants.** Interning is textbook-adjacent: `TyCtx::mk`
interns children implicitly (they are already `TyId`s) and returns the existing
id on structural hit, so `a == b` iff structurally identical — phase-03 §3's
equivalence rule. The 14 primitives are pre-interned in `TyCtx::new`
(`cx.rs:31-48`).
Inference variables are a `var_states: Vec<Option<TyId>>` union-find without rank
or compression, with two side sets (`int_vars`, `float_vars`) that constrain
literal defaulting. `resolve` (`cx.rs:244-262`) walks chains with a 10 000-hop
guard rather than compressing them.

`Checker` (`check.rs:446-616`) is a 66-field god struct: core state (`cx`,
`tables`, `types`, `errors`), per-phase-47 concurrency state
(`parallel_scopes`, `structured_scopes`, `critical_guard`, `sync_ok`,
`reducers`), SIMD config (`native_lanes_f32`), Phase 54 const-eval counters, and
~20 node-keyed side tables that exist because HIR/MIR run with an immutable
`TyCtx` and cannot recompute (`pattern_payload_tys`, `slice_range_nodes`,
`range_fields`, `value_receiver_fields`, …). This is a documented pattern in the
crate (see `tables.rs:66-70`) but it means almost every feature phase adds a new
field plus a new side table, and `check_configured` (`check.rs:262-329`) must
enumerate all 66 by hand.

**Error handling.** The crate is disciplined about not panicking on user input.
The two `Option::unwrap()` calls in `check.rs` (`:2957`, `:3001`) are each
immediately preceded by an `is_none() { continue }` guard; the
`.expect("every field is present once")` at `check.rs:11668` sits behind
`if bad { return self.cx.error() }` at `:11663`, which every unknown-field,
repeated-field, missing-value and missing-field path sets. There is no `unsafe`
and only two `#[allow(clippy::too_many_arguments)]` (`check.rs:9986`,
`:14662`), the second of which carries an adjacent justification. Diagnostic codes
are consistent with `docs/IMPLEMENTATION_PLAN.md` §1.4 (E03xx/E22xx/E35xx–E54xx),
and the codes the crate emits for its own invariants are dense and specific. The
real robustness hole is not a panic but the unbounded recursion in
`layout::size_align` (finding 1).

**`check.rs` internal structure.** 17,971 lines, of which ~14,014 are
implementation. The largest functions:

| Function | Lines |
|---|---:|
| `check_call` (`check.rs:11687`) | 1,686 |
| `collect_item_types` (`check.rs:1044`) | 977 |
| `check_type_member` (`check.rs:10293`) | 836 |
| `check_stmt` (`check.rs:4848`) | 659 |
| `eval_const_expr` (`check.rs:9238`) | 409 |
| `check_expr_inner` (`check.rs:6642`) | 353 |
| `check_pattern` (`check.rs:6149`) | 323 |

`check_call` is a single nested dispatch: callee classification (path / type-ref /
static-extension / method / overload / bound-call / default-call / builtin) with
builtin receiver handling (`len`, `push`, `get`, `address`, `raw_read`,
`start`/`end`, …) inlined at depth 3–5 of nested `match`. `check_type_member` is
the same shape for `T.member(…)` / `member::<T>(…)`. `collect_item_types` is a
1,000-line walk that registers every declaration into `TypeTables`; the
SIMD/vec/mat family (`check_simd_builtin` 231 lines, `check_vec_math_builtin` 132,
`check_matrix_binop`, `check_vector_binop`, `check_explicit_lane_ctor`,
`check_explicit_matrix_ctor`) is four overlapping dispatch tables in the middle of
it. Duplication inside the family is real but bounded: the 40-line
`check_explicit_lane_ctor`/`check_explicit_matrix_ctor` pair (`check.rs:8137`,
`:8167`) is the same loop twice, which ENG-2.5 tolerates until a third copy
appears. The natural module boundaries are already visible in the phase
boundaries and in `CheckResult`'s field groups:

- `check/builtin.rs` — the `size_of`/`typeid`/`typeinfo`/`reflection`/`cast`/
  `raw_*`/`Ptr`/`NonNull`/`Pinned` block now inside `check_type_member`, keyed
  on `crate::abi` and `crate::meta`.
- `check/simd.rs` — the vec/mat/SIMD builtin dispatch and constructors
  (`check_simd_builtin`, `check_vec_math_builtin`, `check_*_binop`,
  `check_*_ctor`, `matrix_ctor_spec`, `vector_ctor_spec`), which need
  `native_lanes_f32` and nothing else from the checker.
- `check/extension.rs` — `check_extension_call`, `match_extension_receiver`,
  `finish_extension_method`, `check_extension_overload`,
  `check_qualified_extension_call`, `check_method_overload`
  (`check.rs:14155-15543`, ~1,400 lines of receiver-pattern matching).
- `check/storage.rs` — `eval_const_expr`, `eval_meta_call`, `exec_meta_stmt`,
  `check_local_static`, `const_fits`, `folded_*` (the Phase 42/45 const-eval
  core, ~900 lines).
- `check/parallel.rs` — the Phase 47 structured-scope/reducer/region checks.

None of these need `Checker`'s 66 fields wholesale; each needs a 3–6 field
context, which is exactly the shape that makes the split mechanical rather than a
redesign (ENG-1.4 / ENG-3.6).

## 4. Findings

`[P1]` A by-value recursive aggregate aborts the compiler instead of reporting E2201 — crates/ty/src/layout.rs:235

`aggregate_size_align` recurses into its fields with no cycle guard and no depth
cap, so `struct Node { next: Node }` (or a two-struct cycle) recurses until the
thread stack overflows — an uncatchable abort, not a diagnostic. The same file
already contains the guard the struct path lacks: `enum_layout_inner`
(`layout.rs:331-374`) keeps a `visited` stack and sets `truncated`, and both
backends consult `enum_layout_truncated` before emitting an enum
(`codegen-llvm/src/types.rs:773`). phase-22 §5.2 requires "Cycle detection: a type
that contains itself without indirection has infinite size → E2201" and §8
requires the compile-fail test. `layout.rs:325-330` acknowledges the gap in prose
("a directly recursive struct already overflows the compiler stack") without
fixing it, and `ffi-c/src/analyze.rs:126` states the invariant ("A by-value cycle
is impossible in a valid `@repr(C)` record") as if it were enforced. Fix: thread a
`visited: Vec<(DefId, Vec<TyId>)>` + depth cap through `size_align` the way
`enum_layout_inner` does, and report E2201 (see finding 5 for the code's current
occupant).

`[P1]` `type_copyable_of` reports every enum as `Copyable` without consulting payload types — crates/ty/src/meta.rs:311

`TyKind::Enum(_, _) => true` is unconditional, while every other nominal arm in
the same function recurses. An enum whose variant carries a non-copyable payload —
a struct with a destructor, a class handle — is therefore reported `Copyable`,
contradicting `meta.rs:301-306` (a destructor makes a struct non-copyable) and
`meta.rs:314` (class handles are not copyable) inside the same function.
Consequences: `T.Copyable` and `TYPEINFO_COPYABLE` (`meta.rs:1117`) are wrong;
the **E5408** gate at `check.rs:4835` uses this predicate, so
`function f(a: [E; 2]) { let s = a[0]; }` with `enum E { H(Handle) }` is accepted
instead of rejected; and `mir::lower.rs:2005-2008` (`is_language_copyable`) reads
a *copy* of the payload rather than consuming it, so both the source element and
the binding drop. `tables::is_copy` (`tables.rs:470-480`) already computes the
correct answer by walking `variant_tys`; `type_copyable_of` should call it.

`[P2]` `TyCtx::unify` ignores a fixed array's length — crates/ty/src/cx.rs:296

`(TyKind::Array(x, _), TyKind::Array(y, _)) => self.unify(x, y)` drops the
length on both sides, while the neighbouring arms compare lane counts and matrix
dimensions (`Vector` at `:298`, `Matrix` at `:299`, `AlignedPtr` at `:316`). No
consumer compensates: `expect_coerce` (`check.rs:13914-13982`) has no array arm,
and `coerce_array_literal` (`check.rs:13688`) only fixes the count for *literals*.
So `function make(): [u8; 4] { … }` passed to `function use(v: read [u8; 3])`
type-checks: `check_arg_coerced` → `expect_coerce_value` → `expect_coerce` →
`unify` succeeds, and the mismatch surfaces only as a backend error (invalid C
aggregate assignment / wrong LLVM aggregate type) or not at all. phase-54 §2.1
item 1 is a "MUST NOT equal" rule and §4 requires the ambient mismatch
diagnostic. Fix: compare the normalized lengths — equal when both are concrete,
compatible only when either side is still a symbolic
(`ConstTerm::Param`/unmaterialized) length, which is what phase-54 §2.5's
structural inference needs).

`[P2]` `size_align` fabricates and truncates sizes instead of rejecting them — crates/ty/src/layout.rs:115

The fall-through `_ => (8, 8)` (`layout.rs:115`) silently assigns 8 bytes/8-align
to `Param`, `Infer`, `Unknown` and `Error`; `array_size_align` receives
`as_usize(&n).unwrap_or(0)` (`layout.rs:66`), so an array whose length is not a
materialized value is laid out as **zero-sized**; and `n as u32`
(`layout.rs:134`) truncates a length above `u32::MAX`, while `as_usize`'s
`v as i64` (`const_generic.rs:152`) turns a length at or above 2^63 negative,
which `array_size_align` then reads as `n <= 0` → size 0. Concrete reachable
case: `where T.Size > 4` on a generic whose field is `[u8; N]` is decided from
`size_align` at `check.rs:8718` and gets 8 for the `Param` and 0 for the array —
phase-54 §2.4 says unknown or unevaluable symbolic constraints "MUST NEVER be
assumed true", and §2.9 item 1 requires overflow to be "rejected during layout".
Fix: return `Option<(u32,u32)>` (or an `E2201` diagnostic) for unresolved kinds
and for `n` outside `0..=u32::MAX`.

`[P2]` E2201 reports an unsatisfied generic bound, not the spec's infinite-size type — crates/ty/src/check.rs:15233

phase-22 §7 defines E2201 as "infinite-size (recursive) type without indirection"
and `docs/IMPLEMENTATION_PLAN.md:1363` repeats it. The crate uses E2201 for
"`X` does not satisfy the bound `Y`" at `check.rs:15233` and `:15568`, and four
`.tn` tests pin that usage (`tests/interfaces/bound_not_satisfied.tn:2`,
`tests/methods/generic_method_bound_violation.tn:27`,
`tests/methods/generic_method_primitive_bound.tn:25`,
`tests/generics/interface_bound_args_mismatch.tn:2`). Meanwhile
phase-35's own E3509 ("`where` constraint not satisfied") is emitted nowhere, and
the real infinite-size diagnostic does not exist at all (finding 1). One code now
carries two incompatible meanings across two phases, and the spec's meaning is
the unimplemented one. Fix: move the bound diagnostic to E3509 (or allocate a new
E22xx) and reserve E2201 for the cycle diagnostic.

`[P2]` A non-`bool` condition is E0301, not the spec's E0309 — crates/ty/src/check.rs:5009

`self.expect(cond_ty, bool_ty, cond.span)` funnels every non-bool condition into
`mismatch` → E0301 "mismatched types: expected `bool`, found `i32`". phase-03
§5.6 ("Any other type yields E0309"), §7's E0309 row, and DoD item 2
("`if 10 {}` and `if "hello" {}` and `if user {}` fail with E0309") plus
`docs/IMPLEMENTATION_PLAN.md:815,822` all require E0309. The divergence is
actively locked in by the unit test `non_bool_condition_reports_e0301`
(`check.rs:16437-16441`), so correcting it needs a CHANGELOG entry and an
ENG-4.4 justification rather than a code-only edit. Affected sites: `check.rs:5009`
(`if`), `:5056` (match guard), `:5066` (`while`), `:6912` (`if` expression).

`[P2]` Two owners of "is this type copyable" disagree — crates/ty/src/tables.rs:432

`tables::is_copy` and `meta::type_copyable_of` answer the same question with
different rules and different consumers: `is_copy` (used by `hir/lower.rs:821` for
closure capture and `analyses/mir_ownership.rs:137`) reads `struct_fields` — the
*declared* fields, so a generic struct is never copyable — and treats `Slice` as
not copyable (`tables.rs:490`); `type_copyable_of` reads the *substituted*
`type_fields_of` and treats `Slice` as copyable (`meta.rs:276`). For
`struct Wrap<T> { v: T }` at `Wrap<string>`: HIR decides the capture is a move,
MIR lowering (`mir/lower.rs:2007`) and both backends
(`codegen-c/body.rs:1819`, `codegen-llvm/body.rs:2816`) decide it is a copy. A
unit test (`check.rs:16022-16030`) already documents that the `Slice` half is
deliberate, and phase-54 §7 records the `Slice<T>` discrepancy with a Phase 01/54
owner — but the *generic-instance* half is not recorded anywhere and is the half
that changes lowering. Fix: one predicate parameterized on "declared fields" vs
"instance fields", with both call sites saying which they mean.

`[P2]` `push_struct_instance` applies a second, stricter concreteness filter than `is_concrete` — crates/ty/src/tables.rs:656

Before the canonical `layout::is_concrete` test, `push_struct_instance` requires
every top-level type argument to be in a hand-written whitelist
(`Bool|Int|Uint|Float|Char|Str|Unit|Struct|Class|Enum|Interface|Tuple`). Any
other concrete argument — `Distinct`, `Ptr`, `NonNull`, `Pinned`, `AlignedPtr`,
`Slice`, `Vector`, `Simd`, `Matrix`, `Mask`, `Range*`, `Func`, `PackElement`,
`PackTuple`, `TypeSet`, `RawColumn` — makes the instance unregisterable even
though `is_concrete` accepts it. So `struct Box<T> { p: Ptr<T> }` used as
`Box<Ptr<i32>>`, or `struct Holder<T> { items: [T] }` used as `Holder<[i32]>`,
registers no instance: the aggregate is named at the use site but never emitted,
which is exactly the E0701 (C) / E0803 (LLVM "cannot allocate unsized type")
failure mode phase-22 rev 4 and rev 8 record fixing for two sibling cases. Fix:
delete the whitelist and rely on `is_concrete` alone (ENG-2.4 — one canonical
predicate).

`[P2]` `TypeProperties::fixed_address` is own-attribute-only while `ConstEligible`'s is transitive — crates/ty/src/meta.rs:552

`type_properties_of` sets `fixed_address: attr("fixed_address")`
(`meta.rs:548-553`) — the type's own declaration only — so
`struct Holder { f: FixedThing }` reports `FixedAddress =
false`, `T.FixedAddress = false`, `TYPEINFO_FIXED_ADDRESS` unset. The same crate's
`const_::fixed_address_of` (`const_.rs:129-136`) is explicitly "structurally and
transitively", and `derive_relocation_inner` (`meta.rs:1041-1080`) reaches the
transitive answer through field recursion, so the same type is simultaneously
`Movable = false` (relocation) and `FixedAddress = false` (properties). Users
observing `T.FixedAddress` and the runtime `TypeInfo` flags therefore get a
different answer from `ConstEligible`/E4503 for the same declaration. Fix: set
`fixed_address` from `fixed_address_of` and `fixed_after_pin` from a parallel
transitive helper.

`[P2]` Nothing verifies the phase-03 "no `Infer` escapes a body" postcondition — crates/ty/src/check.rs:15845

`finish` calls `cx.default_numeric()` (`cx.rs:226-241`), which defaults only the
`int_vars`/`float_vars` sets. A non-numeric inference variable — for instance the
generic-argument variables `check_struct_literal` mints at `check.rs:11676` — that
never binds stays in `types`, `call_substs`, and `struct_instances` after
`canonicalize_inferred_types`, which only rewrites *bound* variables
(`cx.rs:671-673`). phase-03 §4 lists "No `Infer` variable survives a function
body" as a postcondition and §8 requires a property test walking the type table;
neither the sweep nor the test exists. Downstream stages cope by being silently
conservative (e.g. `codegen-llvm/globals.rs:309` zero-inits an `Infer`/`Param` as
`"0"`, `hir/lower.rs:1523` bails to a `ForTypeFields` node), so the failure mode
is a fabricated value rather than a diagnostic. Fix: add the sweep in `finish`
(unresolved non-numeric variable → E0306 at the recording span) and the property
test phase-03 §8 asks for.

`[P3]` Instance registries are scanned linearly — crates/ty/src/tables.rs:705

`push_struct_instance` does two `instances.iter().any(...)`/`find(...)` passes per
registration plus one per field (`tables.rs:838-840`), `finish` re-runs the same
linear scan per function instance (`check.rs:8456-8462`), and
`canonicalize_inferred_types` adds a `seen: Vec<…>` linear dedup
(`check.rs:15770`). With `n` instances the registration phase is Θ(n²) in
comparisons that each clone a `Vec<TyId>` key, which is the cost phase-22 §10
warns about under "instance explosion" (E2202, also never emitted). Fix: key the
registry on `HashMap<(DefId, Vec<TyId>, ConstSubsts), usize>` and keep a `Vec` for
the emission order.

`[P3]` `TypeMeta` query evaluation is duplicated in both backends instead of owned by `ty` — crates/ty/src/check.rs:9877

`ty` owns the `MetaField` vocabulary and the result *types*
(`check.rs:9877-9883` → `meta_field_result`), but the value computation is
re-implemented twice outside the crate: `codegen-c/src/body.rs:1699-1790` and
`codegen-llvm/src/body.rs:2685-2870` are near-identical 130–170-line matches over
`MetaField`, both falling back to `unwrap_or(MetaField::FieldCount)` on an
unknown code. That is a parallel implementation of a `ty`-owned responsibility
(ENG-2.4) with a silent default on the unmapped path (`codegen-llvm/body.rs:2685`).
Fix: add `ty::meta::evaluate(cx, tables, instances, defs, field, of, index,
arg_index, name) -> MetaValue` and have both backends call it.

`[P3]` `TyCtx` accessors fall back to `TyId(0)` (i.e. `bool`) on a missing entry — crates/ty/src/cx.rs:88

`bool_id`/`i32_id`/`u32_id`/`i64_id`/`usize_id`/`f32_id`/`f64_id`/`unit_id`/
`str_id`/`unknown_id`/`error_id` all use `lookup(…).unwrap_or(TyId(0))`
(`cx.rs:84-131`). `TyId(0)` is the first interned kind, `bool`, so a lookup
failure silently yields *bool* for `i32_id` — a wrong type rather than a crash.
`TyCtx::new` interns all 14 primitives, so the branch is dead today, but it is an
ENG-2.8 "silent default on failure" on the crate's most-used accessor, and
`kind()` (`cx.rs:62-64`) indexes `kinds` unchecked, so the two together mean an
out-of-range `TyId` is an abort with no diagnostic. Fix: have the primitives
return the ids cached in `TyCtx::new` (they are stable), and document `kind`'s
precondition as the ENG-2.7 trusted boundary it is.

`[P3]` check.rs is ~23× over the ENG-3.6 cohesion review threshold — crates/ty/src/check.rs:11687

17,971 lines in one file, with a 1,686-line function and three more above 650,
against ENG-3.6's "files of ~500–800 lines deserve a review of cohesion". The
review is in §3; the point recorded here is that the file is more than three
times the size of the other nine files combined (17,971 vs 5,537) and that the
phase-shaped seams are free of cross-references, so the split is mechanical.

## 5. Spec conformance

Governing phases and how the code matches them:

- **phase-03-type-system.md** (the crate's own `lib.rs` reference). Interning,
  bidirectional checking, `bool`-only conditions, narrowing, literal defaulting
  and the E0314 range audit are implemented as specified (the rev-13/14 G17 work
  is visible and unit-tested, e.g. `validate_integer_literal` `check.rs:7423`,
  `folded_integer_range_issue` `check.rs:9056`). Divergences: **E0309 is never
  emitted** (finding 6); `resolve` does not compress chains and `bind_var` has no
  occurs check, both required by §5.2 (§8's "unit | occurs check; unification
  symmetric; interning identity" tests do not exist); §4's "no `Infer` survives"
  postcondition is unverified (finding 10); §7's E0305 (assignment to an
  immutable binding) is dead code because the language has no `mut` spelling.
  Also unemitted anywhere in the workspace: E0308 (pattern/scrutinee mismatch,
  superseded by E0208/E0302/E0307), E0310 (invalid range bounds) and E0312
  (`break`/`continue` outside a loop) — phase-05-cfg.md:170 proposes E0503 for
  the last one and it does not exist either, so a top-level `break` reaches MIR
  lowering undiagnosed (a cross-crate gap, not `ty`-only). The parser does own
  the one §5.4 code that is emitted: `parser/src/expr.rs:617` reports E0315 for a
  bare `try` with no `else`.
- **phase-22-generics-monomorphized.md**. Monomorphization, canonical
  substitutions (rev 2), the G20 concreteness rule and the rev-4 metadata-seeding
  rule are implemented as specified, and `is_concrete` is the single shared
  predicate the spec asks for. Divergences: §5.2's `Param(_) → E2201` and §7's
  E2201 = infinite-size type are not implemented (E2201 is used for bounds,
  finding 5); §7's E2202 (instance-explosion warning) and E2203 are emitted
  nowhere; §5.2's cycle detection is missing (finding 1).
- **phase-35/36/37/38** (packs, properties, relocation, `TypeInfo`). The
  property surface, `attr_*` queries, `derive_relocation` (including the rev-7
  enum-payload rule via `layout::enum_payload_tys`) and `typeinfo_flags` match the
  specs. Divergences: phase-35 increment 12's `T.Size`/`T.Align` read a fabricated
  size for an unresolved operand (finding 4); phase-36 §4's postcondition
  "`@fixed_address` ⇒ `fixed_address = true`" holds only non-transitively
  (finding 9); phase-35's E3509 and E3508 are emitted nowhere. Phase 36 §12's open
  decision to retire the snake_case aliases `T.is_movable()` /
  `T.is_trivially_relocatable()` is still open exactly as documented
  (`meta.rs:359-383`).
- **phase-54-fixed-arrays-const-generics.md**. The const core (`ConstValue`/
  `ConstTerm`, the frozen normalization set, `ConstSubsts` in `GenericArgs`,
  `MonoInstanceId`), E5402/E5403/E5404/E5405/E5406/E5407/E5408 and the
  symbolic-length layers 1–4c are all present and well covered by 100 unit tests
  plus `tests/arrays/*.tn`. Divergences: §2.1 item 1's "`Array<T, 3>` MUST NOT
  equal `Array<T, 4>`" holds for identity (interning) but not for assignability
  (finding 3); §2.4's "MUST NEVER be assumed true" for symbolic constraints is
  violated through the `size_align` fallback (finding 4); §2.9 item 1's
  overflow-rejection is a truncation. §7's recorded `ty::is_copy` /
  structural-`Copyable` `Slice<T>` discrepancy is real and still open (owner
  Phase 01/54), and its generic-instance half is undocumented (finding 7).

Roadmap cross-check (`docs/IMPLEMENTATION_PLAN.md`): the phase-3 row says
"Partial … remaining cross-phase E0311/interface items", which matches (E0311 and
the conformance diagnostics are implemented); the phase-22 row says "Partial"
but the banner's remaining work (function-instance iteration) is landed — the
*remaining* gap is the E2201/E2202 pair, which the row does not mention; the
phase-35/37/38 rows say "Done", which is accurate for the landed surface but
papers over the `T.Size`-on-a-symbolic-type hole; the phase-54 row's claim that
"the symbolic-const model is complete (layers 1–4c)" is accurate for
substitution, while §2.9's layout-overflow rule and §2.4's predicate rule are
not covered by that completeness claim.

## 6. Test coverage

**Unit tests inside the crate: 100** (89 in `check.rs:16015-17971`, 11 in
`const_generic.rs:270-425`). They are good where they exist and are the only
in-crate tests in the workspace that construct a `CheckResult` from source text
(`check.rs:16069`). Coverage by area: Phase 54 const generics and fixed arrays
(~24 tests: instance distinctness per const argument, E5402/E5403/E5404/E5405/
E5406/E5407/E5408, `AlignedPtr` identity, const substitution into field lengths
and call signatures, const predicates after substitution); instance-registry
dedup and G19/G20 concreteness (4); enum layout and construction (6); fixed-array
size/align/drop/copyable/relocation (5); `needs_drop`/relocation/thread-property
derivation (5); `ConstEligible` (1); overload and interface-slice ranking (11);
struct-`data` tracking (5); interpolation/E0313 (3); method generics (3); and a
handful of Phase 3 basics.

**Not unit-tested at all** (no `#[cfg(test)]` module exists in `cx.rs`,
`kind.rs`, `layout.rs`, `meta.rs`, `tables.rs`, `abi.rs`, `const_.rs`):
interning identity, unification symmetry, the occurs check, `resolve` chains,
`default_numeric`, `canonicalize_type`, `substitute_type(_consts)`;
struct/tuple padding and alignment, `@align(N)`, `@repr(packed)`, `@repr(C)` field
offsets, `Distinct` layout, array length overflow; `MetaField`/`MetaResult`
mappings, `render_const_value`, `typeinfo_flags` bit layout, `type_generic_args`/
`type_elements`; `is_copy`, `find_field`, `is_subclass`, `implements_interface`,
`interface_closure`; and all of `abi.rs`'s allow-lists.

**Covered only by `tests/**/*.tn` (966 files):** everything that must run —
fixed-array values, drop order, GC metadata under `TN_GC_THRESHOLD=1`,
cross-backend differentials, the E49xx FFI matrix, enum layout/matching,
conformance. The `.tn` corpus is the primary safety net for this crate and is
dense for arrays and generics.

**Important behaviour with no test anywhere:**
- The array-length assignability hole (finding 3) — no unit test, no `.tn`.
- A non-bool condition's *code* is asserted only as E0301 (`check.rs:16438`);
  no test expects E0309.
- A by-value recursive aggregate — untestable, it aborts the compiler (finding 1).
- `T.Size`/`T.Align` on a type with a symbolic or unresolved component.
- phase-03 §8's property test "after checking, no `Infer` remains (walk the type
  table)" — the postcondition itself is unimplemented (finding 10).

## 7. Risks and technical debt

1. **Compiler abort on a trivially writable program** (finding 1). No diagnostic,
   no ICE code, no repro; the only trace is a stack overflow. Highest-severity
   item because it is a hard crash of the tool on valid-looking input.
2. **`Copyable` mis-derivation for enums** (finding 2) — the same predicate gates
   E5408, `T.Copyable`, the runtime `TypeInfo` flags and MIR's copy-vs-move
   decision, so one wrong `true` propagates to four consumers including a
   double-drop path.
3. **Type-system soundness at generic/array boundaries** (findings 3, 4, 7, 9):
   four independent places where `ty` answers "these two types are compatible /
   this size is N" from a fabricated or partial rule. Each is individually
   plausible and each is exactly the class of defect that becomes a miscompile
   after MIR/codegen.
4. **Diagnostic-code debt.** E2201 carries two meanings across two phases with
   four tests pinning the wrong one; E0309 is unimplemented and pinned by a unit
   test; E2202/E2203/E3508/E3509 are allocated and never emitted. Any fix is a
   CHANGELOG + ENG-4.4 exercise, which raises the cost of doing nothing.
5. **`check.rs` as a single-file bottleneck.** 14,014 implementation lines with
   a 66-field shared struct means every phase edit touches the same file, and
   `cargo` rebuilds it for any `ty` change. No owner is assigned for the split in
   any doc I read; the ENG-3.6 baseline record ENG-3.7 asks for does not exist
   for this crate.
6. **Cross-crate silent fallbacks that depend on `ty` never emitting `Infer`/
   `Param`** (`codegen-llvm/src/globals.rs:309` zero-inits them as `0`,
   `hir/src/lower.rs:1523` degrades to a `ForTypeFields` node). If finding 10 is
   fixed, these become unreachable; until then they mask it.
7. **Registry/codegen coupling through `type_count`/`type_at`** (§2): the
   "types minted since index N" protocol is only correct because `TyCtx::kinds`
   is append-only. Any future invalidation or compaction silently drops
   instances.

## 8. Recommendations

1. **Add the cycle guard to `size_align` and split E2201.** Thread the
   `visited`/depth pattern from `enum_layout_inner` (`layout.rs:348`) through
   `aggregate_size_align`/`size_align_guarded`, report E2201 for a by-value
   cycle, and move the bound diagnostic to E3509 with a `docs/plans/CHANGELOG.md`
   entry. Smallest coherent change, closes findings 1 and 5, and gives
   phase-22 §8 its missing compile-fail test.
2. **Fix `type_copyable_of`'s enum arm to walk `enum_payload_tys` (or delegate to
   `tables::is_copy`)** and add a unit test with a destructor-carrying and a
   class-carrying payload. One line plus tests; removes the wrong `true` that
   gates E5408, `T.Copyable`, `TypeInfo` flags and MIR copy-vs-move.
3. **Compare array lengths in `TyCtx::unify`** (`cx.rs:296`), allowing a
   still-symbolic length to stay compatible for phase-54 §2.5 inference, and add
   the `[u8;4]`-vs-`[u8;3]` mismatch test. This makes phase-54 §2.1's "MUST NOT
   equal" hold end to end.
4. **Make `size_align` total.** Return `Option<(u32,u32)>` for `Param`/`Infer`/
   `Unknown`/`Error` and for a length outside `0..=u32::MAX`, propagate it
   through `aggregate_size_align`/`enum_field_size_align`/`size_align_guarded`,
   and have the `T.Size`/`T.Align` paths and `PredicateExpr::Compare`
   (`check.rs:8718`) report instead of fabricating. Removes findings 4 and the
   silent half of 9, and is the prerequisite for a trustworthy `E0314`-style
   layout-overflow diagnostic.
5. **Extract `check/simd.rs` and `check/builtin.rs` from `check.rs`** along the
   seams in §3 (vec/mat/SIMD builtins first: ~1,000 self-contained lines with no
   `Checker` state beyond `native_lanes_f32`), then record the ENG-3.7 baseline
   for the file. Do this after 1–4 so the split does not have to be redone.
