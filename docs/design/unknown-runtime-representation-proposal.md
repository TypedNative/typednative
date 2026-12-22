# `unknown` runtime representation — implemented (LLVM), rev 2

> **Status:** the accepted decisions below are **implemented on the LLVM backend** as
> Phase 52 rev 4 (2026-11-15). The C backend is frozen (ENG-5.3) and keeps rejecting a
> value of type `unknown` with **E0704**, so a program holding one builds and runs with
> `--backend llvm` and fails with `--backend c`. The move rule is **E5409** (Phase 54
> rev 6 §2.7 item 6), emitted by the checker as §2.2/§2.4 require.
>
> **Pinned by:** `tests/typecheck/unknown_parameter.tn` (the corpus's former DEFECT, now a
> run-pass printing `7`/`-1`/`70`), `unknown_string_admitted.tn`, `unknown_aggregate.tn`,
> `unknown_try_cast.tn`, `unknown_non_copy_e5409.tn` (E5409) and `unknown_print_e0313.tn`
> (E0313); `codegen.rs::unknown_box_builds_and_runs_on_llvm` (and the frozen C rejection);
> `packages.rs::dependency_unknown_value_reaches_the_root_build`.

## 1. Current state

- `unknown` as a source type maps to `TyKind::Unknown`. The checker treats it permissively
  and accepts `value is User` as a refinement of the true branch (Phase 52 §46: the true
  branch "may receive a refined static type").
- Phase 52 §47 defines `try_cast<T>`. Neither §46 nor §47 defines a value layout, an ABI,
  or the operations a value of type `unknown` supports. This document defines them.
- Phase 07 §4.9 keeps `print` for integers, floats, `bool` and `string` only.
- Phase 38 emits runtime `TypeInfo` descriptors `{ id, size, alignment, flags, move_fn?,
  drop_fn? }` in both backends, deduplicated by a build-local `TypeId`.

## 2. Accepted decisions

**2.1 Representation.** A value of type `unknown` is a box of two pointer-sized fields,
`{ info: *const TypeInfo, payload: *mut u8 }`. The payload is always heap-allocated, never
inline. *Overflow:* there is no size limit on the payload, because the box does not grow
with it; any copy-scope type is accepted, however large. *Alignment:* the payload is
allocated with the `size` and `alignment` of its `TypeInfo`, so the strictest accepted type
is honoured; the box itself needs only pointer alignment.

**2.2 Scope of the first version: the `Copy` predicate.** Admitted payloads are the types
for which `tables::is_copy` holds, which is the partial-move predicate of Phase 28 and the
`copy` of Phase 06 §MIR (a bitwise copy that needs no drop): `bool`, integers, floats,
`char`, unit, `never`; tuples, arrays, optionals, results, ranges, vectors, matrices, SIMD
and masks of admitted parts; destructor-free structs and enums of admitted parts; raw
pointers. Excluded: `string` (heap value with drop glue, Phase 16), `Slice`, closures
(`Func`), classes, interfaces, `unknown` itself, and any type with a destructor.

A view (`Slice<T>`, Phase 54 rev 8) and any type that contains one is excluded from this scope: a boxed view would outlive its owner and bypass E5410.

*Rev 2 (as built).* `string` **is** admitted: S17 (2026-11-12) made it a no-owning handle to
allocator-owned bytes, so a bitwise copy is safe and there is no drop to duplicate; the
sentence above excludes it because Phase 16, as written then, made it a dropped heap value.
The implemented predicate is `ty::meta::unknown_payload_admitted`: `!needs_drop_of(ty)` for
everything except `unknown`, `Slice`/`OwnedSlice`, class/interface handles and an internal
closure, which are refused explicitly; an `extern` function pointer is admitted, and a nested
box is refused (`unknown` itself).

`meta::type_copyable_of` is **not** this predicate. It treats `string` and function types as
copyable, so it must not decide the scope of `unknown`. The divergence is recorded in §4.

**2.3 Ownership.** `unknown` is not `Copy`: a value owns its box. Consequences:

- a struct, enum or tuple containing an `unknown` field is not `Copy`;
- a `read` parameter borrows the value and neither copies nor moves it;
- a by-value parameter consumes it; a later use is the ordinary use-after-move error (E0801);
- a `write` place holding an `unknown` value is overwritten only after the old box is freed
  (its payload, then the box), so assignment never leaks or double-frees;
- drop glue frees the payload (no payload drop exists, since the payload is `Copy`) and then
  the box, at the scope exit that Phase 16 already orders (reverse declaration order).

**2.4 Conversion sites.** Conversion `T → unknown` is implicit at the sites Phase 03 §5.9
lists for optional widening, when the expected type is `unknown`: a function or method
argument, an annotated `let`, `return`, an array-literal element, a field initializer, and a
constructor payload. An unannotated `let v = e` takes the type of `e`, so it does not
convert. The conversion copies a `Copy` value into a fresh box. A conversion of a non-`Copy`
value is rejected with **E5409**. Going back to a concrete type is only by `is` narrowing
or `try_cast<T>`.

**2.5 Identity.** The `TypeInfo` of a concrete type is unique within one build: the
concrete type is interned (Phase 03 §5.1), and Phase 38 deduplicates descriptors by that
build-local `TypeId`. Two instantiations that resolve to the same concrete type share one
`TypeInfo`, the same rule as `Buf<T.Size>` and `Buf<4>` under the Phase 54 §2.3
normalization.

The one-build premise is verified: one `tn build` is one compilation unit, and dependencies
are loaded into it (`packages.rs::dependency_unknown_value_reaches_the_root_build_on_both_backends`).
The backend signatures that carry this are guarded
(`packages.rs::each_backend_build_takes_one_generated_source`): a change that accepts a second
Tn source stops compiling there. The `TypeId` is build-local (Phase 38), so if Phase 44 ever
compiles packages separately the identity must become the nominal key Phase 44 defines
(`PackageInstanceId + ModuleId + DefId + substitutions`), not a pointer or a local index.

**2.6 Operations in the first version.** `is` (the test), narrowing in the true branch, and
`try_cast<T>` for a `Copy` target `T`, which yields `T?`. Nothing else: no `==`, no `print`
(Phase 07 §4.9 still governs `print`, so `print` of an `unknown` value is E0801), and no
conversion back except through `try_cast`.

**2.7 Allocation requirement.** The box needs the heap allocator, which Phase 50 places in the
`alloc` layer. A conversion to `unknown` on a freestanding target is rejected with **E5005**
at the conversion site, the same rule Phase 50 §2.6 applies to a hosted declaration.

**2.8 `tn check` and `tn build` (as built).** The transitional split is **gone on the
LLVM backend**: the checker accepts `unknown`, `is` and `try_cast`, and `tn build`/`tn run`
implement them. The split survives only for the frozen C backend, whose `c_type` still
reports E0704; that is a backend-policy boundary (ENG-5.3), not a checker gap.

**2.9 Diagnostics.** E0704 (an `unknown` value reaches codegen; both backends, one text),
E5409 (a conversion of a non-`Copy` value; reserved until implementation), E5005 (a conversion
on a freestanding target; once implemented).

## 3. Test obligations (all met, rev 2)

Each is listed with what it asserts and the fixture that pins it:

- `unknown_parameter.tn` is run-pass with expected output (`7`/`-1`/`70`). The C backend is
  frozen, so the "on both backends" half became "on LLVM; C keeps E0704", pinned by
  `codegen.rs::unknown_box_builds_and_runs_on_llvm`.
- a conversion of a non-`Copy` value is rejected with E5409 (`unknown_non_copy_e5409.tn`), and
  `try_cast<T>` with a non-`Copy` `T` too (the same code, the same predicate).
- an `unknown` inside a struct field, an array, a tuple, returned from a function and as a
  closure parameter: `unknown_aggregate.tn`.
- `print` of an `unknown` is E0313 (`unknown_print_e0313.tn`).
- the `tn check` / `tn build` split of §2.8 is gone on LLVM and pinned as a C-only boundary.

## 4. Open divergences that this decision depends on

- **`string` is `Copyable` in Phase 28 and not `Copy` in Phase 06; the implementation disagrees
  with both.** Phase 28 §5.2 calls `string` `Copyable` ("an implicit binding copies it") and
  "not `Copy`". Phase 06 gives `copy` only to primitives and aggregates "which is not `string`".
  Phase 16 makes a string a heap value that is deallocated. `meta::type_copyable_of` returns
  `true` for `string` and for function types, and E5408 uses it, so `let s = a[i]` with a
  `[string]` array and a runtime `i` was **accepted** (the program builds and runs; the backend
  makes a bitwise alias of a collector-owned buffer, and `tn_dealloc` is a no-op, so no double
  free is observable). E5408 now refuses it (Phase 54 rev 7: the decision is drop glue). What
  remains open is whether `string` is `Copyable` by implicit copy (Phase 28) or not `Copy` (Phase
  06): that is a decision for the owners of Phases 06, 28 and 54. Measured: making `string` not
  `Copyable` in `type_copyable_of` leaves the directive suite (985) and the workspace (1380)
  green, so the decision has no test cost today.
- **Phase 54 §2.7 item 6 says "non-`Copyable`"; this proposal and the MIR use `Copy`.** Phase 54
  rev 6 is amended to say `Copy`, so the rule and the predicate coincide.

## 5. Next steps

1. Review of §2 and §4 by the owners of Phases 06, 16, 28, 38, 52 and 54.
2. Implementation in `ty`, `mir` and both backends (§3), starting with the box layout and the
   drop glue, then the conversion sites.

## 6. As built (rev 2)

- `ty::layout`: `Unknown` is `(2 * pointer, pointer)`; `emission_size_align` no longer treats
  it as unresolved.
- `ty::meta::needs_drop_of(Unknown) = true` (the box owns its allocation); the scope predicate
  is `unknown_payload_admitted`.
- Checker: `coerce_unknown_value` records the boxed node (`CheckResult::unknown_boxes`) at the
  §2.4 sites, refuses a non-admitted payload with E5409, and skips the `print`/`println`
  argument (its parameter type is the compiler's `unknown` formatting channel).
  `is_stringable(Unknown) = false` (E0313). `try_cast` from `unknown` is the checked downcast.
- HIR: `Expr::UnknownBox` / `Expr::UnknownPayload`; the narrowed read is emitted where the
  checker refined a *local* of type `unknown` to `T` (the rule `is` already had for optionals).
- MIR/LLVM: `Rvalue::UnknownCtor` (allocate the payload with `tn_alloc(size, align)`, store the
  copy, build the pair), `Rvalue::UnknownPayload` (extract and load), `Is` on an `unknown`
  operand (compare `info` against `@tn_typeinfo_<T>`), and the drop glue
  (`tn_dealloc(payload)` then `tn_dealloc(box)`). Descriptors are collected from the MIR
  (`UnknownCtor` payloads and the targets of an `unknown` `is`), so identity is the Phase 38
  build-local `TypeId`.
- Not supported, recorded: a *projection* (`w.field`, `xs[i]`) narrowed directly by `is` - the
  refinement rule is for locals, so the value moves into a local first (a pre-existing rule);
  `unknown` as a generic argument (the concreteness predicate still treats it as unresolved,
  Phase 22 §5.1); a `print` of the box (E0313, §2.6); and the whole feature on the frozen C
  backend (E0704).
