# TypedNative Design — Phase 46

## User-Defined Enums, Full Match & Conditional Extraction

**Status:** Draft Design — Revision 2
**Phase:** 46
**Scope:** nominal enums, exhaustive pattern matching, conditional extraction, optional integration, ownership interaction, and compiler lowering

---

# 1. Purpose

Phase 46 introduces TypedNative's closed nominal algebraic enums and defines the common pattern machinery used by:

* exhaustive `match`;
* explicit variant patterns;
* conditional extraction with `if (let ...)`;
* conditional iteration with `while (let ...)`;
* native optional presence tests;
* user-defined enum extraction through `@extraction_target`.

The central design principle is:

> `match` performs complete structural pattern matching.
> `if (let ...)` performs conditional extraction or an explicit refutable pattern test.

Both source forms eventually normalize to the same typed pattern representation.

This phase does **not** define a generic propagation protocol for `?`.

In particular:

> Conditional extraction ceases to depend nominally on `Result`.

This does not imply that all existing special treatment of `Result`, especially propagation through `?`, disappears in Phase 46.

---

# 2. Design goals

The design must provide:

1. closed nominal algebraic data types;
2. exhaustive matching;
3. explicit and readable variant syntax;
4. concise success extraction without hard-coding `Result`;
5. no ambiguity between bindings and variants;
6. predictable ownership semantics;
7. integration with existing `read`, `write`, and `move`;
8. preservation of Phase 28 partial-consuming moves;
9. local acknowledgement requirements for important rejection cases;
10. one shared pattern compiler after type resolution;
11. no hidden runtime cost required by the abstraction;
12. deterministic diagnostics.

The design should avoid:

* capitalization-based parsing rules;
* implicit truthiness;
* nominal compiler knowledge of arbitrary library enums;
* hidden recursive extraction;
* hidden recursive error handling;
* global error-flow analysis;
* variant-sensitive behavior invented only for `if let`;
* a second semantic pattern system.

---

# 3. Enum declarations

An `enum` is a closed nominal algebraic data type.

Fieldless enums:

```tn
enum Direction {
    North,
    South,
    East,
    West,
}
```

Tuple-payload variants:

```tn
enum Result<T, E> {
    Ok(T),
    Err(E),
}
```

Structured variants:

```tn
enum Message {
    Quit,
    Move {
        x: f32,
        y: f32,
    },
    Write(String),
}
```

Variants are constructors belonging to the enum declaration.

Enum identity is nominal.

Conceptually:

```text
VariantDeclId =
    EnumDefId
    + VariantDefId
```

Two structurally identical enum declarations are distinct types.

---

# 4. Variant syntax

When the enum type is known from context, variants use a leading `.`:

```tn
.Direction
.Ok(value)
.Err(error)
.Move { x: 10, y: 20 }
```

More commonly:

```tn
let direction: Direction = .North
let result: Result<i32, Error> = .Ok(42)
```

The leading `.` is semantically important in pattern contexts because it distinguishes variant selection from binding introduction.

---

# 5. Representation

Enums do not implicitly convert to integers.

The default physical representation of payload enums is implementation-defined.

The compiler may use:

* tag + payload storage;
* tag elision;
* niche optimization;
* packing;
* target-specific layout strategies.

These optimizations must not alter source semantics.

Fieldless enums may request an explicit representation:

```tn
@repr(u8)
enum PacketType {
    Data = 1,
    Ack = 2,
    Close = 3,
}
```

Initial Phase 46 support restricts explicit numeric discriminants to fieldless enums.

A discriminant is not the same concept as a lexical variant ordinal.

Compile-time reflection may expose lexical ordinal independently:

```tn
Direction.variant_index_of("East")
```

Layer B APIs (phase 46 rev 14, adopted over the earlier `meta.enum_*` names) are:

```tn
Direction.variant_count()
Direction.variant_index_of("East")
```

`variant_index_of` is the zero-based lexical position of the variant and does not imply a runtime integer conversion or ABI representation.

---

# 6. Recursive enums

Direct infinitely-sized recursion is invalid:

```tn
enum List<T> {
    Nil,
    Node(T, List<T>), // invalid without indirection
}
```

Recursive enum payloads require an indirection mechanism.

This rule follows ordinary finite-layout requirements and does not require enum-specific runtime behavior.

---

# 7. `match`

`match` is TypedNative's complete structural pattern-matching construct.

Example:

```tn
match (result) {
    .Ok(let value) => use(value)
    .Err(let error) => report(error)
}
```

`match` is exhaustive even when used only for side effects.

A `match` expression may produce a value:

```tn
let code = match (result) {
    .Ok(let value) => value
    .Err(let error) => recover(error)
}
```

All reachable arms must unify to the result type.

`Never`-typed arms do not constrain result-type unification.

---

# 8. Exhaustiveness and `else`

Enums are closed.

TypedNative does not require a `@non_exhaustive` enum feature for forward-compatible matching.

Instead:

```text
match without else
    must cover the complete currently known domain

match with else
    explicitly accepts all remaining cases
```

Example:

```tn
match (direction) {
    .North => north()
    .South => south()
    .East => east()
    .West => west()
}
```

Forward-compatible form:

```tn
match (direction) {
    .North => north()
    else => other()
}
```

An explicit unreachable specific arm is an error.

A currently unreachable `else` arm is permitted.

Therefore:

```tn
match (direction) {
    .North => ...
    .South => ...
    .East => ...
    .West => ...
    else => ...
}
```

is valid even though `else` is currently unreachable.

The programmer has intentionally expressed acceptance of future or otherwise unlisted cases.

---

# 9. Pattern binding rule

The core rule for normal `match` patterns is:

> Patterns test. `let` introduces bindings.

Therefore this is intentionally explicit:

```tn
match (message) {
    .Move { x: 0, y: 0 } => center_stop()

    .Move {
        x: let move_x,
        y: let move_y,
    } => move_to(move_x, move_y)
}
```

Field-name shorthand is permitted:

```tn
.Move { let x, let y }
```

and means:

```tn
.Move {
    x: let x,
    y: let y,
}
```

Wildcard:

```tn
.Move {
    x: _,
    let y,
}
```

Tuple variants:

```tn
.Ok(let value)
.Err(let error)
```

Nested patterns:

```tn
.Outer(.Inner(let value))
```

The `_` token remains a sub-pattern wildcard.

It is not the fallback arm syntax.

Fallback is always:

```tn
else
```

---

# 10. Literal and range patterns

Literal patterns are supported:

```tn
match (value) {
    0 => zero()
    1 => one()
    else => other()
}
```

Range patterns may participate in the same pattern system:

```tn
match (value) {
    0 => zero()
    1..10 => small()
    else => large()
}
```

Overlapping patterns are evaluated according to source ordering where ordering is semantically relevant.

An explicitly unreachable arm is diagnosed.

---

# 11. Guards

Patterns may have guards where supported:

```tn
match (result) {
    .Ok(let value) if (value > 100) => large(value)
    .Ok(let value) => normal(value)
    .Err(let error) => report(error)
}
```

A guarded arm does not by itself prove exhaustive coverage of its underlying pattern.

Arbitrary guards are not treated as general theorem-proving inputs to exhaustiveness analysis.

In particular:

```text
coverage(pattern if guard)
```

must conservatively account for the possibility that `guard == false`.

Compiler optimizations may prove more internally, but such optimization proofs must not change language-level exhaustiveness requirements.

---

# 12. Conditional extraction

TypedNative provides a concise conditional-binding form:

```tn
if (let value = expression) {
    ...
}
```

This is not ordinary assignment and is not equivalent to an irrefutable `let` declaration.

It is a conditional extraction operation.

The expression is evaluated exactly once.

If extraction succeeds:

* the success payload is bound to `value`;
* the `if` body executes.

If extraction rejects:

* `value` is not introduced;
* control proceeds to `else`, if present.

Example:

```tn
if (let user = find_user(id)) {
    show(user)
}
```

For a result-like enum:

```tn
if (let connection = connect()) {
    connection.send(data)
} else {
    retry()
}
```

---

# 13. `@extraction_target`

A user-defined enum may designate one variant as its canonical conditional extraction target.

Example:

```tn
enum Result<T, E> {
    @extraction_target
    Ok(T),

    @must_handle
    Err(E),
}
```

Then:

```tn
if (let value = result) {
    use(value)
} else {
    ...
}
```

selects `.Ok(...)`.

Another enum may define a different canonical target:

```tn
enum Lookup<T> {
    Missing,

    @extraction_target
    Found(T),
}
```

Then:

```tn
if (let value = lookup()) {
    use(value)
}
```

selects `.Found(...)`.

The compiler therefore does not need to ask whether the type is nominally named `Result`.

It asks whether the enum declaration defines a valid extraction target.

---

# 14. Extraction-target restrictions

An enum may declare at most one:

```tn
@extraction_target
```

Duplicate targets are a compile-time error.

The extraction target must define a single canonical extracted payload.

Initial Phase 46 support does not infer arbitrary multi-field destructuring for shorthand extraction.

If a variant cannot provide one canonical payload, explicit pattern matching must be used.

Example:

```tn
enum Event {
    @extraction_target
    Data(i32, String),

    End,
}
```

must either be rejected as an invalid extraction target in the initial design or require a later explicit rule defining a canonical payload representation.

Phase 46 does not silently invent tuples solely to make such declarations extractable.

---

# 15. Extraction is exactly one layer

Canonical extraction removes exactly one extraction layer.

It does not recursively unwrap values.

If:

```tn
enum Result<T, E> {
    @extraction_target Ok(T),
    @must_handle Err(E),
}
```

then:

```tn
let result: Result<User?, Error> = ...
```

and:

```tn
if (let value = result) {
    ...
}
```

binds:

```text
value: User?
```

not:

```text
value: User
```

The inner optional remains intact.

Likewise, extracting an outer optional whose payload is a `Result<T, E>` produces the complete inner `Result<T, E>`.

Canonical extraction is therefore non-recursive.

---

# 16. Explicit conditional variant patterns

Conditional matching also permits explicit variant patterns.

Variant selection must always use the leading `.`.

Correct:

```tn
if (let .Rejected = decision) {
    ...
}
```

Correct:

```tn
if (let .Accepted(value) = decision) {
    use(value)
}
```

Canonical extraction:

```tn
if (let value = decision) {
    use(value)
}
```

These forms are intentionally distinct.

The following form is not used to select a variant:

```tn
if (let Rejected = decision) {
    ...
}
```

`Rejected` is parsed as a binding identifier, not as a variant name.

Variant interpretation never depends on:

* capitalization;
* imports;
* whether a same-named declaration exists;
* late name resolution.

The leading `.` makes variant intent syntactically explicit.

---

# 17. Conditional-pattern grammar

Conceptually:

```text
IfCondition :=
    BooleanExpression
    | ConditionalBinding

ConditionalBinding :=
    'let' ConditionalPattern '=' Expression

ConditionalPattern :=
    BindingIdentifier
    | VariantConditionalPattern
    | other explicitly supported refutable forms

VariantConditionalPattern :=
    '.' VariantName
    | '.' VariantName '(' ConditionalPayloadPatterns? ')'
    | '.' VariantName '{' ConditionalFieldPatterns? '}'
```

A bare identifier at the top level means canonical extraction:

```tn
if (let value = expression)
```

A leading `.` means explicit enum variant selection:

```tn
if (let .Ok(value) = expression)
```

The parser does not need name resolution to distinguish these cases.

---

# 18. Match patterns and conditional patterns

Source syntax intentionally has two pattern modes:

```text
MatchPattern
ConditionalPattern
```

They exist because the ergonomic requirements differ.

In `match`:

```tn
.Ok(let value)
```

uses explicit `let` because patterns may contain literals, nested patterns, wildcards, ranges, and bindings.

In conditional extraction:

```tn
if (let .Ok(value) = result)
```

the outer `let` already establishes binding context, so repeating:

```tn
if (let .Ok(let value) = result)
```

would be unnecessarily ceremonial.

However, TypedNative does **not** maintain two independent semantic pattern engines.

After parsing, name resolution, and type checking:

```text
AstMatchPattern
AstConditionalPattern
        │
        ├── name resolution
        ├── binding resolution
        ├── variant resolution
        └── extraction-target resolution
                ↓
           TypedPattern
```

Both normalize into the same typed pattern representation.

Conceptually:

```tn
match (result) {
    .Ok(let value) => ...
    else => ...
}
```

and:

```tn
if (let .Ok(value) = result) {
    ...
}
```

may both lower to a typed representation equivalent to:

```text
VariantPattern {
    variant: Result::Ok,
    fields: [
        BindingPattern(value)
    ]
}
```

This shared representation is used by:

* exhaustiveness analysis;
* rejection analysis;
* access checking;
* ownership checking;
* lowering;
* diagnostics;
* backend optimization.

---

# 19. Native optional

TypedNative uses native optional syntax:

```tn
let user: User? = find_user(id)
```

Absence is represented by:

```tn
none
```

Conceptually:

```text
T? = T | none
```

without requiring TypedNative to expose general union types.

`none` is a language literal, not an enum variant.

It requires an expected optional type.

Valid:

```tn
let user: User? = none
```

```tn
fn find() -> User? {
    return none
}
```

```tn
consume_optional(none)
```

Invalid without contextual typing:

```tn
let value = none
```

The compiler may internally represent this using a dedicated optional type or enum-like representation, but no source-level `.Some(...)` constructor is required.

---

# 20. Optional conditional extraction

For:

```text
T?
```

canonical extraction means:

```text
success   = present T
rejection = none
payload   = T
```

Therefore:

```tn
if (let user = find_user(id)) {
    show(user)
}
```

extracts the present `User`.

This does not require a source-level `.Some`.

Optional conditional extraction is semantically equivalent to testing presence and binding the payload.

There is no implicit truthiness for `T?`.

This is invalid unless the condition is otherwise boolean:

```tn
if (user) {
    ...
}
```

Presence extraction requires the explicit binding form:

```tn
if (let user = optional_user) {
    ...
}
```

---

# 21. Optional versus uninitialized storage

Optional absence and storage initialization state are orthogonal.

This:

```tn
let user: User
```

means:

```text
type          = User
storage state = Uninitialized
```

Reading it is invalid.

This:

```tn
let user: User? = none
```

means:

```text
type          = User?
storage state = Live
runtime value = none
```

An uninitialized optional:

```tn
let user: User?
```

is still:

```text
storage state = Uninitialized
```

It does not implicitly contain `none`.

After:

```tn
user = none
```

it becomes:

```text
Live(none)
```

A live optional may transition between runtime values repeatedly:

```text
Live(none)
→ Live(User)
→ Live(none)
→ Live(User)
```

This is independent of the storage lifecycle:

```text
Uninitialized
→ Initializing
→ Live
→ Moved/Dropped
```

---

# 22. Optional coercion

The intended coercion direction is:

```text
T → T?
```

implicitly where an optional is expected.

The reverse direction is never implicit:

```text
T? → T
```

requires narrowing/extraction.

Therefore:

```tn
fn find() -> User? {
    let user: User = ...
    return user
}
```

is valid.

But:

```tn
let user: User = optional_user
```

is invalid without extraction or another explicit narrowing mechanism.

The exact policy for nested optionals remains a separate design decision and is not frozen by this revision.

In particular, this document does not yet normatively choose among:

* prohibiting `T??`;
* treating optional as idempotent;
* flattening nested optional automatically;
* permitting genuinely nested optionals.

That decision must preserve generic compositionality and will be finalized separately.

---

# 23. `@must_handle`

An enum variant may carry:

```tn
@must_handle
```

Example:

```tn
enum Result<T, E> {
    @extraction_target
    Ok(T),

    @must_handle
    Err(E),
}
```

The meaning is intentionally local.

`@must_handle` does **not** prove that an error has been recovered from, logged, propagated, consumed, or otherwise semantically handled.

Its contract is:

> A conditional extraction that may reject through a `@must_handle` variant requires an explicit rejection path.

Therefore:

```tn
if (let value = operation()) {
    use(value)
}
```

is invalid when rejection may occur through a relevant `@must_handle` variant.

This is valid:

```tn
if (let value = operation()) {
    use(value)
} else {
    recover()
}
```

This is also valid:

```tn
if (let value = operation()) {
    use(value)
} else {
}
```

An empty `else` explicitly acknowledges the rejection path.

The compiler does not claim that the failure was meaningfully handled.

---

# 24. `@must_handle` diagnostic terminology

Diagnostics must describe the actual contract.

Preferred:

```text
error: conditional extraction may reject with `Err`,
       which requires an explicit rejection path
```

Avoid:

```text
error: error is not handled
```

because Phase 46 performs no global proof that an error has or has not been semantically handled.

The obligation is local to the conditional pattern.

A future revision may rename the annotation to something such as:

```tn
@must_acknowledge
```

if that terminology proves clearer.

Revision 2 retains `@must_handle` provisionally while defining its semantics narrowly.

---

# 25. Rejection coverage

Define:

```text
R(P)
```

as the set of outer-domain variants rejected by conditional pattern `P`.

Define:

```text
H(T)
```

as the set of variants of directly tested enum type `T` marked `@must_handle`.

Then:

```text
R(P) ∩ H(T) ≠ ∅
```

requires an explicit rejection path.

If:

```text
R(P) ∩ H(T) = ∅
```

the rejection path may be omitted.

Example:

```tn
enum ParseResult<T> {
    @extraction_target
    Valid(T),

    @must_handle
    SyntaxError(ParseError),

    @must_handle
    IoError(IoError),

    NotApplicable,
}
```

For:

```tn
if (let value = parse()) {
    use(value)
}
```

conceptually:

```text
R(P) = {
    SyntaxError,
    IoError,
    NotApplicable
}

H(T) = {
    SyntaxError,
    IoError
}
```

Therefore:

```text
R(P) ∩ H(T) ≠ ∅
```

and an explicit rejection path is required.

---

# 26. `else if` and rejection acknowledgement

The requirement concerns the existence of an explicit rejection path from the conditional extraction.

Example:

```tn
if (let value = operation()) {
    use(value)
} else if (should_retry) {
    retry()
}
```

does not contain a final rejection body for the path where:

```text
extraction rejected
AND
should_retry == false
```

Therefore, when the rejected set intersects `@must_handle`, this form is insufficient.

A final `else` is required:

```tn
if (let value = operation()) {
    use(value)
} else if (should_retry) {
    retry()
} else {
}
```

The final block may be empty because the obligation is acknowledgement, not semantic recovery.

This rule prevents purely syntactic presence of an intermediate `else if` from accidentally satisfying the contract.

---

# 27. Coverage is outer-domain only

Phase 46 rejection obligations are non-recursive.

They are computed over the nominal domain directly tested by the conditional operation.

Suppose an optional contains:

```text
Result<T, E>
```

Extracting the optional tests only optional presence.

It does not recursively activate `Result`'s `@must_handle` obligations.

Likewise, extracting:

```text
Result<T?, E>
```

tests the outer `Result`.

The successful payload remains:

```text
T?
```

and the optional is not recursively extracted.

Therefore:

> Non-recursive extraction and non-recursive rejection coverage are both normative Phase 46 rules.

Nested values may be inspected by a later explicit operation.

This keeps diagnostics local and predictable.

---

# 28. Access mode

Pattern structure and access mode are orthogonal.

The default is `read`.

Conceptually:

```tn
if (let value = result)
```

means:

```tn
if (let value = read result)
```

The existing access vocabulary remains:

```text
read
write
move
```

Phase 46 must not introduce implicit consumption merely because conditional extraction is concise.

---

# 29. Whole-scrutinee move

A `move` applied to the RHS moves the complete scrutinee before branch selection.

Example:

```tn
if (let value = move result) {
    use(value)
} else {
    ...
}
```

Semantically:

```text
evaluate result
→ move complete result into conditional-match temporary
→ original result becomes Moved
→ inspect moved value
→ select branch
```

The original binding is consumed regardless of whether extraction succeeds.

There is no rollback on rejection.

For an original live binding:

```text
State(result):
    Live → Moved
```

before branch selection.

This is a whole-value move.

---

# 30. Pattern-level move

A `move` inside the pattern is a different operation.

Example:

```tn
if (let move value = result) {
    consume(value)
}
```

This means:

> perform the partial-consuming extraction defined by TypedNative's existing partial-move semantics.

It does not mean:

```tn
if (let value = move result)
```

The two forms are deliberately distinct.

Normative distinction:

```text
move on RHS
    = consume complete scrutinee before matching

move in pattern
    = consume matched payload according to partial-consuming move rules
```

On rejection of the pattern-level move:

* no payload has been transferred;
* the rejected container is not consumed merely because the test occurred;
* the container follows the existing Phase 28 failure-path semantics.

On successful extraction:

* ownership of the selected payload is transferred;
* the transferred payload must not later be destroyed as part of the source container;
* remaining container state and drop bookkeeping follow the established partial-move model.

Phase 46 does not replace or weaken Phase 28's partial-consuming move rules.

---

# 31. `read`, `write`, and `move` summary

Conceptually:

| Form                            | Meaning                                     |
| ------------------------------- | ------------------------------------------- |
| `if (let value = result)`       | default read extraction                     |
| `if (let value = read result)`  | explicit read extraction                    |
| `if (let value = write result)` | extraction with writable access where valid |
| `if (let value = move result)`  | move complete scrutinee                     |
| `if (let move value = result)`  | partial-consuming payload move              |

`write` does not imply ownership transfer.

`read` does not silently consume.

`move` on the RHS and `move` in the pattern must remain distinct in AST/HIR until ownership analysis has enough information to enforce their different effects.

---

# 32. Temporaries and exactly-once destruction

The RHS of a conditional extraction is evaluated exactly once.

For:

```tn
if (let value = operation()) {
    use(value)
} else {
    reject()
}
```

`operation()` executes once.

If the expression produces an owned temporary, the conditional construct owns that temporary for the lifetime required by the selected path.

The compiler must guarantee:

```text
each owned payload is destroyed at most once
each live NeedsDrop value is eventually destroyed exactly once
unless ownership has been transferred
```

On successful consuming extraction:

```text
payload ownership
    temporary/container → bound value
```

The transferred payload must not subsequently be dropped as part of the rejected or residual container.

On rejection:

```text
no successful payload transfer occurred
```

and the temporary is destroyed according to its ordinary ownership state.

Early exits from either branch:

```tn
return
break
continue
```

must preserve the same exactly-once destruction obligations.

Backend lowering may use discriminants, drop flags, state bits, or equivalent mechanisms.

These are implementation details.

Observable ownership behavior is normative.

---

# 33. No double destruction

The following sequence is forbidden semantically:

```text
move payload out
→ destroy payload through binding
→ destroy same payload again through original enum storage
```

Likewise, rejection must not incorrectly mark an untransferred payload as moved.

Ownership analysis must distinguish:

```text
pattern accepted + payload transferred
pattern rejected + no transfer
whole scrutinee moved
read-only extraction
write extraction
```

before final drop elaboration.

This requirement applies equally across all backends.

---

# 34. `while (let ...)`

Conditional extraction extends to loops where semantically safe.

Example with optional-like rejection:

```tn
while (let item = iterator.next()) {
    process(item)
}
```

The RHS is evaluated once per iteration.

Successful extraction enters the loop body.

Rejection terminates the loop.

However, shorthand `while (let ...)` has no implicit rejection body.

Therefore Phase 46 permits it only when:

```text
R(P) ∩ H(T) = ∅
```

If a rejected variant requires explicit acknowledgement, shorthand conditional iteration is invalid.

Example:

```tn
while (let value = operation()) {
    use(value)
}
```

is invalid when `operation()` may terminate the loop through a relevant `@must_handle` variant.

The programmer must use explicit control flow:

```tn
loop {
    match (operation()) {
        .Ok(let value) => use(value)

        .Err(let error) => {
            handle(error)
            break
        }
    }
}
```

Phase 46 does not introduce `while let ... else` merely to satisfy this requirement.

---

# 35. `Result` scope

After Phase 46, conditional extraction need not contain a nominal special case such as:

```text
if type == Result<T, E>
```

Instead, a library-defined result type can express extraction metadata:

```tn
enum Result<T, E> {
    @extraction_target
    Ok(T),

    @must_handle
    Err(E),
}
```

The precise claim is:

> Conditional extraction no longer depends nominally on `Result`.

Phase 46 does not claim:

> `Result` has no compiler-specific behavior anywhere in TypedNative.

In particular, propagation using:

```tn
?
```

is outside this mechanism.

Error conversion, residual construction, propagation between different error types, and return-type interaction require a separate propagation design.

`@extraction_target` alone does not define those operations.

---

# 36. No general extraction protocol in Phase 46

Phase 46 uses enum declaration metadata.

It does not introduce a general trait or protocol equivalent to:

```text
Try
ConditionalExtract
Branch
Residual
```

This keeps the initial model structural and statically inspectable.

The compiler can determine canonical extraction directly from enum metadata.

A future phase may generalize propagation or extraction further if justified, but Phase 46 does not require such a protocol.

---

# 37. Compatibility of extraction metadata

Adding, removing, and changing extraction metadata have different compatibility properties.

Adding the first:

```tn
@extraction_target
```

to an enum may be source-compatible because it can merely make previously invalid shorthand conditional extraction valid.

It is therefore not inherently a breaking change.

Removing an existing extraction target can break source code using canonical extraction.

Changing the extraction target can change the meaning of existing source and is therefore potentially breaking.

Changing the payload shape or canonical extracted type can also be breaking.

Adding or removing `@must_handle` may change whether existing conditional forms require an explicit rejection path and must therefore be treated separately in compatibility analysis.

Compatibility analysis must not classify all metadata changes identically.

---

# 38. Compiler representation

A possible AST distinction is:

```text
AstMatchPattern
AstConditionalPattern
```

A possible typed representation is:

```text
TypedPattern :=
    LiteralPattern
    VariantPattern
    StructPattern
    TuplePattern
    RangePattern
    WildcardPattern
    BindingPattern
```

Canonical extraction is resolved before or during typed-pattern construction.

Conceptually:

```text
CanonicalExtraction {
    enum_type
    target_variant
    payload_mapping
}
```

may normalize into an ordinary:

```text
VariantPattern
```

before exhaustiveness/rejection lowering.

Thus later compiler passes do not need a separate special-case pattern engine for canonical extraction.

---

# 39. Lowering

Pattern matching lowers to a decision tree or decision DAG.

No semantic guarantee is made that a `match` becomes a jump table.

Backend strategies may include:

* direct branch;
* switch;
* jump table;
* compare chain;
* binary decision tree;
* bit test;
* target-specific strategy;
* profile-guided strategy.

For payload enums, a common lowering is:

```text
evaluate scrutinee once
→ inspect tag/discriminant
→ branch
→ project payload
→ establish bindings/access state
→ execute selected body
→ perform required drops
```

Canonical extraction uses the same machinery.

Conceptually:

```tn
if (let value = result) {
    use(value)
} else {
    reject()
}
```

may normalize to the same internal decision as:

```tn
match (result) {
    .Ok(let value) => use(value)
    else => reject()
}
```

subject to the access mode and conditional-pattern binding rules.

---

# 40. Evaluation order

The scrutinee is evaluated exactly once before pattern selection.

This applies to:

```tn
match (operation()) {
    ...
}
```

and:

```tn
if (let value = operation()) {
    ...
}
```

and each iteration of:

```tn
while (let value = operation()) {
    ...
}
```

No backend may duplicate a side-effecting RHS merely to simplify pattern lowering.

---

# 41. Diagnostics

Diagnostics should describe source-level intent.

### Ambiguous-looking variant name

For:

```tn
if (let Rejected = decision) {
}
```

the compiler treats `Rejected` as a binding.

If the surrounding type has a variant named `Rejected` and this appears likely accidental, the compiler may provide a targeted diagnostic or lint:

```text
note: to test enum variant `Rejected`, write `.Rejected`
```

### Missing rejection path

```text
error: conditional extraction may reject with `Err`,
       which requires an explicit rejection path
```

### Multiple extraction targets

```text
error: enum declares more than one `@extraction_target`
```

### Invalid extraction payload

```text
error: `@extraction_target` does not define a single canonical payload
```

### `while let` with mandatory rejection acknowledgement

```text
error: conditional loop may terminate through `Err`,
       which requires an explicit rejection path

note: use `loop` with `match` to handle the terminating variant explicitly
```

Diagnostics should prefer explaining the violated semantic rule over exposing compiler implementation terminology.

---

# 42. Parser migration

The implementation must explicitly account for the current parser syntax if it differs from the Phase 46 target grammar.

Phase 46 target syntax is:

```tn
if (let value = expression) {
}
```

and:

```tn
while (let value = expression) {
}
```

rather than treating legacy parser behavior as normative by accident.

The parser migration must have dedicated acceptance tests.

Parentheses belong to the target control-flow grammar for this revision.

---

# 43. Implementation plan

Implementation should proceed in separable stages.

| Stage                | Deliverable                                                                                           |
| -------------------- | ----------------------------------------------------------------------------------------------------- |
| Grammar              | Distinguish canonical binding, `.Variant` patterns, constants/paths, and parenthesized control syntax |
| Declarations         | Parse and validate `@extraction_target` and `@must_handle`                                            |
| Attribute validation | Reject duplicates, invalid target shapes, and invalid placement                                       |
| Typed patterns       | Normalize match and conditional source patterns into shared `TypedPattern`                            |
| Canonical extraction | Resolve the extraction target after generic substitution                                              |
| Coverage             | Compute rejected outer-domain variants and `@must_handle` intersection                                |
| Ownership            | Integrate `read`, `write`, RHS `move`, and pattern-level `move`                                       |
| Temporaries          | Guarantee single evaluation and exactly-once destruction                                              |
| Loops                | Apply conditional extraction rules to `while`                                                         |
| Optional             | Integrate native `T?`/`none` with the same conditional machinery                                      |
| Result migration     | Remove nominal `Result` dependency from conditional extraction only                                   |
| Backends             | Verify equivalent observable behavior across lowering strategies                                      |
| Diagnostics          | Add targeted errors and migration notes                                                               |

---

# 44. Required acceptance tests

The initial implementation must include at least the following categories.

### Binding versus fieldless variant

```tn
if (let Rejected = decision) {
}
```

must bind through canonical extraction.

```tn
if (let .Rejected = decision) {
}
```

must test the fieldless variant.

### Explicit payload variant

```tn
if (let .Accepted(value) = decision) {
    use(value)
}
```

### Canonical extraction

```tn
if (let value = result) {
    use(value)
}
```

### Exactly one RHS evaluation

```tn
if (let value = side_effecting_operation()) {
}
```

must call the operation once.

### Optional one-layer extraction

For:

```text
Result<User?, Error>
```

canonical `Result` extraction must produce:

```text
User?
```

not `User`.

### Multiple rejected variants

Coverage must correctly compute all rejected outer variants.

### `@must_handle`

Missing final rejection path must be diagnosed.

### Empty acknowledgement

```tn
else {
}
```

must satisfy the local acknowledgement requirement.

### Incomplete `else if`

```tn
else if (retry) {
    ...
}
```

without final `else` must not satisfy the requirement when a mandatory rejection path remains.

### Whole-value move

```tn
if (let value = move result)
```

must consume the original scrutinee before branch selection.

### Pattern-level move

```tn
if (let move value = result)
```

must follow partial-consuming move semantics and must not consume the container on a rejected match merely because matching occurred.

### Temporary destruction

Success and rejection paths must each destroy every owned value exactly once.

### Early exit

Test:

```tn
return
break
continue
```

from success and rejection paths.

### `while let`

Optional-like rejection without `@must_handle` must terminate normally.

Mandatory rejection must require explicit control flow.

### Backend equivalence

All supported backends must agree on:

* selected branch;
* number of RHS evaluations;
* move state;
* destructor count;
* payload lifetime.

---

# 45. Normative core rules

The minimal normative rule set for this revision is:

```text
1. enum is a closed nominal algebraic data type.

2. match is exhaustive, including when used as a statement.

3. else is the fallback arm; `_` is only a sub-pattern wildcard.

4. enum variants in patterns are written with a leading `.`.

5. match bindings use explicit `let`.

6. `if (let name = expr)` performs canonical conditional extraction.

7. canonical enum extraction requires exactly one valid
   `@extraction_target`.

8. `if (let .Variant(...) = expr)` performs an explicit
   refutable variant pattern.

9. canonical extraction removes exactly one layer.

10. match patterns and conditional patterns may differ in source grammar
    but normalize to one typed pattern representation.

11. the RHS is evaluated exactly once.

12. default conditional access is `read`.

13. `move` on the RHS consumes the complete scrutinee before matching.

14. `move` in the pattern performs partial-consuming payload extraction
    according to the existing partial-move model.

15. `@must_handle` imposes a local explicit-rejection-path obligation;
    it does not prove semantic error handling.

16. an explicit rejection path is required when:
        R(P) ∩ H(T) ≠ ∅

17. rejection coverage is computed over the directly tested outer domain,
    not recursively through nested payloads.

18. arbitrary guards do not independently prove exhaustive coverage.

19. `while (let ...)` shorthand is permitted only when its rejection set
    does not intersect `@must_handle`.

20. native optional extraction succeeds on presence and rejects on `none`.

21. optional values have no implicit truthiness.

22. optional absence (`none`) is a runtime value;
    Uninitialized is a storage lifecycle state.

23. conditional extraction becoming generic does not imply that `?`
    propagation has been generalized.

24. all ownership paths must guarantee exactly-once destruction of live
    NeedsDrop values unless ownership has been transferred.
```

---

# 46. Decisions intentionally not frozen here

The following issues remain outside the frozen core of Revision 2:

1. whether nested optionals such as `T??` exist;
2. whether optional nesting is idempotent, flattened, forbidden, or genuinely representable;
3. a generic propagation protocol for `?`;
4. automatic conversion between different residual/error types;
5. whether `@must_handle` should ultimately be renamed `@must_acknowledge`;
6. more advanced guard-based exhaustiveness reasoning;
7. extraction targets with multiple independent payload fields;
8. generalized conditional extraction for non-enum user types.

These decisions must not be inferred from implementation shortcuts made during Phase 46.

---

# 47. Final design position

Phase 46 adopts a deliberately asymmetric but unified model:

```text
match
    → complete structural matching
    → explicit bindings
    → exhaustiveness

if (let ...)
    → concise conditional extraction
    → or explicit refutable pattern
    → local rejection analysis

while (let ...)
    → repeated conditional extraction
    → only when implicit loop termination is semantically permitted
```

User-defined enums participate through declaration metadata:

```text
@extraction_target
    → canonical success/extraction variant

@must_handle
    → variant whose rejection requires an explicit path
```

These annotations are orthogonal.

They do not define propagation.

They do not recursively unwrap nested values.

They do not replace ownership semantics.

The compiler architecture remains unified:

```text
different source ergonomics
        ↓
shared typed patterns
        ↓
shared coverage analysis
        ↓
shared ownership analysis
        ↓
shared decision-tree lowering
```

The critical ownership distinction is:

```text
if (let value = move result)
    → move the whole scrutinee

if (let move value = result)
    → move the extracted payload under partial-move rules
```

The critical grammar distinction is:

```text
value
    → binding / canonical extraction

.Rejected
    → explicit variant

.Accepted(value)
    → explicit variant with payload binding
```

No capitalization heuristic or name-resolution ambiguity is required.

This gives TypedNative one coherent pattern infrastructure while preserving concise human-facing syntax for the common success-extraction case.
