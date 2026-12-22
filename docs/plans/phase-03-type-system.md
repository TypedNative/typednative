# Phase 3 — Type System

> **Revision:** 38 · **Spec:** frozen
> **Implementation status:** Partial (rev 38: the `[T] -> Slice<T>` view conversion (§5.9a, Phase 54 54-B1) and the annotated `string -> String` conversion (§5.11 item 6) are **implemented**; §5.10 is a standing rule with no operation to check yet) — detalhes e histórico: [`docs/status/phase-03.md`](../status/phase-03.md)

<!-- revision-notes -->
> **Revision:** 38 (frozen) - rev 38 (2026-11-20, spec change; §5.9a (Phase 54 54-B1) and §5.11 item 6 **implemented**, §5.10 a standing rule; Phase 54 54-B1): §5.9a states the `[T] -> Slice<T>` conversion at the §5.9 sites with the named-owner loan and the literal-temporary rule (a named owner at a `move Slice<T>` parameter is E5410; only the literal is the temporary case). §5.10 states that `string` is **UTF-8 text by construction** and gives the boundary rule (byte-offset slicing/`as_bytes`-to-text checks codepoint boundaries or is `trusted`; `io`/`encoding` decoders validate and return `Result`; a future FFI C-string entry does the same or is `trusted`; today `string` is not a direct C value). §5.11 adds the annotated `let s: String = <string expression>` conversion (copy-first through Phase 50 `String.with_capacity` + the internal aborting `push_bytes_unchecked`; only a fresh compiler temporary is released; a named source stays usable) and keeps slicing/indexing/`as_bytes` on `string` rejected for now. No Rust is part of this revision.
>
> **Revision:** 37 (frozen) - rev 37 (2026-11-21, spec change): §5.12 item 1 adds the integer operators `+`, `-`, `*`, `/`, `%`, `&`, `|`, `^`, `<<`, `>>` and the unary `-` to the operands of a static `if` condition; an operation that cannot fold (overflow, division by zero, shift out of range) leaves an ordinary run-time `if` and reports nothing. Earlier: rev 36 (2026-11-20, spec change; **specified, not implemented**): §5.13 types the assertion functions of `core.testing`: `assert(condition: bool [, message: string])` and> `assert_eq(actual: T, expected: T [, message: string])` with `T: Equatable` (E0301 otherwise); both are usable in any
> function, always active, and terminate through the Phase 53 §2.9 mechanism writing `typednative: assertion failed at
> <file>:<line>` to stderr (the runtime entry `tn_assert_fail`). `assert_eq` prints the operands when they have a textual
> form and the type and location otherwise; it is never E0313. No `Display`/`Debug` protocol is added. Nothing is
> implemented; the class stays Partial.
>
> **Revision:** 35 (frozen) - rev 35 (2026-11-18, spec change, A50-values-protocols-09): `void` is the one spelling of the unit
> type (§4 `Unit`) and `()` is its value; an empty tuple in a **type position** is **E0301** with a note naming `void`.
> `Ok(())` is the success of `Result<void, E>`. Tuples of two or more elements are unchanged. Earlier: rev 34 (2026-11-14, spec change; **specified, not implemented**): §5.12
> defines the **static `if`**. An `if` whose condition is a compile-time constant (literals, `const`
> values, compiler-known values - including the target facts of Phase 33 §13 - and the comparison and
> boolean operators over them) type-checks **both** arms under the ordinary rules and lowers **only the
> selected arm**; a symbol referenced only from the other arm is not referenced by the program. Ordinary
> `if` rules, `when` and every existing diagnostic are unchanged. Design: `docs/design/c-interop-build-design.md` §6.
>
> **Revision:** 33 (frozen) - rev 33 removes `loop` from the statement forms (§5.6 already
> checks every loop body in a new scope; the sentence names the forms): `while (true)` is the
> infinite loop and `loop { ... }` is no longer part of the language (Phase 01 rev 20). No
> checking rule changed - `break`/`continue` outside a loop is still **E0312**.
> **Revision:** 32 (frozen) - rev 32 (S17, 2026-11-12) re-decides §5.10: `string` is
> `Copyable` and has no drop obligation (its buffer is allocator-owned; a copy is a
> second handle to the same immutable bytes). The duplication-by-`clone` paragraph is
> retired because a copy duplicates. No other rule changed.
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 31 (frozen) — rev 31 (owner request 2026-11-10, surface review items A1, A3 and B2: (A1) a fixed array `[T; N]` is accepted where a `read` (or unmarked) `Slice<T>` parameter of the same element type is expected, as if written `a[..]`; a `write` or `move` slice parameter stays explicit (E0301). (A3) an unannotated closure parameter takes its type from the expected function type of an annotated `let` or of a `return`, as it already did for a call argument; with no expected type it is still E0301. (B2) an expression statement whose value is a `Result` is the warning **W0302**; `let _ = expr;` evaluates the expression and binds nothing, and is the explicit discard (the value lives to the end of the scope, as any `let` does)). Earlier: rev 30 (owner request 2026-11-10, surface review items A5 and A9: `value is .Variant` names a variant of the scrutinee's own enum (the leading dot marks it; E0202 for an unknown variant, E0301 for a non-enum scrutinee), and `type Name = Type;` declares a module-local alias that is replaced by its target wherever it is named (a cycle is E0202, a duplicate name E0203; an alias is not exported and has no parameters in v1)). Earlier: rev 29 (P52-02, owner decision 2026-11-07): the "no implicit numeric conversion" rule (§5.3, invariant 4, frozen decision 3) gains the exact exception Phase 52 specifies. A **lossless** numeric widening is implicit where a value meets a type (an argument, a `let` annotation, a `return`, an assignment or compound assignment, a struct field initializer, an array-literal element), and mixed-width arithmetic and comparison take the lossless common type of their operands. Lossless means every source value is representable in the target: a wider integer of the same signedness, an unsigned to a strictly wider signed, `f32 -> f64`, and an integer to a float whose significand holds its whole domain (`i8`/`i16`/`u8`/`u16 -> f32`, up to `i32`/`u32 -> f64`). Everything else stays **E0301**: narrowing, a change of sign at equal width, `i32 -> f32`, `i64 -> f64`, `i64 + u64`, `i64 + f64`, and any pair involving `usize`/`isize` (their width is the target's). The full rule, with its tables, is Phase 52 §2.16. A literal still takes the type its context gives it (§5.3), so `let a: i8 = 100` and `a_i16 + 1` are unchanged.
>
> **Revision:** 28 (frozen) — rev 28 aligns the text with the implementation; (A03-11, A03-14) **E0309** (a condition that is not `bool`) is emitted, by `if`, `while` and guards, and the DoD of §9.2 holds; **E0308** (pattern/scrutinee mismatch) has no emitter, that mismatch being reported as E0301. The banner claim that E0311 (non-exhaustive `match`) is deferred is obsolete: E0311 is emitted for enums, `bool`, optionals, results and tuples (Phase 46 owns the algorithm). CHANGELOG 2026-11-06.
>
> **Revision:** 27 (frozen) - rev 27 makes a `read` binding unassignable: reassigning a parameter (explicit or default `read`), a `let read` binding, a `for` element/index variable or a binding of an `if let` / `while let` / `match` / `for` pattern is **E0305** (A09-11); the corpus had no such program. No accepted program in the corpus changes meaning. CHANGELOG 2026-11-04.
>
> **Revision:** 26 (frozen) - rev 26 documents the meaning the checker gives **E0302** and **E0307** (A52-04): E0302 is "unknown field, or a member/operation the operand's type does not provide" (a builtin method, a conversion or a raw-pointer operation applied to the wrong kind of type), and E0307 is "`try` on a target that is neither `Result<T,E>` nor `T?`", and also a builtin or compiler-known function called with the wrong number or shape of arguments. No behaviour changed; the table now says what the code does.
>
> **Revision:** 25 (frozen) - rev 25 makes the expected type decide `lhs ?? none` when `lhs` is a nested optional (`T??`): at a §5.9 site whose type is `T?` the first §5.4n rule applies (result `T?`, flattening one layer), whose type is `T??` the second; W0301 is reported only when no expected type decides. Additive: nothing that compiled changes meaning (A03-22).
>
> **Revision:** 24 (frozen) - rev 24 adds the warning **W0301** for `lhs ?? none` when `lhs` is a nested optional (`T??`) and the right operand is the bare `none` literal, which fits both forms of §5.4n. The checker keeps taking the second form; nothing changes meaning and the tie-break rule stays open (A03-22).
>
> **Revision:** 23 (frozen) - rev 23 spells the enum-variant test `value is Enum.Variant` (the tag test of §5.7 `refine`; another enum's variant is false, an unknown variant is E0202, a non-enum scrutinee is E0301) and rejects a nested optional scrutinee `T??` (E0301); a `Result` is not a testable scrutinee. No other rule changed.
>
> **Revision:** 22 (frozen) - rev 22 gives the builtin `string` the methods `len(read self): usize` (byte length) and `is_empty(read self): bool`, and defines `==`/`!=` on `string` as byte equality; ordering on `string` is E0301; slicing, `as_bytes` and conversions stay undefined (§5.11). CHANGELOG 2026-10-24.
>
> **Revision:** 21 (frozen) - rev 21 makes `??` on a non-`Copy` field follow
> the `--partial-moves` gate of phase 28 §5.2 (rev 11): a local `lhs` is a
> whole-local move with no gate, a non-`Copy` field is **E0012** off /
> `Rvalue::MoveField` on, a `Copy` field stays a copy, and a nested/non-local
> projection stays the **E2509** boundary (accepted narrowing). The design §14
> example `user.nickname ?? "Anonymous"` therefore requires `--partial-moves`
> or `clone`. `??` adds no gate of its own and no ownership rule.
> **Revision:** 20 (frozen) - rev 20 makes `??` **consume** its left operand
> (exactly like `let x = lhs;`) and lowers it as a by-value `match`
> (`some(v) => v` / `none => rhs`), not as an `if let`. `if let` borrows its
> scrutinee; `??` consumes it. The `some` arm moves the payload out
> (`Rvalue::MovePayload`), a field projection is a partial move, and a `Copy`
> payload stays a copy; the rev-19 "`Copy` payload only"/**E2510** residual is
> removed. Laziness, right-associativity, precedence and the two **E0301**
> errors are unchanged. Recorded in `docs/plans/CHANGELOG.md`.
> **Revision:** 19 (frozen) - rev 19 specifies `??` coalescing: the left
> operand must be `Optional(T)`, the two result rules are `T? ?? T -> T` and
> `T? ?? T? -> T?`, there is no truthiness (`0 ?? 10` is **E0301**), the right
> operand is evaluated only on `none`, and neither operand is a §5.9 widening
> site. Recorded in `docs/plans/CHANGELOG.md`.
> **Revision:** 18 (frozen) - rev 18 makes **E0305** cover a non-place assignment
> target (`1 = 2`, `f() = 3`, `a + 1 = 3`, `(1) = 2`, `3 += 4`): §5.5b already
> required a mutable place, the checker now reports it at the target instead of
> MIR's internal E9002. Recorded in `docs/plans/CHANGELOG.md`.
> **Revision:** 17 (frozen) - rev 17 makes runtime integer arithmetic trap
> (D3/RC-10): `+`/`-`/`*` overflow, `/`/`%` by zero, `MIN / -1`, and a shift
> count >= the width **abort** (`tn_arith_trap`), matching the constant
> evaluator's E0314; `wrapping_*`/`saturating_*` opt out. Recorded in
> `docs/plans/CHANGELOG.md`.
> **Revision:** 16 (frozen) - rev 16 owns the duplication of a `string` (§5.10): `string` is neither `Copy` nor `Copyable`, and its duplication is the explicit `string.clone(read self) -> string`, which allocates and is rejected with E5005 on a freestanding target. rev 15 owns the optional widening rule and its single list of coercion sites (§5.9): a `T` widens to `T?` at a fixed list of sites where the expected type is known, one level only, with no implicit unwrap. It is the only place the list is written; Phase 27 §5.5/§5.6 and Phase 46 refer to it for optionals. rev 14 replaces postfix expression `?` propagation
> with required extraction `try expression else …` (§5.4; the `T?` optional type
> is retained; E0307 reworded and E0315–E0317 added; error composition via the
> Phase 48 `Result.map_error` generic extension). rev 13 closes G17: the constant evaluator folds
> against the destination/contextual integer type (contextual unsigned
> arithmetic, source-signedness of folded scalar storage including nested
> aggregate leaves and generic-struct globals, and numeric generic
> substitutions), rejecting out-of-range values as E0314 instead of truncating
> or wrapping. rev 12 checks folded integer arguments from
> expressions and references against `meta function` parameter types before
> execution. rev 11 checks direct integer-literal arguments to
> `meta function` calls against their declared parameter types before folding.
> rev 10 applies folded integer range checking to
> `meta function` compound assignments, retaining signed/unsigned type and
> aborting overflow. rev 9 reports E0314 for nested folded-initializer
> literals whose magnitude exceeds `u64::MAX`. rev 8 reports E0314 for folded integer arithmetic
> exceeding the evaluator's signed or unsigned 64-bit representation. rev 7 checks integer leaves of structurally
> matching folded program-storage aggregates against their destination
> field/element types; out-of-range leaves report E0314. rev 6 extends **E0314** to compile-time folded
> `const`, global, and local-static integer initializers whose value does not
> fit the declared integer type (G17). rev 5 rewords **E0313**: a concrete composite
> (struct, tuple, fixed array, slice) whose components all have a textual
> form interpolates normally (Phase 7 §4.8/Phase 8 §5.10); the diagnostic
> remains for values with a non-stringable component and for unconstrained
> generic parameters at the template definition. rev 4 adds contextual integer-literal range
> validation and **E0314**. rev 3 adds **E0313**: interpolating a composite
> value was rejected outright (no defined textual form; made the Phase 7/8 limitation
> explicit instead of emitting invalid codegen). rev 2 adds the 2026-09-17 surface: `??` Optional
> coalescing (lazy, no truthiness), contextual enum variant inference
> (`.Variant` against an expected type; error without one), full-pattern `for`
> bindings, and `match` as an expression (guards, `else`, `|` or-patterns).
> `where T.<Property>`/`when` structural reasoning is Phase 35/42.
> **Dependencies:** Phase 2

</details>
> **Dependencies:** Phase 2
> **Inputs:** AST + `DefTable` + `Resolution`
> **Outputs:** type constructor table, per-node types, narrowing results, type diagnostics
> **Estimate:** 4–6 weeks

---

## 1. Objective

Assign a type to every expression, statement, parameter, and binding using **local inference**, enforce strong static typing, implement explicit nullability, `Result`, ranges, and **flow-sensitive narrowing**, and reject invalid programs. Widening/inference stays local: no global type inference.

---

## 2. Scope

**In scope**
- Type representation and interning.
- Bidirectional/local type checking.
- Unification for inference variables (local).
- Literal defaulting.
- Nullability (`T?`) and `Result<T,E>`.
- `bool`-only conditions (no truthiness).
- Range typing.
- Narrowing (`is`, `if let`, `while let` patterns).
- Pattern type checking.

**Out of scope**
- Layout/size computation (Phase 22).
- Ownership/access/storage (Phases 9+).
- Interfaces/classes/variance (Phases 24–27).

---

## 3. Data model

<a id="P03.3.1"></a>
<a id="P03.3.3"></a>
```text
TyId = opaque integer
TyKind =
  | Bool
  | Int(IntTy)                    // i8 i16 i32 i64
  | Uint(UintTy)                  // u8 u16 u32 u64
  | Float(FloatTy)                // f32 f64
  | Char
  | Str                           // builtin string
  | Unit                          // void (the only unit spelling; `()` is the value, E0301 as a type)
  | Never                         // bottom
  | Struct(DefId, Substs)
  | Enum(DefId, Substs)
  | Tuple(List<TyId>)
  | Array(TyId, Const)            // fixed-length
  | Slice(TyId)
  | Func(FnSig)
  | Optional(TyId)
  | Result(TyId, TyId)
  | Range(TyId, inclusive: bool)
  | Unknown                       // the safe dynamic type
  | Param(DefId)                  // generic parameter
  | Infer(InferVar)
  | Error                         // poisoned

Substs       = List<TyId>
FnSig        = { params: List<TyId>, ret: TyId, generics: List<DefId> }
Const        = integer literal (lengths only for now)

TypeTable    = { interner: Map<TyKind, TyId>, kinds: Map<TyId, TyKind> }
TypeVarState = sum { Unresolved | Resolved(TyId) }

NarrowEnv    = Map<NodeId, TyId>       // refined type per occurrence
```

### Type equivalence
<a id="P03.3.2"></a>
`TyId` equality is structural. Interning guarantees `a == b` iff the types are structurally identical. `Substs` are compared element-wise.

---

## 4. Interfaces

<a id="P03.4.1"></a>
```text
check(crate, defs, res, source_map) -> { types: Map<NodeId, TyId>, narrow: NarrowEnv, errors }
Ctx.type_of(NodeId) -> TyId
Ctx.type_of_def(DefId) -> TyId
unify(a: TyId, b: TyId, at: Span) -> Result<void, Diagnostic>
```

**Postconditions**
<a id="P03.4.2"></a>
- Every expression has a `TyId` (possibly `Error` after a diagnostic).
- No `Infer` variable survives a function body (all resolved or defaulted).
- Narrowing never writes to ownership/access/storage structures.

---

## 5. Algorithm

### 5.1 Interning
```text
intern(kind):
    if kind contains TyIds: fully intern children first
    if interner has kind: return existing id
    id = fresh; interner[kind] = id; kinds[id] = kind; return id
```
`Error` is a single interned type. `Unknown` is a single interned type.

### 5.2 Unification
<a id="P03.5.2"></a>
```text
unify(a, b, span):
    a = resolve(a); b = resolve(b)
    if a == b: return
    if a is Infer(v): bind v = b (with occurs check); return
    if b is Infer(v): bind v = a; return
    if both are same constructor:
        unify fields pairwise (Struct/Enum also unify Substs)
        return
    if a == Never or b == Never: return        // bottom is compatible
    fail E0301(expected=a, found=b, span)
```
`resolve` follows `Resolved` chains with path compression. Occurs check prevents infinite types.

### 5.3 Literal defaulting
<a id="P03.5.3a"></a>
- Integer literals start as `Infer`; if still unresolved at end of body, default to `i32`.
- Float literals default to `f64`.
- A literal unified with a concrete numeric type adopts it.
<a id="P03.5.3b"></a>
- After inference/defaulting, an integer literal must fit its resolved integer
  type. A nonnegative `u64` literal may use values through `2^64 - 1`.
  Unary minus on a literal permits the magnitude of the signed minimum
  (`2^(N-1)`) for the resolved signed width. An out-of-range value is E0314.
<a id="P03.5.3c"></a>
- A compile-time folded integer initializer for `const`, global, or local
  `static let` must also fit its declared integer type. An out-of-range folded
  result is E0314, not a silently truncated stored value or a runtime-only
  initializer. This rule applies before materializing the storage value.
<a id="P03.5.3d"></a>
- If folded integer addition, subtraction, multiplication, or unary negation
  exceeds the evaluator's signed `i64` or unsigned `u64` representation,
  report E0314 at the arithmetic expression rather than a generic
  non-constant initializer error. Division by zero retains its existing
  constant-evaluation diagnostic.
<a id="P03.5.3e"></a>
- An integer literal nested within a folded initializer whose magnitude
  exceeds `u64::MAX` reports E0314 at the literal, even when the surrounding
  expression or aggregate cannot be folded after that literal.
<a id="P03.5.3f"></a>
- Integer compound assignment inside a folded `meta function` uses the
  operand's signed or unsigned type. Overflow in addition, subtraction, or
  multiplication reports E0314 at the assignment and stops that evaluation;
  the previous value must not be returned as if the assignment succeeded.
- A direct integer-literal argument to a folded `meta function` must fit the
  declared integer parameter type even when the body does not use the
  parameter. An out-of-range literal is E0314 at the argument and aborts the
  fold before parameter binding.
- A folded integer argument from an expression, `const` reference, or nested
  `meta function` result must also fit the declared integer parameter type
  before binding. An out-of-range value reports E0314 at the argument even
  when the body does not use that parameter.
<a id="P03.5.3g"></a>
- For a structurally matching folded global or local-static aggregate, apply
  that range rule recursively to each integer field or element using its
  declared destination type. An out-of-range leaf is E0314 at the initializer;
  aggregate shape or non-integer type mismatches retain Phase 45 E4502.
<a id="P03.5.3h"></a>
- No implicit conversion between numeric types, except the exact (lossless) widening and the lossless common operand type of Phase 52 §2.16 (rev 29); every other mixed pair is E0301.
<a id="P03.5.3i"></a>
- **Runtime integer arithmetic (rev 17, D3/RC-10).** At runtime, a **scalar**
  integer `+`/`-`/`*` overflow (signed or unsigned), `/`/`%` by zero, `MIN / -1`,
  and `<<`/`>>` with a count ≥ the operand width **abort** with a message
  (`tn_arith_trap`), exactly as the constant evaluator reports E0314 — never a
  silent wrap or an undefined result. `wrapping_*`/`saturating_*` are the
  explicit opt-outs. C and LLVM must produce the same abort at `-O0` and `-O2`
  (phase 34 §6.5/§9.3). The overflow behaviour of a **vector** integer operation
  (`vec`/`mat`/`simd` element arithmetic) is not defined by this revision.

### 5.4 Expression checking (selected rules)
<a id="P03.5.4a"></a>
<a id="P03.5.4b"></a>
<a id="P03.5.4c"></a>
<a id="P03.5.4d"></a>
<a id="P03.5.4e"></a>
<a id="P03.5.4f"></a>
<a id="P03.5.4g"></a>
<a id="P03.5.4h"></a>
<a id="P03.5.4i"></a>
<a id="P03.5.4l"></a>
<a id="P03.5.4m"></a>
```text
Path(local)        -> type_of_def(def)
Binary(op, l, r)   -> require both numeric and equal; result = operand type;
                      comparison ops -> Bool
                      Coalesce(l, r): see §5.4n
Unary(-, x)        -> numeric; Unary(!, x) -> Bool; Unary(~, x) -> integer
Call(f, args)      -> f : Func(sig); arity match; unify arg types;
                      result = sig.ret; Ok/Err -> Result
Field(base, name)   -> base type must be Struct/Enum/Tuple;
                      resolve field index; result = field type (E0206 if absent)
Index(base, idx)   -> base Array/Slice; idx integer; result = element type
StructLit(path)    -> all fields provided exactly once; unify each
Template(parts)    -> each interp unifies to a printable type; result = Str
Is(scrut, ty)      -> scrut must be Unknown/Enum/Optional-compatible; result Bool
                      (rev 23: not a `Result`, not a nested optional `T??` - E0301;
                      `scrut is Enum.Variant` is the tag test - see §5.7)
TryElse(e,res)     -> e : Result(T,E) or Optional(T); success result = T
                      `.Ok(v)` / present -> v : T
                      residual of `T?` is `none` (no payload)
                      `else (let error) { … }` binds error : E — Result(T,E) only;
                          binding a residual payload for `T?` is E0316
                      `else return` propagates none / `.Err(error)` unchanged;
                          an incompatible residual error type is E0317 (suggest
                          explicit `Result.map_error`; never an implicit conversion)
                      fallback `else { … }` / `else expr` unifies with T; a diverging
                          `else` (return/break/continue) has type Never
                      a target that is neither Result(T,E) nor Optional(T) is E0307;
                          a missing `else` is E0315
Block/If           -> unify branch results; If cond : Bool
Closure            -> infer from body (fully in Phase 17); here treat as Func
Range(start,end)   -> numeric bounds unify; result = Range(operand, inclusive)
ResultCtor         -> Result(operand, fresh E) / Result(fresh T, operand)
```

<a id="P03.5.4n"></a>
**Coalescing `lhs ?? rhs` (rev 20).** The left operand must be an optional;
there is no truthiness and the operator never tests a non-optional value for
truth. With `lhs : Optional(T)`:

```text
T? ?? T  -> T
T? ?? T? -> T?
```

The right operand is checked against exactly `T` in the first rule and exactly
`T?` in the second. When `T` is itself optional, a bare
`none` right operand fits both rules, and **the expected type decides** (rev 25):
where the context fixes the type of the expression (an annotated `let`, a
`return`, an assignment, a call argument), an expected `T?` selects the first
rule (result `T?`; `Some(Some(v))` gives `Some(v)`, `Some(None)` and `None` give
`None`, so one layer is flattened) and an expected `T??` selects the second
(result `T??`, the left operand unchanged). An expected type that fits neither is
the ordinary **E0301**. With no expected type the second rule is taken and the
warning **W0301** is reported at the `none`; the result does not change. A typed
right operand fits one rule only and never warns. `??` is **not** an optional-widening site: §5.9 does not
list it, so it does not accept a `T` where `T?` is the rule's right side, and it
does not unwrap implicitly. A right operand matching neither is the ordinary
mismatch **E0301** at the right operand. A left operand that is not an optional
is also **E0301**, with the message `` `??` requires an optional left operand ``
and the found type at the left operand; no new diagnostic code is added.
`0 ?? 10` is the canonical error (the left operand is `i32`, not an optional).

**Laziness.** Evaluation is lazy: `rhs` is evaluated only when `lhs` is `none`.
A side effect in `rhs` must therefore not run on the `some` path. The `T?`
result keeps the `some` payload wrapped once.

**Consumption.** `lhs` is **consumed**, exactly as a `let` binding consumes its
initializer: it moves the left operand. A place operand is moved (and the place
is no longer usable), a field projection is a partial move of that field — the
remaining fields stay readable, while using the whole aggregate is the existing
**E2508** ("use of a partially moved aggregate") — a `Copy` operand is copied,
and consuming a `read`/`write` binding is the existing **E2510**. `??` adds no
ownership rule of its own; it applies the ordinary consuming-use rules of
Phase 09/28.

**The partial-move gate (rev 21).** A non-`Copy` field consumed in a value
position is a partial move under **`--partial-moves`** (phase 28 §5.2 rev 11),
and `??`'s left operand is such a value position. Therefore:

- a **local** `lhs` is a whole-local move — no gate;
- a **non-`Copy` field** `lhs` is **E0012** with the flag off and
  `Rvalue::MoveField` with it on;
- a `Copy` operand (including a `Copy` field) stays an ordinary copy;
- a **nested/non-local projection** is outside the bounded slice of phase 28
  §13.6 and reports **E2509**.

`??` adds no second gate: the value-position rule is the single enforcement
point. The design §14 example `user.nickname ?? "Anonymous"` is a non-`Copy`
field and therefore requires `--partial-moves`, or `user.nickname.clone()`
when the field must stay owned.

**`if let` borrows its scrutinee; `??` consumes it.** The two forms are not
interchangeable. An `if let` binds the payload as a `read` binding, so the
source keeps its drop obligation; `??` moves the payload into the result and the
source loses it.

**Lowering.** `lhs` is evaluated once and lowered as a **by-value `match`**, not
as an `if let`:

```text
lhs ?? rhs  ==>  match lhs { some(v) => v,        // T? ?? T  -> T
                             none    => rhs }     // rhs only here (lazy)

lhs ?? rhs  ==>  match lhs { some(v) => some(v),  // T? ?? T? -> T?
                             none    => rhs }
```

The scrutinee is moved into the `match` temp by the same initializer path a
`let` uses (a place operand is moved, a `Copy` operand is copied, and a field
projection is a partial move — gated by `--partial-moves` as above). The `some` arm extracts the payload **by move**,
using the same consuming extraction required extraction uses
(`Rvalue::MovePayload`), and binds it as the result — or wraps it once as
`some(payload)` for the `T?` result. A `Copy` payload is an ordinary read.

There is no **E2510** residual for `??`: both result shapes produce a value for
a non-`Copy` payload. The rev-19 canonical residual
`let x: string? = none; let y: string = x ?? "fallback";` is accepted by rev 20;
the rev-19 "`Copy` payload only" limitation does not hold.

### 5.5 Statements
<a id="P03.5.5a"></a>
- `Let` with annotation: unify init with annotation. Without annotation: infer from init; require an init unless the type is `Optional` (default uninitialized `Optional` is **not** implied — require init).
<a id="P03.5.5b"></a>
- Assignment `lhs = rhs`: `lhs` must be a mutable place (plain owner local, or a `write` access, or a field through a mutable place); unify types; **invalidate narrowing** for `lhs`. A target that is not a place at all (a literal, a call, an arithmetic expression, …) is **E0305** at the target (rev 18). A binding declared `read` is not a mutable place: assigning to a parameter (`read` is the default), to a `let read` binding or to the variable of a `for` loop is **E0305** at the target (rev 27); a binding introduced by an `if let`, `while let` or `match` pattern, or by a destructuring `for` pattern whose loop access is `read` (the default), is `read` as well (rev 27).
<a id="P03.5.4j"></a>
<a id="P03.5.4k"></a>
- `Return(e)`: unify `e` with function return type.
- `while`/`for` bodies: check in a new scope.
<a id="P03.5.5c"></a>
- `break`/`continue`: only valid inside loops (E0312).

### 5.6 Conditions are strictly `bool`
<a id="P03.5.6"></a>
`if`, `while`, and `while let` (no—`while let` uses a pattern) require the condition to unify with `Bool`. Any other type yields E0309. There is no truthiness.

### 5.7 Narrowing (flow-sensitive)
<a id="P03.5.7"></a>
Build an internal structured flow graph (if/else, blocks, loops) for the body. Run a forward dataflow over `NarrowEnv`:

<a id="P03.5.7b"></a>
```text
on `if value is T { A } else { B }`:
    true-edge:  NarrowEnv[value] = refine(Unknown|union, T)
    false-edge: NarrowEnv[value] = refine_negative(current, T)   // best-effort; Unknown if unknown
    merge(A, B): NarrowEnv[x] = join(refA[x], refB[x])           // Unknown if differ
on `if (let PAT = scrut) { A }`:
    true-edge: bind PAT names with payload types (Default access only for typing)
    false-edge: unchanged
on any write to x: NarrowEnv[x] = declared type of x              // reset
```

`refine(T_cur, T_target)`:
- If `T_cur == Unknown`: result is `T_target`.
- If `T_cur` is `Optional(U)` and `T_target == U`: result is `U` on the true edge (payload).
- If `T_cur` is `Enum` and `T_target` is one of its variants: result is that variant (tag refinement) — represented minimally as the enum type plus a discriminant fact.
  The variant is spelled `Enum.Variant` (rev 23): `s is Shape.Circle` is true exactly
  when `Circle` is the active variant of `s`. The target is not resolved as a type; the
  scrutinee must be that enum, a different enum's variant is false, a name that is not a
  variant of the enum is **E0202**, and a non-enum scrutinee is **E0301**.
- Otherwise: `T_target` if compatible, else `Error`.

**Critical:** narrowing writes only to `NarrowEnv`; it never creates owners, moves, reads, or changes storage.

### 5.8 Pattern type checking
<a id="P03.5.8"></a>
```text
check_pattern(pat, scrutinee_ty):
    Wild            -> ok
    Binding(access) -> bind name to scrutinee (payload for Result/Optional shorthand)
    Result(ok,p)    -> scrutinee must be Result(T,E); bind p : (ok? T : E)
    Tuple(elems)    -> scrutinee Tuple; element-wise
    Struct          -> scrutinee Struct; field-wise; all must exist
    Enum            -> scrutinee Enum; variant must exist; args match payload
    Literal         -> literal type unifies with scrutinee
```
<a id="P03.5.8b"></a>
Irrefutable/refutable distinction: `if let` accepts refutable patterns (that is its purpose). A `let` binding does not take a pattern in this phase.

---

### 5.9 Optional widening: the coercion sites (rev 15)

This section is the one list of places where a value widens to an optional type. Other phases refer here; they do not restate it. It owns `Optional` (`T?`).

**Rule.** A value of type `T` is accepted where `T?` is expected and is wrapped as present. A value of type `T?` is accepted where `T??` is expected and is wrapped once more. Nothing else widens: `T` is never widened to `T??`, and widening never cascades. An expected type that is not an optional is not widened.

**Sites.** Widening happens only at these sites, and only when the expected type is known there:

1. a function or method argument, against the parameter type after the callee's generic arguments are applied;
2. an initializer of a `let` with an annotation (`let x: T? = e`);
3. the operand of `return e`, against the declared return type;
4. an element of an array literal whose expected array type is known (`[T?]` or `[T?; N]`);
5. a struct field initializer, or the right-hand side of an assignment to a field of type `T?`;
6. the payload of `Ok(e)` or `Err(e)` when the expected type is a `Result` whose corresponding side is `T?`;
7. the payload of an enum variant constructor whose declared payload type is `T?`.

<a id="P03.5.9b"></a>
**Not a site: `??`.** Neither operand of `lhs ?? rhs` widens (rev 19). The
right operand is accepted as exactly `T` (rule `T? ?? T -> T`) or exactly `T?`
(rule `T? ?? T? -> T?`); a `T` is not wrapped to `T?` at this site, and a
mismatch is the ordinary **E0301**. This is deliberate: the two rules above
already select the result shape, so a widening here would make the result
ambiguous.

**Not sites.** An unannotated `let x = e` takes the type of `e`, so `let a = [7]` is `[i32]` and `let r = Ok(7)` is `Result<i32, _>`. Operands of operators, the branches of an `if` or `match`, and comparisons never widen.

**No implicit unwrap.** `T?` is never accepted where `T` is expected. The inverse direction stays explicit: `is` narrowing (§5.7), `try … else` (§5.4), or the conditional extraction forms of Phase 46.

**Lowering.** The widening is one wrap of the value into the optional, at the site. The argument, `let`, `return` and field sites are already lowered through this single rule; the array-element and `Ok`/`Err` sites are lowered through it too.

**Diagnostics.** A value that needs a second level, or an unwrap, is the ordinary mismatch (E0301). This section adds no code.

**Relation to other phases.** Phase 27 §5.5/§5.6 keeps the interface coercion of a concrete value; that coercion applies at the same sites and is not restated here. Phase 54 §2.6 keeps the fixed-array retargeting, which uses the same element check.


### 5.9a The owned-array view conversion (rev 37)

This section owns the one implicit conversion from the owned dynamic array `[T]` to the view `Slice<T>`
(Phase 54 §2.1 items 3/5a). It is **not** an optional widening and does not change §5.9's optional list; it
uses the same expected-type sites.

**Sites.** The conversion happens only where the expected type is `Slice<T>` and is known:

1. a function or method argument;
2. an initializer of a `let` with an annotation (`let v: Slice<T> = e`);
3. the operand of `return e`, against the declared return type;
4. an element of an array literal whose expected array type is known, when that element type is `Slice<T>`;
5. a struct field initializer or the right-hand side of an assignment to a field of type `Slice<T>`;
6. the payload of `Ok(e)`/`Err(e)` or of an enum variant constructor whose declared payload type is
   `Slice<T>`.

**Named owner (a loan).** When `e` is a named `[T]` owner (a local, a parameter, a field path or an
element), the conversion borrows it and registers a loan on the owner's root by the normal access rule: a
`read Slice<T>` position registers a read loan, a `write Slice<T>` position a write loan. The owner is not
moved. The existing access analysis checks conflicts (**E1101**/**E1102**) for the loan's lifetime, which is
the view's last use, and the owner is usable again afterwards. A named owner at a `move Slice<T>` parameter
is **E5410**: the view would be transferred while the owner still drops (or moves) the block; **E0801** does
not apply because the owner is not moved. A named `let v: Slice<T> = xs` is a view with a loan - a plain
`let` is a read view, `let write` a write view - and is legal; E5410 applies only if the view outlives the
owner.

**Literal temporary.** When `e` is a literal `[..]` (or a `[value; N]` repetition) with no name, the
temporary is the owned `[T]` and the view is a loan on it. The temporary lives to the end of the
**enclosing statement or compound construct** (Phase 16 §5.1): a plain statement; the whole loop for a
`for` operand; the selected arm/branch for a `match`/`if (let …)` (per iteration for `while let`); and the
condition evaluation for a plain `while` condition (a `while let` keeps it through that iteration's body). A
result that can carry the loan and is bound, returned or stored is **E5410** (`let v = head([1, 2, 3])`;
`let v = f(g([1, 2]))` when `g` returns a view and `f` can carry it). A non-view result (`usize`, `bool`, a
scalar, a value with no view) is legal, and the temporary dies at the end of the construct. A literal at a
`write`/`move Slice<T>` parameter, and `let v: Slice<T> = [..]`, are **E5410** for the same reason.

**Not this conversion.** A `Slice<T>` result of an `Array<T>` method keeps its existing loan (`Array.slice`,
`slice_mut`). A fixed array `[T; N]` accepted at a `read Slice<T>` parameter is the §5.9 rev-31 rule (it
behaves as `a[..]`), a range projection, not this conversion. `alloc.array.Array<T>` has no conversion to
`[T]` or `Slice<T>` in this slice (Phase 54 54-B2).

**Diagnostics.** **E5410** (Phase 54 §4) for the escapes above; **E1101**/**E1102** for the loan conflicts.
No new code.


### 5.10 Duplicating a `string` (rev 16, re-decided by rev 32)

S17 (2026-11-12) makes `string` **`Copyable`** and drop-free: the buffer is allocator-owned
and never freed per value, so a copy is a second handle to the same immutable bytes - the
rule Phase 25 §5.1 applies to a class handle (S14). A binding by value, an argument, a
`return`, a field store and a container element **copy** the handle, the source stays
usable, and nothing allocates and nothing is moved. The rev-16 `clone` duplication
signature is retired: an explicit fresh-buffer operation is not what duplication needs and
is not part of v1.

The rest of this section is the rev-16 text, kept for the record. `string` was neither `Copy` (Phase 06 `copy`, Phase 28 §5.2) nor `Copyable` (Phase 50 P50-07-R4: a type with drop glue is not `Copyable`). So a binding by value, an argument, a `return`, a field store, or an element read by value moves it, and a later use of the moved value is E0801.

Duplication is the explicit operation `string.clone(read self) -> string`:

1. The receiver is taken with `read` access, so it is not consumed.
2. It allocates new storage under the collector (Phase 16) and copies the bytes into it. The result owns that storage; it is distinct from the receiver but has the same contents.
3. It takes no arguments; a call with one is E3506 (the existing arity code).
4. On a freestanding target (Phase 50 §2.6), a use of `clone` is rejected with E5005 at the use site, the same rule that applies to a conversion to `unknown` (`docs/design/unknown-runtime-representation-proposal.md` §2.7).

No other operation on `string` duplicates it. This section is the single owner of the signature; other phases refer here.

**Text invariant (rev 37).** `string` is **UTF-8 text by construction**: a string literal, a template, `clone`
and every safe constructor produce a valid UTF-8 byte sequence, so a `string` value is always valid text; only
`trusted` code can produce one that is not. This is why the `string -> String` conversion (Phase 50 P50.5.6,
§5.11 item 6) is total and performs no runtime validation.

**Byte boundaries (rev 37).** The bytes of a `string` are not individually addressable through the `string`
surface (no indexing, no slicing, no `as_bytes`; §5.11 item 5). An operation that turns a byte range into a
**text** view (`StringSlice`, a future `string` sub-slice, a C-string entry) either checks that the offset falls
on a UTF-8 codepoint boundary and reports a defined error, or is a `trusted` operation whose contract states
the boundary; a decoder (`alloc.encoding`, `core.encoding`) validates and returns its `DecodeError` in a
`Result`. Today `string` is not a direct C value (Phase 49 E4905), so no FFI entry exists; the rule is stated
for the first one.

### 5.11 `string` methods and equality (rev 22)

1. `string.len(read self): usize` is the number of **bytes** of the string (a multi-byte character counts each of its bytes). `string.is_empty(read self): bool` is `true` exactly when that count is `0`.
2. Both take the receiver with `read` access (it is not consumed) and no arguments; a call with an argument is E3506, the existing arity code. Neither allocates nor aborts.
3. `==` and `!=` on two `string` operands are defined: two strings are equal exactly when their byte lengths and their bytes are equal. The operands are read, not moved. The operand types must unify as for every comparison.
4. The ordering operators `<`, `<=`, `>`, `>=` on `string` are **E0301** (the operator is not defined for the type). The order between strings is not specified here.
5. Not defined by this section, and still rejected as today: slicing `s[a..b]`, indexing and `as_bytes` on `string` (the `string` surface has no byte access; the `StringSlice` view is built from `Slice<u8>` with validation, Phase 50 P50.5.6). A conversion to `String` is specified in item 6; a conversion to `StringSlice` from `string` is Phase 50's borrow surface. Phase 46 §E4613 keeps rejecting a `string` literal pattern.
6. **Annotated conversion to `String` (rev 37).** `let s: String = <string expression>` converts a `string` into the owning `alloc.string.String`. It is **copy-first** through `String.with_capacity(len)` followed by the internal aborting `push_bytes_unchecked` (Phase 50 P50.5.6): exactly one copy, exact capacity, no validation (the source is text by construction, §5.10). Only a **fresh compiler temporary** (a template/concatenation `Format` or a `StringClone`) is released after the copy; a named source, a parameter, a field or a literal is a copyable drop-free handle, is never released, and remains usable (`let s: string = …; let t: String = s; print(s)` is legal). Other sites (argument, `return`, field) are not implicit in this slice; convert through a named local. `String.with_capacity` and the internal push bind the `DefaultAllocator` facade (and therefore a `@global_allocator`); the `[T]` allocator asymmetry is Phase 54 §10 **OPEN-54-B1-1**. *Implemented 2026-11-25:* the checker records the conversion at an annotated `let` only and the HIR lowers it to `alloc.string.string_to_owned`; a fresh-temporary source is not yet released after the copy (under `--no-gc` it stays E2005).

### 5.12 The static `if` (rev 34)

**Status: implemented for literal and `const` conditions (2026-11-21).** The checker (`check/static_if.rs`) folds a condition built from integer/`bool`/`string` literals, `const` values and `==`, `!=`, `<`, `<=`, `>`, `>=`, `&&`, `||`, `!` and a negated integer literal, records it in `CheckResult::static_ifs`, still types **both** arms, and the HIR lowering (`lower_stmt`/`lower_static_if_expr`) emits only the selected arm, so the MIR has no branch, an `extern(C)` used only in the unselected arm is not required at link, and a `move` there creates no obligation. The target facts of Phase 33 §13 are operands since 2026-11-21 (`if (target.pointer_bits == 64)`, `if (target.os == "windows")`). The structural properties of a concrete type (`Point.Size`, `i32.Align`, `Box<i32>.Movable`, folded by `check/type_property.rs` with the evaluator the backends use) are operands too, in a `const` initializer as well. The integer operators `+ - * / % & | ^ << >>` and the unary `-` fold since rev 37 (an operation that overflows its operand type, divides by zero or shifts out of range keeps a run-time `if` and reports nothing; `checked_folded_integer` now declines a result outside the operand type's range). Not implemented: a condition that depends on a type parameter does not fold (item 5). Tests: `tests/typecheck/static_if_*.tn`. A condition that used to stand for "any condition" in a test (`if (true)`) is now static; the conditional-move fixtures use a local instead.

<a id="P03.5.12.1"></a>
1. **Definition.** An `if` (statement or expression) is **static** when its condition is a compile-time
   constant expression that the constant evaluator of Phase 42/45 folds to a `bool`. The operands are
   literals, `const` values and compiler-known values (Phase 42 §3 - including the target facts of
   Phase 33 §13 and the properties of a concrete type such as `T.Size`); the operators are `==`, `!=`,
   `<`, `<=`, `>`, `>=`, `&&`, `||`, `!`, the integer operators `+`, `-`, `*`, `/`, `%`, `&`, `|`, `^`,
   `<<`, `>>`, the unary `-`, and parentheses. An operation that cannot fold (an overflow of the operand
   type, a division or remainder by zero, a shift count out of range) leaves the `if` an ordinary run-time
   `if` and reports nothing: the constant evaluator's range diagnostics belong to a `const` initializer.
   Any other `if` is an ordinary run-time `if` and no rule below applies.

<a id="P03.5.12.2"></a>
2. **Typing is unchanged.** The condition is `bool` (§5.6). **Both** arms are type-checked under the
   ordinary rules (§5.4-§5.9), each in its own scope, and an error in either arm is reported whatever the
   condition folds to. As an expression, the arms unify as for an ordinary `if`.

<a id="P03.5.12.3"></a>
3. **Lowering is selective (guarantee).** Only the selected arm is lowered and emitted. The other arm
   leaves no code, no storage, no ownership or drop obligation and no reference to any symbol: a name
   used only in the unselected arm is not referenced by the program, so an `extern(C)` import used only
   there needs no definition at link (no **E4904** for it).

<a id="P03.5.12.4"></a>
4. **Analyses.** Checks that run on the typed tree - narrowing (§5.7), all-paths-return and definite
   assignment of declared locals - treat the `if` as an ordinary one over both arms. Analyses that run on
   MIR - ownership, moves, drops, access conflicts - see only the selected arm.

<a id="P03.5.12.5"></a>
5. **Generic bodies.** A condition that depends on a type parameter does not fold in the body as
   written. Whether it folds at an instantiation is implementation-defined; the observable behavior is the
   same, only the generated code differs. The guarantee of item 3 applies only to a condition that folds
   in the body as written.

<a id="P03.5.12.6"></a>
6. **`when` is not replaced.** `when` (Phase 42 §2) remains the form that selects *declarations* and the
   one whose unselected arm is **not** type-checked. The static `if` is the form for statements and
   expressions whose arms must be valid on every target.

<a id="P03.5.12.7"></a>
7. **Diagnostics.** No new code. **W4436** (Phase 33 §13 item 5, defined in Phase 44 §7) applies when the
   condition compares a target fact with a string that the compiler does not recognize.

<a id="P03.5.12.8"></a>
8. **Conformance scenarios (to be written with the implementation).** `tests/typecheck/static_if_*.tn`:
   an error in an unselected arm is reported (compile-fail **E0301**); a body-less `extern(C)` import used
   only in the unselected arm links without a definition (run-pass); a `move` in the unselected arm
   creates no ownership obligation; `target.pointer_bits == 64` selects the wide arm on a 64-bit target and
   the narrow one with `--target-triple=i686-...`; a run-time condition keeps both arms.

### 5.13 `assert` and `assert_eq` (rev 36)

**Status: library form implemented, builtin form not (2026-11-20).** The functions are implemented in `core.testing` as `assert`/`assert_eq` overload groups. Recorded limits, each a deviation from the rule below and none a change of it: the failure line carries no `<file>:<line>` (a library function cannot see its caller's span), the optional message is printed to stdout before the abort (a string cannot cross the native boundary), and `assert_eq` never prints the operands (no `Display`, P50-08-R6); a compiler-known builtin would lift all three. `string` is not `Equatable` in the library, so `assert_eq` on strings is E2406 (use `assert(a == b)`). Tests: `crates/driver/tests/bench_and_testing.rs`.

The functions live in the library module `core.testing` (Phase 50
§3.6) and are imported explicitly; they are not prelude names, so a user declaration called `assert` does not collide.

<a id="P03.5.13.1"></a>
1. **`assert(condition [, message])`.** `condition` is `bool` (any other type is **E0301**, as §5.6) and `message` is an
   optional `string`. It is always active: there is no `debug_assert` in v1.

<a id="P03.5.13.2"></a>
2. **`assert_eq(actual, expected [, message])`.** The two operands unify to one type `T`; `T` must conform to
   `core.cmp.Equatable` (the rule of `==`, Phase 50 §3.2; **E0301** otherwise). It compares with the semantics of `==`.
   No conformance is derived for a user struct or enum (P50-08-R9); a test that compares such a type implements
   `Equatable` explicitly or asserts its fields.

<a id="P03.5.13.3"></a>
3. **Failure.** A failed assertion writes to **stderr** the line `typednative: assertion failed at <file>:<line>`, the
   optional message on the next line, and terminates through the Phase 53 §2.9 abort (no destructor runs, nothing
   unwinds). For `assert_eq` the lines `  left: <value>` and `  right: <value>` follow when `T` has a textual form
   (the Phase 07 §4.8 predicate that decides `print`); otherwise the line `  left/right: <type name> (no textual
   form)` follows. A non-stringable operand is **never a compile error** (an enum, `T?`, `Result` or a handle that is
   `Equatable` is what tests compare), so `assert_eq` does not reuse **E0313**. The output uses the existing `Print`
   lowering and does not allocate. The failure goes through the internal runtime entry `tn_assert_fail`, which shares the
   stream of the abort line; it is what lets `expect_abort("assertion failed")` (Phase 32 §5.7) assert that a function
   fails an assertion.

<a id="P03.5.13.4"></a>
4. **Scope.** Both functions are usable in **any** function, in a test or in a helper; only `expect_abort` is bound to a
   test (Phase 32 §5.7). Production invariants still prefer `requires`/`ensures`. The frozen C backend may refuse the
   builtins with **E9003**; the LLVM backend is the gate.

Tests (written with the implementation): `assert` with a non-`bool` and `assert_eq` with operands that do not unify or a
non-`Equatable` `T` are E0301; `assert_eq` on an `Equatable` enum/struct without a textual form compiles and prints the
type and location; a failing `assert` writes the stderr line and `expect_abort("assertion failed")` matches it; an
`assert` in a module-level helper is accepted.

## 6. Invariants

1. Every expression has a type; `Error` marks poisoned nodes.
2. No `Infer` variable escapes a function body.
3. `Never` unifies with any type.
4. No implicit numeric coercion, except the lossless widening of Phase 52 §2.16 (rev 29).
5. Conditions are `Bool`.
6. Narrowing modifies only `NarrowEnv`.
7. A write to a variable resets its refinement to its declared type.
8. `Ok`/`Err` always type as `Result`.

---

## 7. Diagnostics

| Code | Meaning |
|---|---|
| E0301 | type mismatch (expected/found) |
| E0302 | unknown field; or a member/operation the operand's type does not provide (a builtin method, a conversion or a raw-pointer operation applied to the wrong kind of type) (rev 26) |
| E0303 | wrong number of arguments |
| E0304 | value is not callable |
| E0305 | assignment to a non-place target or an immutable binding |
| E0306 | cannot infer type |
| E0307 | `try` on a target that is neither `Result<T,E>` nor `T?`; also a builtin or compiler-known function called with the wrong number or shape of arguments (rev 26) |
| E0308 | pattern/scrutinee mismatch |
| E0309 | condition is not `bool` |
| E0310 | invalid range bounds |
| E0311 | non-exhaustive pattern for the scrutinee |
| E0312 | `break`/`continue` outside a loop |
| E0313 | interpolated value has no textual form (non-stringable component or unconstrained generic; Phase 7/8) |
| E0314 | integer literal or folded integer initializer is outside the range of its resolved/declared type |
| E0315 | `try` is missing its required explicit `else` residual path |
| E0316 | `else (let error)` used on a `T?` optional, which has no residual payload |
| E0317 | `else return` residual error type is incompatible with the enclosing function's return type (suggests explicit `Result.map_error`) |
| W0301 | warning: `lhs ?? none` with a nested optional `lhs` (`T??`) and no expected type; the bare `none` fits both §5.4n forms and is read as the second (rev 24, narrowed by rev 25) |

Every mismatch diagnostic carries an "expected" primary label and a "found" label.

<a id="P03.7.1"></a>
`??` adds no code: a non-optional left operand and a right operand that matches
neither `T` nor `T?` are both **E0301** (rev 20, §5.4n).

---

## 8. Test plan

<a id="P03.5.9"></a>

| Category | Cases |
|---|---|
| run-pass | inference of `let age = 30` → `i32`; structs, tuples, arrays, slices |
| run-pass | `User?` narrowing via `is`; `if let` payload typing; `while let` |
| run-pass | `Result` construction and `try … else` extraction (`else return`, `else (let error)`, fallback); `Ok`/`Err` in expressions and patterns |
| run-pass | range values; `for x of 0..10` iterable element type |
| run-pass | `??`: `none` takes the right operand, `some` the payload; the right operand is not evaluated on `some` (side effect); `a ?? b ?? c`; `T? ?? T? -> T?` on both paths; a non-`Copy` payload (`string`, `Array<i32>`) is consumed and moved on both result shapes; `user.nickname ?? "Anonymous"` under `--partial-moves` moves the field and a later read of another field is legal; a whole-local `lhs` needs no flag |
| compile-fail | E0301-E0312 each; specifically `age = "30"`; `if 10 {}`; `if "x" {}`; `0 ?? 10` (E0301) and a mismatched `??` right operand (E0301); a non-`Copy` field `lhs` with `--partial-moves` off (E0012); a nested/non-local `lhs` projection (E2509); a whole-aggregate use after `user.nickname ?? …` (E2508) and a use of the consumed field/left operand afterwards |
| compile-fail | `try` on `i32` (E0307); bare `try` missing `else` (E0315); `else (let error)` on `T?` (E0316); incompatible `else return` (E0317); wrong arity; non-callable; unknown field |
| property | after checking, no `Infer` remains (walk the type table) |
| unit | occurs check; unification symmetric; interning identity |
| invariant | narrowing leaves ownership/access/storage untouched (no such IR exists yet) |

---

## 9. Acceptance (DoD)

1. All type tests pass, including the design §53 compile-fail cases.
2. `if 10 {}` and `if "hello" {}` and `if user {}` fail with E0309.
3. `if (let found = user) { ... }` narrows `found` to the payload type without consuming `user`.
4. No unresolved inference variable survives any tested body.
<a id="P03.9.5"></a>
5. Type table dump is deterministic.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Recursive type interning | Intern children first; test recursive struct references. |
| Narrowing unsoundness under mutation | Reset refinement on every write; dedicated tests. |
| Numeric conversion expectations | Rev 29: only lossless widening is implicit (Phase 52 §2.16); tests assert the E0301 for every other pair. |
| Structured-flow vs CFG duplication | Phase 5 replaces the flow graph; the narrowing algorithm is retargeted, not rewritten. |

---

## 11. Frozen decisions

1. Structural type equality via interning.
2. Local inference only; literals default `i32`/`f64`.
3. No implicit numeric conversion, except the lossless widening of Phase 52 §2.16 (rev 29, P52-02).
4. Conditions strictly `bool`.
5. Narrowing is type-only; no ownership effect.
6. `Never` is compatible with all types.
7. Full ranges produce `Range`/`RangeInclusive` values.

## 12. Open decisions

- Full union types and exhaustiveness for general enums: minimal support now (Phases 24/27 expand).
- Interface bounds: none; generic bodies are checked against opaque params (Phase 24).
