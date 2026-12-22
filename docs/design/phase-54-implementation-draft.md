# TypedNative --- Phase 54 Implementation Draft

## Fixed-Size Arrays + Const Generics

> **Status:** Implementation in progress, 2026-10-05 — increment I1's const core is landed and
> tested; the forward plan covering **every** increment is
> `docs/superpowers/plans/2026-10-05-phase54-full-increments.md`. From here, this draft is the
> design/traceability record; the plan carries the task detail.\
> **Basis:** the frozen Phase 54 specification
> (`docs/plans/phase-54-fixed-arrays-const-generics.md`, **Revision 2** — the rev-1 core plus the
> E5401/E3506/E5406 count-boundary resolution and the §6 landed ledger), this draft, and the
> Phase 22 rev-9 identity migration (commit `eab38ca`).\
> **Scope:** Compiler implementation work required to turn the adopted
> Phase 54 design into a complete, tested feature.\
> **Primary dependencies:** Phases 22, 30, 31, 35, 37, 40, 42, 45, 48,
> 49, 50.\
> **Primary consumers/unblocks:** Phase 48 I3, fixed-array
> construction/migration in Phase 50/S2, `AlignedPtr<T,N>`, and the
> `22 → 31 → 42` const-generics backlog.

------------------------------------------------------------------------

## 1. Purpose

Phase 54 closes the currently missing **const-generic parameter model**
and promotes fixed-size arrays from an existing type/layout capability
into a complete first-class value feature.

The current implementation already has important prerequisites:

-   `[T; N]` array types and their layout are already represented
    correctly.
-   Phase 42 can stage compile-time values into array lengths.
-   `vec<T, N>` already accepts explicit compile-time dimensions.
-   Phase 22 already provides generic type substitution,
    monomorphization, canonical instance identity, and concrete-instance
    metadata.
-   `ConstValue`-style compile-time values already exist in the
    compiler's attribute/meta infrastructure.
-   `AlignedPtr<T,N>` was explicitly deferred from Phase 40 because
    const generics were not yet available.
-   Array literals currently still follow the transitional
    slice-producing behavior.
-   Phase 48 I3 is explicitly blocked on Phase 54.

Phase 54 therefore should **not** be implemented as an isolated parser
feature. It needs to connect the existing constant-evaluation,
generic-substitution, type/layout, MIR, ownership, GC metadata, and
backend systems into one coherent const-generic pipeline.

------------------------------------------------------------------------

## 2. Goals

Phase 54 is complete when TypedNative can:

1.  Declare generic parameters whose arguments are compile-time
    constants.
2.  Resolve, validate, substitute, compare, and canonicalize const
    arguments.
3.  Include const substitutions in generic instance identity.
4.  Monomorphize generic declarations using const arguments.
5.  Represent fixed-size arrays as first-class values.
6.  Construct `[T; N]` values without silently lowering them to slices.
7.  Index fixed arrays with the existing bounds semantics.
8.  Convert/slice fixed arrays according to the frozen array/slice
    rules.
9.  Preserve ownership, move, drop, relocation, and storage properties
    for array values.
10. Emit correct C and LLVM representations for every supported
    fixed-array case.
11. Support `AlignedPtr<T,N>` using the same const-generic machinery.
12. Preserve compatibility with existing const-int generics such as
    Phase 30's builtin-special-case dimensions.
13. Feed const-generic values into Phase 42 structural/meta facilities.
14. Unblock the remaining Phase 48 I3 implementation.
15. Replace the current transitional array-literal behavior with the
    final fixed-array semantics.
16. Provide differential and compile-fail coverage for all of the above.

------------------------------------------------------------------------

## 3. Non-goals

Phase 54 should **not** expand into unrelated generic or compile-time
features.

Explicit non-goals:

-   A general arbitrary compile-time programming language.
-   Runtime-dependent array lengths.
-   Making the type checker execute arbitrary user code.
-   General compile-time reflection beyond already-frozen Phase 35/38
    facilities.
-   Slice covariance; this remains a v1 non-goal.
-   A new optimizer or MLIR implementation.
-   A redesign of the generic monomorphization architecture already
    delivered by Phase 22.
-   General-purpose const evaluation beyond the bounded model already
    established by Phase 42.
-   Replacing `meta function` with const generics.
-   Introducing C++-style template semantics.

The existing TypedNative rule remains:

> **Type checking must not execute arbitrary user code.**

Const arguments must therefore be represented by compiler-owned constant
values/expressions and evaluated through the existing bounded
compile-time machinery.

------------------------------------------------------------------------

## 4. Current State and Required Closure

### 4.1 Already available

The implementation plan records these relevant capabilities as existing:

  Capability                                    Current state
  --------------------------------------------- ----------------------
  Generic type parameters                       Implemented
  Generic substitution / monomorphization       Implemented
  Canonical generic instance identity           Implemented
  Generic enum/layout support                   Implemented
  `[T; N]` type representation                  Existing
  `[T; N]` layout                               Correct
  C fixed-array typedef generation              Correct
  `const` declarations                          Implemented
  `meta function`                               Implemented
  Staging constants into array lengths          Implemented
  `T.Size` / `T.Align`                          Implemented
  `vec<T,N>` explicit compile-time dimensions   Implemented
  Generic methods                               Mostly implemented
  Generic methods with const parameters         Blocked on Phase 54
  `AlignedPtr<T,N>`                             Deferred to Phase 54
  Fixed-array value construction                Not complete
  General const-generic parameters              Not implemented

### 4.2 Known migration point

The plan explicitly records that:

> Array types/fields and their layout are correct, but array-literal
> construction still produces slices until the Phase 54/Phase 50
> migration.

Phase 54 therefore needs to establish the final distinction between:

-   a fixed-size array value: `[T; N]`
-   a dynamically sized/view-like slice: `[T]`

This distinction must remain visible throughout type checking, MIR,
ownership, and code generation.

### 4.3 Current implementation state (2026-10-05)

Increment **I1 — the const core** (spec §6) is landed and tested; the forward plan for every
increment is `docs/superpowers/plans/2026-10-05-phase54-full-increments.md`.

| Landed capability | Where |
|---|---|
| Canonical const value (fold + `N+0`/`0+N`/`N*1`; no reorder; no solving; overflow left unfolded) | `crates/ty/src/const_generic.rs` — `ConstValue`, `ConstTerm`, `ConstSubsts`, `MonoInstanceId`, `normalize`, `canonical_eq` |
| `const N: usize` parameter surface + a distinct resolver identity | `ast::GenericParam::const_ty`, `parser::parse_optional_generics`, `resolve::Res::const_params` |
| A generic application carries `GenericArgs { types, consts }` | `TyKind::Struct/Enum/Class/Interface` (interning hashes the whole payload) |
| Const-aware argument split + evaluation through the single `const_expr_value` producer | `Checker::lower_type_args`, `Checker::lower_const_arg`, `Checker::check_generic_call` |
| Instance identity keys on const arguments (registry + call tables) | `StructInstance::consts`, `push_struct_instance`, `call_substs`/`instances` |
| Argument-boundary diagnostics **E5402/E5403/E5406/E5407** + a negative-literal parser surface | `crates/ty/src/check.rs`, `crates/parser/src/pat_ty.rs` |
| The Phase 22 identity rule ("generic identity carries const substitutions") | Phase 22 rev 9, `docs/plans/CHANGELOG.md` (commit `eab38ca`) |

The spec §27 acceptance is met for both shapes: a generic instantiated at two const arguments
creates two concrete instances (`Fixed<i32, 3>`/`Fixed<i32, 4>` and `f<i32, 3>`/`f<i32, 4>` — `ty`
unit tests), plus a both-backend codegen differential.

Not started: the fixed-array **value** half (spec §6 I2–I3), the two backends, `AlignedPtr<T, N>`,
the Phase 42/48/50 integrations, and the full regression. The `[T; N]` / `Array<T, N>` dual
spelling is a Phase 1/3/42 §5 hook, not free implementation. Two latent caveats
(`struct_instance_fields`/`enum_payloads` key on type arguments only; `rewrite_type` copies rather
than substitutes a symbolic const term) are recorded in the plan.

------------------------------------------------------------------------

# 5. Implementation Strategy

Implement Phase 54 in dependency order rather than by surface syntax.

``` text
54.1 Const-value normalization
        ↓
54.2 Const generic parameters
        ↓
54.3 Const substitution + instance identity
        ↓
54.4 Const expressions / validation
        ↓
54.5 Fixed-array value semantics
        ↓
54.6 Array construction + literals
        ↓
54.7 Indexing + slicing
        ↓
54.8 Ownership / drop / relocation / GC
        ↓
54.9 AlignedPtr<T,N>
        ↓
54.10 C backend
        ↓
54.11 LLVM backend
        ↓
54.12 Phase 42 integration
        ↓
54.13 Phase 48 I3 integration
        ↓
54.14 Phase 50/S2 migration
        ↓
54.15 Differential + compile-fail closure
```

The compiler should reach a state where every stage agrees on the same
concrete const argument.

------------------------------------------------------------------------

# 6. 54.1 --- Const-Value Infrastructure

## Objective

Establish one canonical representation for a value used as a generic
const argument.

The implementation must distinguish:

-   an unevaluated constant expression;
-   an evaluated constant value;
-   a symbolic const parameter;
-   an invalid/non-constant expression.

### Required work

-   Reuse the existing `ConstValue` representation where appropriate.
-   Define the representation for a const generic parameter.
-   Define the representation for a const argument.
-   Define canonical equality for const values.
-   Define canonical serialization/display for diagnostics and instance
    names.
-   Define the supported const-value kinds.
-   Ensure integer widths/signs are preserved according to the frozen
    design.
-   Define how target-dependent values are handled or rejected.
-   Ensure values used in type identity cannot depend on runtime state.

### Required invariants

``` text
same type arguments + same const arguments
    => same generic instance identity

same source spelling but different normalized const values
    => canonicalized before identity comparison

runtime-dependent expression
    => rejected before generic instantiation
```

### Tests

-   Equal normalized constants.
-   Different constants.
-   Signed/unsigned mismatch.
-   Overflow.
-   Negative values where forbidden.
-   Non-constant expressions.
-   Constants produced by `const`.
-   Constants produced by Phase 42 `meta function`.
-   Diagnostic formatting.

------------------------------------------------------------------------

# 7. 54.2 --- Const Generic Parameter Model

## Objective

Add const parameters to the generic parameter environment.

The model should support declarations conceptually equivalent to:

``` text
function make<T, const N>(...) { ... }
```

and types such as:

``` text
Array<T, N>
```

using the exact surface syntax frozen by the Phase 54 specification.

### Required work

-   Extend generic parameter AST/HIR representation.
-   Extend generic parameter environments.
-   Assign a stable identity to each const parameter.
-   Track its declared value domain/type.
-   Add resolver support.
-   Add type-checking support.
-   Add const-parameter lookup.
-   Add diagnostics for missing/extra const arguments.
-   Add diagnostics for invalid const argument types.
-   Add diagnostics for unresolved const parameters.

### Important rule

A const parameter is a **generic parameter**, not a runtime variable.

It must therefore participate in generic substitution but must not
become a runtime local merely because its value is used in a body.

------------------------------------------------------------------------

# 8. 54.3 --- Const Substitution and Generic Instance Identity

## Objective

Extend the existing Phase 22 generic substitution machinery to include
const substitutions.

Current generic identity must evolve from:

``` text
Instance<T1, T2, ...>
```

to conceptually:

``` text
Instance<
    type_args = [T1, T2, ...],
    const_args = [C1, C2, ...]
>
```

### Required work

-   Extend generic substitution structures.
-   Extend substitution application through:
    -   types;
    -   expressions;
    -   array lengths;
    -   attributes where permitted;
    -   MIR metadata;
    -   generated declarations.
-   Extend monomorphization keys.
-   Extend instance deduplication.
-   Extend generated symbol/name identity.
-   Extend GC/drop metadata registration.
-   Ensure nested generic instantiations carry their const
    substitutions.
-   Ensure cross-module instantiations use the same canonical identity.

### Critical invariant

Two instantiations that differ only in a const argument must never
accidentally share:

-   layout;
-   MIR;
-   generated symbol;
-   array length;
-   metadata;
-   drop glue;
-   GC descriptor.

Conversely, equivalent canonical const arguments must deduplicate to one
concrete instance.

### Tests

At minimum:

``` text
Foo<i32, 4>
Foo<i32, 8>
```

must produce distinct instances.

Repeated requests for:

``` text
Foo<i32, 4>
```

must reuse one canonical instance.

------------------------------------------------------------------------

# 9. 54.4 --- Const Expression Evaluation and Validation

## Objective

Connect const-generic arguments to the existing bounded compile-time
evaluation system.

### Required work

Support the expression forms explicitly permitted by the Phase 54
specification.

The implementation must distinguish:

``` text
const argument
    ↓
validate allowed expression
    ↓
evaluate
    ↓
normalize
    ↓
canonical ConstValue
```

### Validation requirements

Reject:

-   runtime values;
-   effectful expressions;
-   calls that are not allowed in the const model;
-   unresolved names;
-   invalid arithmetic;
-   overflow where the selected type cannot represent the result;
-   target-dependent expressions unless explicitly permitted.

### Phase 42 integration

The existing Phase 42 facilities for:

-   `const`;
-   `meta function`;
-   bounded evaluation;
-   staging values into array lengths;
-   `T.Size`;
-   `T.Align`;

must all produce compatible values.

There should be one semantic notion of the resulting compile-time value
rather than parallel representations.

------------------------------------------------------------------------

# 10. 54.5 --- First-Class Fixed-Array Value Semantics

## Objective

Finish `[T; N]` as a value type rather than only a layout/type
capability.

### Required semantics

A fixed array must have:

-   statically known length;
-   element type;
-   layout;
-   alignment;
-   ownership/storage semantics;
-   copy/move properties derived from its element type;
-   drop behavior derived from its element type;
-   relocation behavior derived from its element type.

### Structural properties

The implementation must correctly derive the existing TypedNative
properties:

``` text
Copyable
Movable
TriviallyRelocatable
FixedAddress
FixedAfterPin
NeedsDrop
Size
Align
```

for `[T; N]`.

The derivation must be based on the element type and array
representation, not on a special-case compiler shortcut.

### Zero-length arrays

The implementation must explicitly test `N = 0`.

This includes:

-   size;
-   alignment;
-   construction;
-   indexing diagnostics;
-   drop;
-   relocation;
-   ABI;
-   backend output.

------------------------------------------------------------------------

# 11. 54.6 --- Array Construction and Literals

## Objective

Remove the transitional behavior where array literals are lowered as
slices.

The final implementation must distinguish fixed-array construction from
slice construction at the type level.

Conceptually:

``` text
[T; N] value
```

must remain an array value.

### Required work

-   Type-check array literals against expected `[T; N]`.
-   Infer `N` where the frozen surface permits inference.
-   Validate element count.
-   Validate element types.
-   Lower construction into HIR/MIR as a fixed-array construction.
-   Preserve element evaluation order.
-   Preserve move semantics for non-copy elements.
-   Emit correct construction in both backends.

### Error cases

At minimum:

-   too few elements;
-   too many elements;
-   incompatible element type;
-   moved value reused during construction;
-   unsupported implicit conversion;
-   inability to infer a required length.

### Regression target

Existing code that intentionally constructs a slice must continue to
produce a slice through the explicit/frozen slice construction
mechanism.

Phase 54 must not make `[T]` and `[T; N]` ambiguous.

------------------------------------------------------------------------

# 12. 54.7 --- Indexing and Slicing

## Objective

Make indexing and slicing of fixed arrays consistent with the final
value model.

### Indexing

For:

``` text
array[index]
```

the compiler must preserve the existing indexing semantics while
recognizing the statically known upper bound.

Where the existing diagnostics permit compile-time detection,
out-of-range constant indices should be rejected at compile time.

Runtime indices retain runtime bounds checks according to the existing
language rules.

### Slicing

A fixed array may produce a slice/view according to the frozen Phase 54
rules.

The implementation must make the conversion explicit in the type system:

``` text
[T; N] → [T]
```

is not the same operation as copying the entire array.

### Non-goal

Do not introduce slice covariance as part of this phase. The
implementation plan explicitly records it as a v1 non-goal.

------------------------------------------------------------------------

# 13. 54.8 --- Ownership, Move, Drop, and Relocation

## Objective

Integrate fixed arrays with the ownership machinery already implemented
in Phases 16, 28, 36, and 37.

### Required behavior

For:

``` text
[T; N]
```

the compiler must derive behavior from `T`.

Examples:

-   `[Copyable; N]` is copyable.
-   `[Movable; N]` is movable.
-   an array containing a `NeedsDrop` element requires drop glue.
-   relocation must respect `FixedAddress` / `FixedAfterPin`.
-   non-movable elements must prevent illegal relocation.

### Drop

For an array containing droppable elements:

``` text
drop(array)
```

must drop every initialized element exactly once.

This is particularly important for partially initialized construction
and future partial-move support.

### Partial moves

Phase 28 remains partially implemented, so Phase 54 should not invent a
new partial-move system.

Instead:

-   use the existing move-path machinery where supported;
-   preserve current feature gates/diagnostics;
-   document any array-specific deferral explicitly.

### Tests

Include arrays of:

-   scalar values;
-   structs;
-   tuples;
-   `Optional`;
-   `Result`;
-   slices;
-   generic structs;
-   types requiring drop;
-   pinned/non-relocatable types.

------------------------------------------------------------------------

# 14. 54.9 --- GC and Runtime Metadata

## Objective

Ensure fixed arrays remain correct when elements participate in
managed/traced storage.

### Required work

-   Ensure array element tracing is represented in heap metadata.
-   Ensure generic arrays receive concrete metadata only after
    monomorphization.
-   Ensure nested arrays are handled.
-   Ensure arrays containing slices/handles are traced correctly.
-   Ensure arrays containing no traced values do not acquire unnecessary
    tracing behavior.

### Important existing constraint

Phase 18 already established precise heap `TypeDesc` metadata, while
precise stack maps remain a v1 non-goal.

Phase 54 should integrate with the existing metadata model rather than
reopening the stack-map decision.

### Regression

Run GC-sensitive tests with an aggressive threshold, including the
existing style of:

``` text
TN_GC_THRESHOLD=1
```

where applicable.

------------------------------------------------------------------------

# 15. 54.10 --- `AlignedPtr<T,N>`

## Objective

Close the Phase 40 deferral for `AlignedPtr<T,N>` using the newly
available const-generic infrastructure.

### Required work

-   Define `N` as the alignment const parameter.
-   Validate that `N` is a legal alignment.
-   Validate power-of-two requirements if specified by the frozen
    design.
-   Integrate with `Layout`.
-   Preserve pointer/address invariants.
-   Preserve `trusted` boundary rules.
-   Ensure invalid alignment arguments fail during compilation.
-   Ensure the representation remains compatible with the existing
    pointer model.

### Tests

Include:

``` text
AlignedPtr<T, 1>
AlignedPtr<T, 2>
AlignedPtr<T, 8>
AlignedPtr<T, 16>
```

plus invalid alignment values.

The exact accepted values and diagnostics must come from the frozen
Phase 54 specification rather than being invented by the implementation.

------------------------------------------------------------------------

# 16. 54.11 --- C Backend

## Objective

Generate correct C for every supported fixed-array/const-generic case.

### Required work

-   Generic instantiation produces concrete C declarations.
-   `[T; N]` produces a concrete C array representation.
-   Nested fixed arrays are represented correctly.
-   Array fields are represented correctly.
-   Array parameters/returns follow the existing TypedNative ABI rules.
-   Const-generic symbols do not collide.
-   Drop/trace helper generation uses concrete instances.
-   `AlignedPtr<T,N>` generates the correct representation.

### Differential requirement

C output must remain deterministic for identical compiler inputs.

------------------------------------------------------------------------

# 17. 54.12 --- LLVM Backend

## Objective

Generate correct textual LLVM IR for the same concrete instances.

### Required work

-   `[T; N]` maps to the correct LLVM aggregate/array representation.
-   Correct alignment is emitted.
-   Nested arrays work.
-   Generic instances use distinct symbols where required.
-   Load/store/index operations use the correct element stride.
-   Drop/trace calls target the correct concrete instance.
-   `AlignedPtr<T,N>` respects its alignment contract.

### Cross-backend invariant

For equivalent programs:

``` text
C backend
    ≡
LLVM backend
```

in observable behavior.

Existing differential-test infrastructure should be reused rather than
introducing a Phase-54-specific test runner.

------------------------------------------------------------------------

# 18. 54.13 --- Phase 42 Structural Meta Integration

Phase 42 already stages compile-time values into array lengths.

Phase 54 must make that mechanism operate through the finalized
const-generic model.

### Required validation

Examples should cover the equivalent of:

``` text
const N = ...;

[T; N]
```

and generic forms where `N` is itself a const parameter.

The implementation must verify that:

``` text
const value
meta function result
const generic parameter
array length
```

all converge on the same normalized compile-time representation.

### Important regression

The Phase 42 staging machinery must continue to work after the generic
const model is introduced.

------------------------------------------------------------------------

# 19. 54.14 --- Phase 48 I3 Integration

Phase 48 explicitly identifies I3 as blocked on Phase 54.

Once const generics exist, implement the remaining generic-method
functionality.

### Required work

-   Allow methods/extensions to declare/use const generic parameters
    according to Phase 48's frozen specification.
-   Resolve receiver type arguments plus const arguments.
-   Include const substitutions in overload/instance identity where
    relevant.
-   Ensure generic method `where` predicates see the correct substituted
    const values.
-   Preserve existing extension activation rules.
-   Preserve existing generic-method diagnostics.

### Acceptance

A representative const-generic method must:

1.  parse;
2.  resolve;
3.  type-check;
4.  monomorphize;
5.  generate MIR;
6.  generate C;
7.  generate LLVM;
8.  execute correctly.

------------------------------------------------------------------------

# 20. 54.15 --- Phase 50 / S2 Array Migration

Phase 50 is marked Done with recorded deferrals, but S2 still identifies
the unresolved `Vec`/`Array` naming/representation and implementation
residuals as blockers.

Phase 54 should provide the fixed-array half of that migration.

### Required work

-   Identify every standard-library surface currently relying on
    transitional array literals.
-   Replace accidental slice construction with explicit fixed-array
    construction where required.
-   Ensure APIs expecting `[T; N]` receive actual fixed arrays.
-   Ensure APIs expecting `[T]` receive slices/views.
-   Resolve any `Vec`/`Array` naming conflict that depends on the final
    fixed-array value model.
-   Re-run the relevant P50-07 and P50-09 residual tests after
    migration.

Phase 54 should not silently absorb unrelated Phase 50 implementation
debt; only array/const-generic blockers belong here.

------------------------------------------------------------------------

# 21. Compiler Pipeline Checklist

Every Phase 54 feature should be checked through the complete pipeline:

``` text
Lexer
  ↓
Parser / AST
  ↓
Name resolution
  ↓
Generic parameter resolution
  ↓
Const expression validation/evaluation
  ↓
Type checking
  ↓
Generic substitution
  ↓
Monomorphization
  ↓
HIR
  ↓
MIR
  ↓
MIR verification
  ↓
Ownership / drop analysis
  ↓
GC/type metadata
  ↓
C codegen
  ↓
LLVM IR codegen
  ↓
clang
  ↓
Runtime / differential test
```

A feature is not complete merely because its parser and type checker
accept it.

------------------------------------------------------------------------

# 22. Diagnostics

Phase 54 should add diagnostics only where the existing diagnostic
taxonomy does not already provide an appropriate error.

Required diagnostic categories include:

-   invalid const argument;
-   non-constant argument;
-   missing const argument;
-   extra const argument;
-   const argument type mismatch;
-   invalid array length;
-   array literal length mismatch;
-   invalid alignment;
-   unresolved const parameter;
-   const evaluation failure.

New error codes should follow the project's existing diagnostic
numbering and registration conventions.

Do not invent new diagnostics when an existing generic/type/const
diagnostic already expresses the failure correctly.

------------------------------------------------------------------------

# 23. Test Matrix

## 23.1 Const generic basics

-   one const parameter;
-   multiple const parameters;
-   type + const parameters;
-   const parameter substitution;
-   nested generic instantiation;
-   cross-module instantiation;
-   repeated instantiation/deduplication.

## 23.2 Constant expressions

-   literals;
-   named constants;
-   supported arithmetic;
-   meta-function results;
-   invalid expressions;
-   overflow;
-   invalid types;
-   runtime-dependent values.

## 23.3 Fixed arrays

-   `[i32; 0]`;
-   `[i32; 1]`;
-   `[i32; 4]`;
-   nested arrays;
-   arrays of structs;
-   arrays of tuples;
-   arrays of generic types;
-   arrays containing traced values;
-   arrays requiring drop.

## 23.4 Construction

-   exact element count;
-   too few elements;
-   too many elements;
-   expected-type inference;
-   generic element construction;
-   non-copy element moves;
-   evaluation order.

## 23.5 Index/slice

-   constant index;
-   runtime index;
-   out-of-range constant;
-   runtime bounds failure;
-   full slice;
-   sub-slice;
-   nested slicing.

## 23.6 Properties

For representative element types, verify:

``` text
Size
Align
Copyable
Movable
TriviallyRelocatable
FixedAddress
FixedAfterPin
NeedsDrop
```

## 23.7 Backends

Every representative run-pass case should execute through:

-   C backend;
-   LLVM backend;
-   differential comparison.

## 23.8 Compile-fail

Every invalid semantic rule should have a stable compile-fail test.

------------------------------------------------------------------------

# 24. Regression Requirements

Before declaring Phase 54 complete, rerun the relevant existing suites
for:

-   Phase 22 --- generic substitution and instance identity;
-   Phase 30 --- const-int type arguments;
-   Phase 31 --- SIMD/const-width machinery;
-   Phase 35 --- structural type properties;
-   Phase 37 --- relocation;
-   Phase 40 --- trusted pointers/pinning;
-   Phase 42 --- const/meta staging;
-   Phase 45 --- generic/array-related diagnostics;
-   Phase 48 --- generic methods/extensions;
-   Phase 49 --- ABI and C interop;
-   Phase 50 --- dynamic collections and standard library;
-   Phase 51 --- standard-library consumers affected by array/slice
    typing.

Particular attention is required for the documented `ty::is_copy` /
structural `Copyable` discrepancy involving `Slice<T>`, because the
current plan explicitly assigns that owner to Phase 01/54.

------------------------------------------------------------------------

# 25. Acceptance Gates

Phase 54 should not be marked Done until all gates below pass.

### Gate A --- Const-generic identity

Two instantiations with different normalized const arguments produce
different concrete instances.

Equivalent normalized arguments deduplicate.

### Gate B --- Fixed-array value

A `[T; N]` value can be constructed, stored, passed, returned, indexed,
and dropped.

### Gate C --- No accidental slice lowering

A fixed-array literal remains `[T; N]` through HIR/MIR and codegen.

### Gate D --- Ownership correctness

Arrays containing movable/non-copyable/droppable values obey the
existing ownership and drop rules.

### Gate E --- GC correctness

Arrays containing managed/traced values are traced correctly.

### Gate F --- Both backends

C and LLVM produce equivalent observable behavior.

### Gate G --- Const/meta integration

Phase 42 constants and meta results can feed const-generic positions
where permitted.

### Gate H --- `AlignedPtr<T,N>`

The Phase 40 deferral is closed with compile-time validation.

### Gate I --- Phase 48

Phase 48 I3 can be implemented and its acceptance tests pass.

### Gate J --- Phase 50 migration

The fixed-array/slice boundary required by the standard library is
explicit and tested.

------------------------------------------------------------------------

# 26. Suggested Implementation Increments

**Status (2026-10-05).** The rows below are the original forward sketch. The reconciled increment
map, the per-increment tasks, and their statuses live in
`docs/superpowers/plans/2026-10-05-phase54-full-increments.md`: the const core (54.1–54.3) is
**landed**, 54.4 (validation) is **partial**, and the fixed-array value half, the backends,
`AlignedPtr<T, N>`, and the Phase 42/48/50 integrations are **not started**.

The phase should be landed in small increments that keep the compiler
buildable.

  ---------------------------------------------------------------------------
  Increment               Deliverable             Exit condition
  ----------------------- ----------------------- ---------------------------
  54.1                    Canonical const-value   Const values compare/hash
                          representation          deterministically

  54.2                    Const generic parameter Generic declarations can
                          AST/HIR/resolution      contain const parameters

  54.3                    Const substitution      Concrete instances receive
                                                  const substitutions

  54.4                    Const-aware instance    Different `N` values cannot
                          identity                alias

  54.5                    Const expression        Invalid/runtime-dependent
                          validation              arguments rejected

  54.6                    Fixed-array             `[T; N]` values survive
                          construction            HIR/MIR

  54.7                    Ownership/drop          Array properties and
                          integration             destruction are correct

  54.8                    Index/slice integration Fixed-array access is
                                                  complete

  54.9                    GC metadata             Traced array elements
                                                  survive collection

  54.10                   C backend               Fixed arrays work
                                                  end-to-end in C

  54.11                   LLVM backend            Fixed arrays work
                                                  end-to-end in LLVM

  54.12                   `AlignedPtr<T,N>`       Phase 40 deferral closes

  54.13                   Phase 42 integration    Const/meta staging uses
                                                  final model

  54.14                   Phase 48 I3             Const-generic
                                                  methods/extensions work

  54.15                   Phase 50 migration      Transitional array
                                                  construction is removed

  54.16                   Full regression         Existing phases remain
                                                  green
  ---------------------------------------------------------------------------

------------------------------------------------------------------------

# 27. Recommended First Implementation Slice

**Done (2026-10-05).** This slice is landed: the const core (54.1–54.3) plus the argument-boundary
diagnostics, with the §27 acceptance — two concrete instances — proven by `ty` unit tests and a
both-backend codegen differential. Every increment's task detail is in
`docs/superpowers/plans/2026-10-05-phase54-full-increments.md`.

The first code change should **not** be array literals.

Start with the smallest vertical slice:

``` text
const generic parameter
    ↓
const argument
    ↓
canonical ConstValue
    ↓
generic substitution
    ↓
instance identity
    ↓
one trivial monomorphized function
```

For example, the first acceptance program should conceptually
demonstrate:

``` text
generic<T, const N>
```

being instantiated at two different `N` values and proving that the
compiler creates two concrete instances.

Once this works, `[T; N]` becomes an ordinary consumer of the mechanism
rather than the mechanism itself.

------------------------------------------------------------------------

# 28. Implementation Risks

## 28.1 Duplicated constant representations

**Risk:** Phase 42, attributes, type arguments, and generic
instantiation develop separate constant representations.

**Mitigation:** establish one canonical representation and conversion
boundary.

## 28.2 Generic identity bugs

**Risk:** `Foo<T, 4>` and `Foo<T, 8>` accidentally share metadata or
codegen.

**Mitigation:** make const substitutions part of the canonical
monomorphization key before adding more surface syntax.

## 28.3 Array/slice conflation

**Risk:** fixed arrays continue to silently lower to slices.

**Mitigation:** add an explicit MIR/value representation and
differential tests before migrating library code.

## 28.4 Backend divergence

**Risk:** C and LLVM independently implement array semantics.

**Mitigation:** use shared type/layout/MIR information and require
differential tests for every new operation.

## 28.5 Over-expanding const evaluation

**Risk:** Phase 54 turns into an implicit compile-time interpreter
project.

**Mitigation:** reuse Phase 42's bounded model and reject capabilities
outside the frozen specification.

------------------------------------------------------------------------

# 29. Definition of Done

Phase 54 is **Done** when:

-   const generic parameters are part of the language's normal generic
    model;
-   const substitutions participate in canonical generic identity;
-   `[T; N]` is a first-class value type;
-   array construction no longer silently creates slices;
-   indexing and slicing obey the frozen rules;
-   ownership/drop/relocation/GC behavior is correct;
-   `AlignedPtr<T,N>` is implemented;
-   Phase 42 integration works;
-   Phase 48 I3 is unblocked and implemented;
-   the relevant Phase 50/S2 array migration is complete;
-   C and LLVM agree on observable behavior;
-   compile-fail and run-pass coverage exists for the semantic
    boundaries;
-   the complete regression suite for the dependent phases passes.

The phase should retain explicit deferrals only where the Phase 54
specification itself identifies them as non-goals or future work.

------------------------------------------------------------------------

# 30. Post-Phase 54 Position

After Phase 54, the project should no longer treat const generics as a
missing type-system primitive.

The expected state is:

``` text
Generic types
        +
Const generic values
        +
Structural/meta evaluation
        +
Fixed-size arrays
        +
Generic methods
        +
Low-level layout/pointer facilities
        ↓
A coherent compile-time parameter model
```

At that point, the highest-value work should shift toward **closing the
remaining partial phases and validating TypedNative by implementing
substantial software**, particularly the self-hosting compiler track,
rather than continuing to add isolated type-system machinery.

Phase 54 is therefore a **bridge phase**: it closes a foundational
language gap and enables several already-designed features to become
fully executable.
