# Phase 52 — Construction, Conversions, and Runtime Type Operations

> **Revision:** 4 · **Spec:** frozen
> **Implementation status:** Partial — detalhes e histórico: [`docs/status/phase-52.md`](../status/phase-52.md)

<!-- revision-notes -->
> **Revision:** 4 (frozen) - rev 4 (2026-11-15): a value of type `unknown` has a **runtime representation** - the box the design record accepted (`docs/design/unknown-runtime-representation-proposal.md`) is implemented on the LLVM backend. The value is `{ info: *const TypeInfo, payload: *mut u8 }` (two pointers, 16 bytes on the v1 profiles); the payload is a heap copy of a self-contained `Copy` value allocated with its own size and alignment, and `info` is that value's Phase 38 descriptor, so the identity is `TypeInfo` identity. `T -> unknown` is implicit where the expected type is `unknown` (argument, annotated `let`, `return`, array/tuple literal element, field initializer, constructor payload) and refused with **E5409** when the payload is not a self-contained `Copy` value (a destructor, a `Slice` view, a class/interface handle, a closure or another `unknown`); `string` **is** admitted because S17 made it a no-owning handle. The box is not `Copy`; its drop glue frees the payload then the box. `is` compares `info` with the target's descriptor and the refined branch reads the payload; `try_cast<T>(u)` is the same test with the payload copied out to `T?` (E5409 for a target that owns state). `print` of an `unknown` is **E0313** (the textual-form rule). The C backend is frozen (ENG-5.3) and keeps rejecting the value with **E0704**. Tests `tests/typecheck/unknown_parameter.tn` (the corpus's last DEFECT, now run-pass), `unknown_string_admitted.tn`, `unknown_aggregate.tn`, `unknown_try_cast.tn`, `unknown_non_copy_e5409.tn` and `unknown_print_e0313.tn`; CHANGELOG 2026-11-15.
>
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 3 (frozen) — rev 3 (P52-02; owner decision, 2026-11-07): implicit lossless numeric conversion and the lossless common operand type are adopted (§2.16), reversing the Phase 03 "no implicit numeric conversion" rule for exact cases only (Phase 03 rev 29). The conversion is a checker-recorded `Convert` of the node; it needs no new MIR form. The only Phase 52 slice still open is the cleanup of a failed partial construction, which waits for unwinding.
>
> **Revision:** 2 (frozen) — rev 2 (A52-08 and the open decisions of 52A/52B/52D; owner decision, 2026-11-07): the points rev 1 tabled as open are decided, except implicit numeric coercion. (1) **Construction** (52A): positional `T(a, b)` and named `T { f: v }` are the construction forms, there is no `new`, a factory is an ordinary function and a fallible one returns `Result` (§2.11). (2) **`Default`** is the library protocol `core.default.Default` with a receiver-less `default(): Self`; a receiver-less method of an interface or an `implements` block is an *associated function*, called as `Type.name(args)` and, through a bound, as `T.name(args)` (§2.12; implemented, including the itable guard). (3) **Range proofs**: the v1 baseline is a compile-time-known constant that fits (§2.13). (4) **Overflow**: a runtime arithmetic overflow aborts, a literal outside its type is E0314, and `wrapping_cast` is the explicit wrap (§2.14). (5) **Rounding**: one mode, ties-to-even; another mode would be a separate named function (§2.5). (6) **52D** is deferred as an optimization with no observable semantics (§2.15). Still open: implicit lossless coercion and promotion (P52-02), which reverses a frozen Phase 03 decision, and the cleanup of a failed partial construction, which waits for unwinding (Phase 54 rev 12).
>
> **Revision:** 1 (frozen) — rev 1 (A52-02, 2026-11-07): the first Specification document of the phase. Until now Phase 52 existed only as the Feature Plan
> (`phase-52-construction-casts-runtime-type-operations-plan.md`, "PARTIALLY READY for Specification drafting") plus the CHANGELOG entries of 2026-09-28/30 that adopted its
> slices one by one; the adopted rules were normative in effect and written nowhere. This revision restates them as one document with stable anchors (the `P52.<§>.u<k>` ids of
> `docs/audit/phase-52.md`), traces each to its fixtures, and tables what is still open instead of specifying it. It drafts from the Design
> `docs/design/typednative_phase_52_construction_casts_runtime_type_operations_rev3.md` (§§1–89) and the Plan, and adds no rule that a landed slice does not already implement. No behaviour change.

</details>

> **Dependencies:** Phase 03 (types, numeric rules), Phase 24 (interfaces), Phase 25/26 (classes, `is`), Phases 28/37/40 (moves, lifecycle, trusted pointers), Phase 38 (`TypeId`/`TypeInfo`), Phase 46 (enums, patterns), Phase 54 (fixed arrays / const generics)
> **Inputs:** the checked AST, the interface and class tables, the enum representation table
> **Outputs:** the conversion forms `try_cast`, `wrapping_cast`, `saturating_cast`, `round_cast`, the `is` test, the checked downcast, `underlying()`
> **Source:** `docs/design/typednative_phase_52_construction_casts_runtime_type_operations_rev3.md` and the Feature Plan

---

## 1. Scope, dependencies, and terms

Phase 52 specifies how a value changes representation or static type: **52A** direct and partial construction (§§4–9 of the Design), **52B** exact and intentional numeric conversions (§§10–41), **52C** runtime type
operations — upcast, `is`, checked downcast, enum representation (§§42–57) — and **52D** heterogeneous values and optional representation specialization (§§58–84).

This revision specifies the slices the Plan marks adopted and landed: all of **52B**'s exact and intentional conversions that do not need an owner decision, and all of **52C**. 52A and 52D, and the implicit numeric rules
of 52B, are tabled in §3 as open. Terms: *exact* means the converted value converts back to the same source value; a *conversion* is one of the named forms below; `ConcreteTypeSet` is conceptual and not a public API.

**Non-goals (normative).** There is no general `as` operator; no `truncating_cast`; no ordinary cast that forges a raw pointer, a `NonNull` or a pinned identity (those stay `trusted`, Phase 40); no universal empty
`Any` interface and no mandatory `AnyValue`; no automatic stable C, native or Public ABI for existential values (Phases 49 and 53 decide their own projections); no mandated optimizer layout.

---

## 2. Normative rules (the adopted slices)

### 2.1 There is no general `as`

<a id="P52.3.u1"></a>

A conversion is always one of the named forms of this section. `a as T` is a syntax error (**E0002**); the intent of a conversion is spelled by its name, so a reader sees whether it checks, wraps, clamps or rounds.

### 2.2 `try_cast<T>(value)`: the exact conversion

<a id="P52.18-19.u1"></a>
<a id="P52.19.u2"></a>
<a id="P52.19.u3"></a>
<a id="P52.37.u1"></a>

`try_cast<T>(value)` yields `some(converted)` exactly when `value` is representable in `T`, and `none` otherwise. It never truncates, wraps or rounds, and the destination does not widen the sub-expressions of its operand.

1. **Integer to integer.** A wider target is exact by construction (an unsigned source zero-extends, a signed source sign-extends); the one widening that can fail is a signed source with an unsigned target, where a negative value
   is `none`. A same-width pair tests the sign. A *narrower* target is a runtime range test against the target's `MIN`/`MAX` in the source's own width, so `try_cast<i16>(100_000_i64)` is `none`. `usize`/`isize` take the
   target's pointer width.
2. **Float source.** An integer target needs an *integral* value inside the target's range (`try_cast<i32>(3.0)` is `3`, `try_cast<i32>(3.5)` is `none`); a float target needs a resize that reproduces the value
   (`try_cast<f32>(1.5_f64)` succeeds, `0.1_f64` does not). NaN and the infinities are `none`. `-0.0` is the value zero, so it converts to `some(0)` for a signed or an unsigned target and in both float widths (A52-09);
   a fraction, however small, is `none`.
3. **Integer source, float target.** Exactness is the round trip: the converted float must come back as the same integer, so the last representable value is `some` and the first one that is not is `none`
   (`i32 → f32`, `i64 → f64`, `u64 → f64`).
4. **Targets.** `try_cast<T>` is defined for the pairs above, for the runtime-type forms of §2.7 and for a fieldless `@repr` enum (§2.8). A pointer target (`Ptr<T>`, `NonNull<T>`), a struct target that owns state to drop
   and any other pair is **E0302**; a wrong number of operands or type arguments is **E0307**.

### 2.3 `wrapping_cast<T>(value)`

<a id="P52.24.u1"></a>
<a id="P52.25.u1"></a>

The intentional modular integer conversion: the value modulo `T`'s width. A narrowing discards the high bits by design, a widening reads the same bit pattern in `T` (a negative source becomes the target's two's-complement
value). It is total — no `none`, no diagnostic for an out-of-range value — and defined for integers only: a float source or target is **E0302**. There is no `truncating_cast`; `wrapping_cast` is the named policy a lossy
narrowing uses.

### 2.4 `saturating_cast<T>(value)`

<a id="P52.29-31.u1"></a>

The intentional clamping conversion: an out-of-range source becomes `T`'s nearest bound. The target is an integer. The source is an integer or a float: `+Infinity` becomes `MAX`, `-Infinity` becomes `MIN`, a value below an
unsigned target's zero becomes `0`, and a fraction is dropped toward zero. A **NaN becomes `0`** — the total choice §31 notes, taken because §23 requires the cast to be total; this is a recorded assumption, not a
Design-fixed value. A float *target* belongs to `round_cast` and is **E0302**.

### 2.5 `round_cast<T>(value)`

<a id="P52.32.u1"></a>
<a id="P52.33.u1"></a>

The conversion that accepts the destination's own rounding. The target is always a floating-point type; the source is a float or an integer (the route for a value an exact coercion cannot carry). A narrower float rounds
**ties-to-even** (the default §32 recommends, and what the hardware conversion does); a wider one is exact. `round_cast<i32>(3.9)` is **E0302**: rounding mathematically is a separate step, written
`try_cast<i32>(round(3.9))`. The cast uses ties-to-even when narrowing. For rounding by decimal places with an explicit mode, see [`std.math.round_to`](../../manual/09-stdlib.md#mathematics).

### 2.6 Fraction operations

<a id="P52.26.u1"></a>

The float fraction family is `floor`, `ceil`, `round` and `trunc` (toward zero), each a method on the float type. They are the explicit fraction policy a caller composes with `try_cast` or `saturating_cast`.

### 2.7 Runtime type operations: `is`, upcast, checked downcast

<a id="P52.42-43.u1"></a>
<a id="P52.46.u1"></a>
<a id="P52.47.u1"></a>
<a id="P52.48.u1"></a>
<a id="P52.49.u1"></a>

1. **Identity.** A class object's identity is its header vtable; an interface value's identity is its itable, which names the concrete implementer. `v is T` is a predicate that reads that identity and copies nothing. A
   pair the compiler can decide needs no runtime test: an upcast folds to `true`, an unrelated class folds to `false`. `x is Iface<U>` compares the interface's type arguments, not only the interface.
2. **Downcast.** `try_cast<Derived>(base)` from a class value is `some(object)` when the dynamic class is `Derived` or a subclass, and `none` otherwise; an unrelated class target is `none` (the recorded 52C decision,
   A52-06).
3. **Access and ownership are preserved.** The result has the operand's access and ownership mode and no copy of a `NeedsDrop` payload appears. A downcast of a `read` operand is a `read` view: mutating through it is
   **E1001**; a `write` operand stays writable; an owned optional stays mutable.
4. **Interface sources.** From an interface value, `is` and `try_cast` decide on the itable. A class target yields the object the value carries (its data pointer), so the operand stays usable. A struct target yields a
   copy loaded out of the value and is admitted only when the struct owns nothing that must be dropped; one that does is refused. Interface-to-interface `is` compares at runtime, and the same-interface case is decided
   statically.
5. **Interface targets.** `try_cast<Iface>(class)` is **E0302**: the accepted object's itable belongs to its dynamic class, which a statically built value does not carry, so the direction is refused rather than emitted
   with the static class's itable.
6. **Refinement.** In the true branch of `if (v is T)` the value has the refined type. A value of type `unknown` is the **box** `{ info: *const TypeInfo, payload: *mut u8 }` (rev 4; the accepted decisions are in `docs/design/unknown-runtime-representation-proposal.md`): the payload is a heap copy of a self-contained `Copy` value and `info` is its runtime descriptor, so `is` is a descriptor-identity test and the refined branch reads the payload. The conversion `T -> unknown` is implicit at the annotation, argument, `return`, array/tuple-literal element, field-initializer and constructor-payload sites and is **E5409** when the payload is not self-contained; `try_cast<T>(u)` is the checked way back (same identity test, payload copied out, `T?`, also E5409 for a target that owns state). The C backend is frozen (ENG-5.3) and keeps rejecting the value with **E0704**.

### 2.8 Enum representation

<a id="P52.50.u2"></a>
<a id="P52.51.u1"></a>
<a id="P52.52.u1"></a>
<a id="P52.53.u1"></a>

For a *fieldless* enum with an explicit integer `@repr`: `value.underlying()` yields the representation (the spelling the language already uses for a `distinct` retag), and `try_cast<Enum>(integer)` is the checked
representation → enum conversion — each declared discriminant is one membership test, and an integer the enum does not name is `none`, never a fabricated variant. A payload-carrying enum, or an enum with no `@repr`, has no
integer domain and the target is **E0302**.

### 2.9 Empty interfaces are rejected

<a id="P52.44.u1"></a>
<a id="P52.44.u2"></a>

An interface must carry at least one behavioural requirement, directly or through its supers; an empty interface cannot be a universal boundary type (**E2405**, allocated by Phase 24 rev 12). A requirement inherited
through `extends` counts.

### 2.10 Runtime identity is not compatibility identity

<a id="P52.54-57.u1"></a>

A runtime `TypeId` and a `TypeInfo` descriptor identify a type within one running program. Neither is a package identity (Phase 44) nor a persistent or public ABI identity (Phase 53): a compatibility check must not use
either as its key, and the descriptor stays under the controlled surface of Phase 38.

### 2.11 Construction (52A)

<a id="P52.4-9.u1"></a>
<a id="P52.4-9.u2"></a>

A value is constructed directly in its final storage, positionally (`Point(10, 20)`) or by naming its fields (`Point { x: 10, y: 20 }`); there is no `new` keyword and no zero-fill construction. A factory is an ordinary
function or associated function (`Database.open(config)`), and a fallible factory returns `Result<T, E>`. The cleanup of a *failed partial construction* (destroying exactly the initialised owned components, once)
takes effect when the language can leave a construction part-way through, which today only an abort does (Phase 54 rev 12); it is deferred with that trigger.

### 2.12 The `Default` protocol and associated functions (52A)

<a id="P52.4-9.u2b"></a>

`core.default.Default` is the protocol for a **semantically valid default value** — not a zero fill of the representation:

```tn
interface Default { function default(): Self; }
```

1. A method with no receiver, declared by an interface or by an `implements` block, is an **associated function** of the implementing type. It is called on the type, `Config.default()`, and through a bound, `T.default()`
   for `T: Default`, which resolves to the implementer's method per monomorphized instance. The call checks its arguments against the contract (an argument-count mismatch is **E0303**).
2. An associated function has no itable slot: an interface that declares one is not object-safe, so it cannot be a value type (**E2506**), and the itables of its implementers skip the slot.
3. Not covered: an associated function on an `implements` block of an instantiated generic type (`Box2<i32> implements …`) hits the existing conformance limitation of `Self` in instantiated blocks, with or without a
   receiver; and a generic associated function through a bound is **E4810**.

### 2.13 Range proofs: the v1 baseline

<a id="P52.20-22.u1"></a>
<a id="P52.22.u1"></a>

Narrowing without a named conversion is accepted only for a **compile-time-known constant that fits**: `let a: i8 = 100` is accepted, `let a: i8 = 300` is **E0314**, and a non-constant `i64` returned as `i16` is
**E0301**. There is no flow-sensitive range refinement and no `iN.contains(v)` form; a value that is only *known* to fit is converted with `try_cast`, `wrapping_cast` or `saturating_cast`.

### 2.14 Overflow is separate from casting

<a id="P52.39.u1"></a>

Arithmetic overflow at run time aborts the program (`typednative: arithmetic overflow`); a literal outside its type is **E0314** at compile time. A conversion never reports overflow: it is `none`, a wrap or a clamp by
its name (§§2.2–2.4). The explicit wrapping arithmetic is the Phase 03 / Phase 30 surface, not a cast.

### 2.15 Heterogeneity (52D) is an optimization

<a id="P52.58-84.u1"></a>

Closed-set lowering, `Singleton<T>` specialization, tagged-union generation and the open-set existential layout are **optimizations with no observable semantics**: `is`, downcast, dispatch and drop outcomes may not depend
on them (§1, §3). No `ConcreteTypeSet`, generated closed enum or erased-container API is part of the language surface in v1, and no `Any`/`AnyValue` exists (§1). The phase defers the whole slice, with the trigger
"a measured allocation or dispatch cost of heterogeneous collections"; P52-12 (representation) stays internal.

### 2.16 Implicit lossless numeric conversion and the common type (52B)

<a id="P52.11-17.u1"></a>
<a id="P52.12-13.u1"></a>
<a id="P52.15.u1"></a>

A conversion is **lossless** when every value of the source type is exactly representable in the target:

| Source | Lossless targets |
|---|---|
| `iN` | `iM` with `M > N`; `f32` if `N <= 24` (`i8`, `i16`); `f64` if `N <= 53` (`i8`, `i16`, `i32`) |
| `uN` | `uM` and `iM` with `M > N`; `f32` if `N <= 24` (`u8`, `u16`); `f64` if `N <= 53` (`u8`, `u16`, `u32`) |
| `f32` | `f64` |

1. **Where a value meets a type**, a lossless widening is implicit and the value is converted: a function, method or constructor argument; a `let` initializer with an annotation; a `return` operand; the right-hand
   side of an assignment or compound assignment; a struct field initializer; and an element of an array literal whose target type is known, when every element has the same source type. A literal keeps taking the type its
   context gives it, so it needs no conversion. Nothing else converts: an overload set matches its parameters exactly, and a generic parameter binds to the operand's own type.
2. **Common type of an operator.** For `+ - * / %` and the comparisons `== != < <= > >=`, mixed numeric operands are both converted to their **lossless common type**: if one operand converts losslessly to the other's
   type, that type; a signed and an unsigned integer meet in the smallest signed type that holds both (`i16 + u16 -> i32`, `i32 + u32 -> i64`); there is none for `i64 + u64`. An integer and a float share the float only
   when the float holds the integer's whole domain (`i32 + f64 -> f64`); `i32 + f32`, `i64 + f64` and `u64 + f64` have no common type. Integer division stays integer division (`i16 / i32` is an `i32` division).
3. **Promotion is local.** Each operation takes its type from its own operands; a surrounding assignment or later conversion does not retroactively widen an earlier sub-expression (`let r: i64 = a + b` with `a: i32`
   and `b: i16` is an `i32` addition, so an overflow there aborts even though the destination is `i64`). To force a wider intermediate, convert an operand first (`let wide: i64 = a`).
4. **Not implicit.** A narrowing, a change of sign at equal or smaller width, `i32 -> f32`, `i64 -> f64`, and every pair involving `usize`/`isize` (their width is the target's) stay **E0301**; the explicit forms are
   §§2.2–2.5. Shifts and bitwise operators keep requiring identical types. An array literal that mixes source types, or a conversion through a generic parameter, is not a site.

---

## 3. Open slices (tabled, not specified)

<a id="P52.3.1"></a>

| Slice / Plan row | State | What is missing |
|---|---|---|
| 52A failed partial construction cleanup | deferred | Waits for unwinding or another non-abortive exit from inside a construction (Phase 54 rev 12); §2.11. |
| 52C marker interfaces (§45) | deferred | Only by their own mechanism. |
| 52D heterogeneity (P52-08, P52-10, P52-11) | deferred | An optimization with no observable semantics (§2.15). |

None of these carries a normative rule here. They are tabled so this revision is not read as specifying a surface ahead of its decision. P52-12 (MIR representation, union and tag layout, dispatch strategy, range-analysis
algorithm, descriptor storage) is **internal**: equivalent implementations are permitted.

---

## 4. Invalid cases and diagnostics

<a id="P52.4.1"></a>

| Failure | Stage and subject | Result |
|---|---|---|
| `a as T` | parse | **E0002** |
| A conversion form on an unsupported pair (pointer target, float source for `wrapping_cast`, float target for `saturating_cast`, integer target for `round_cast`, interface target of `try_cast`, struct target that owns state, payload or non-`@repr` enum target) | type checking; the conversion | **E0302** |
| Wrong operand or type-argument count for a conversion | type checking | **E0307** |
| `try_cast` value not representable | runtime or constant evaluation | `none`, never a truncation |
| Mutating through a downcast of a `read` operand | access analysis | **E1001** |
| An empty interface | declaration | **E2405** |
| A value of type `unknown` on the **C** backend (frozen, ENG-5.3) | code generation | **E0704**; the LLVM backend implements the box (rev 4) |
| A `T -> unknown` conversion whose payload is not a self-contained `Copy` value, or a `try_cast` from `unknown` to such a target | type checking; the value or the conversion | **E5409** (rev 4) |
| `print` of an `unknown` value | type checking; the value | **E0313** (the textual-form rule; rev 4) |
| A numeric pair with no lossless conversion or common type (§2.16 item 4) | type checking | **E0301** |

The former `try_cast` trigger **E3003** ("between different widths is not implemented") is retired: every integer width pair is supported (§2.2).

---

## 5. Limitations, roadblocks, and assumptions

- **L1.** The NaN → `0` of `saturating_cast` (§2.4) is an assumption recorded by the implementation, not a Design-fixed value.
- **L2.** `try_cast` to an interface target is refused (§2.7 item 5) until the interface representation links a statically built value to its itable.
- **L3.** The implicit numeric rules (§2.16) amend a frozen phase (03); the amendment is recorded as Phase 03 rev 29. An array literal that mixes source types is not a conversion site because the checker types the literal from its first element before the target is known.
- **Roadblocks.** Unwinding (partial-construction cleanup).
- **Assumptions.** None beyond L1: every rule restates a landed slice of the CHANGELOG and is covered by a fixture in §6.

---

## 6. Evidence

| Rule | Fixtures (`tests/layers/` unless noted) |
|---|---|
| §2.1 | `cast_as_operator_absent_e0002.tn` |
| §2.2 | `cast_exact.tn`, `cast_widen.tn`, `cast_narrow.tn`, `cast_float.tn`, `cast_int_to_float.tn`, `cast_negative_zero.tn`, `try_cast_pointer_width.tn`, `cast_pointer_target_rejected_e0302.tn`, `cast_needs_drop_target_rejected_e0302.tn`, `cast_wrong_arity_e0307.tn` |
| §2.3 | `cast_wrapping.tn`, `cast_wrapping_unsupported.tn` |
| §2.4 | `cast_saturating.tn`, `cast_saturating_float.tn`, `cast_saturating_unsupported.tn` |
| §2.5 | `cast_round.tn`, `cast_round_unsupported.tn` |
| §2.7 | `cast_downcast.tn`, `cast_interface_source.tn`, `cast_interface_struct.tn`, `cast_unsupported.tn`, `is_interface_source.tn`, `is_interface_to_interface.tn`, `is_interface_args.tn`, `tests/classes/downcast_read_cannot_mutate_e1001.tn`, `downcast_write_can_mutate.tn` |
| §2.8 | `cast_enum_repr.tn`, `cast_enum_payload_unsupported.tn` |
| §2.9 | `tests/interfaces/interface_empty_unsupported.tn`, `interface_inherits_requirement.tn` |
| §2.16 | `numeric_coercion_widening.tn`, `numeric_coercion_sites.tn`, `numeric_common_type.tn`, `numeric_promotion_is_local_runtime_fail.tn`, `numeric_common_none_i64_u64_e0301.tn`, `numeric_inexact_int_to_float_e0301.tn`, `numeric_narrowing_stays_explicit_e0301.tn` |
| §2.12 | `default_protocol.tn`, `tests/interfaces/associated_function_bound_call.tn`, `associated_function_not_a_value_e2506.tn`, `associated_function_bound_arity_e0303.tn` |
| §2.13–2.14 | `tests/typecheck/` literal-range fixtures (E0314), `crates/driver/tests/codegen.rs` arithmetic-overflow abort tests |

Both backends agree on every run-pass fixture above (the `phase52_*_differential` tests in `crates/driver/tests/codegen.rs`).
