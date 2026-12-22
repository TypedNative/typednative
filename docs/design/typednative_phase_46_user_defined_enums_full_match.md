# TypedNative Design — Phase 46

## User-Defined Enums + Full Match

**Status:** Draft design (Revision 2)

**Phase:** 46 — companion draft, subordinate to the frozen specification.

**Authority:** [Phase 46](../plans/phase-46-patterns-enums.md) and its
[canonical design](phase_46_union.md) take precedence. This companion neither
replaces conditional extraction nor reopens frozen ownership decisions.
Ellipsis examples are schematic, not executable acceptance tests.

**Revision 2:** aligns method syntax, conditional extraction, guard/move
lifetimes and structural introspection with the existing phase.

**Scope:** user-defined enums, algebraic data types, enum payloads, pattern matching, exhaustiveness, match access semantics, lowering strategy, and compile-time enum introspection.

---

## 1. Goals

Phase 46 defines:

- user-defined enums;
- payload-carrying variants;
- structured variants;
- generic enums;
- exhaustive `match`;
- literal, variant, nested, and structural patterns;
- explicit binding syntax inside patterns;
- guards;
- fallback handling through `else`;
- interaction between `match` and `read` / `write` / `move`;
- enum representation and discriminants;
- compile-time introspection over enum variants;
- optimization/lowering expectations for `match`.

The primary design goal is for enums to be expressive enough that abstractions such as:

```tn
enum Option<T> {
    Some(T),
    None,
}

enum Result<T, E> {
    Ok(T),
    Err(E),
}
```

can use ordinary enum construction and matching. Native T? remains distinct from a user-defined Option<T>. Only conditional extraction is decoupled from nominal Result; replacing all built-in Result machinery or generalizing ? propagation is out of scope.

---

# 2. Enum model

A TypedNative `enum` is a closed nominal algebraic data type.

It is not merely an integer with symbolic names.

```tn
enum Direction {
    North,
    South,
    East,
    West,
}
```

Variants may carry no payload, positional payloads, or structured payloads:

```tn
enum Message {
    Quit,

    Move {
        x: f32,
        y: f32,
    },

    Write(string),
}
```

Conceptually:

```text
enum
    = closed set of nominal variants
    + optional payload per variant
```

---

# 3. Enum nominal identity

Enums are nominal types.

```tn
enum A {
    Value(i32),
}

enum B {
    Value(i32),
}
```

These are distinct even though their structures are identical:

```text
A.Value != B.Value
```

Conceptually:

```text
VariantDeclId =
    EnumDefId
    + VariantDefId
```

Generic substitutions belong to the concrete instantiated enum type.

```text
Option<i32>.Some
Option<string>.Some
```

originate from the same nominal variant declaration but belong to different instantiated enum types.

---

# 4. Variant construction

Variants act as constructors.

Given:

```tn
enum Option<T> {
    Some(T),
    None,
}
```

conceptually:

```text
Option.Some<T>(T): Option<T>
Option.None<T>     -> Option<T>
```

Example:

```tn
let a = Option.Some(10)
let b: Option<i32> = Option.None
```

When the expected enum type is known, contextual shorthand may be allowed:

```tn
let a: Option<i32> = .Some(10)
let b: Option<i32> = .None
```

The shorthand is syntax only and does not alter variant identity.

---

# 5. Enum representation

The default physical representation of an enum is implementation-defined.

For:

```tn
enum Value {
    Int(i64),
    Float(f64),
    Bool(bool),
}
```

the conceptual representation may resemble:

```text
tag
+
payload storage
```

but that is not a guaranteed ABI.

The compiler may use:

- ordinary tag + union layout;
- niche optimization;
- tag elision;
- packing;
- alignment/layout optimization;
- other equivalent representations.

The source-language semantics must not depend on the chosen internal tag encoding.

---

# 6. No implicit enum-to-integer conversion

A normal enum is not an integer type.

Invalid:

```tn
enum Direction {
    North,
    South,
    East,
    West,
}

let direction = Direction.North
let value: i32 = direction
```

Even if the compiler internally represents `Direction.North` using an integer tag, that representation is not automatically exposed.

```text
semantic enum value
≠
runtime tag encoding
```

---

# 7. Explicit representation

Low-level interfaces may require a specified representation.

```tn
@repr(u8)
enum PacketType {
    Data = 1,
    Ack = 2,
    Close = 3,
}
```

For a representation-constrained fieldless enum, explicit discriminants may be part of the ABI.

Phase 46 initially restricts explicit numeric discriminants to fieldless enums.

Valid:

```tn
@repr(u8)
enum Status {
    Idle = 0,
    Running = 1,
    Failed = 2,
}
```

Not supported initially:

```tn
enum Result<T, E> {
    Ok(T) = 0,
    Err(E) = 1,
}
```

Payload enums remain algebraic data types whose physical representation is controlled by layout/codegen rules.

---

# 8. Closed enums

User-defined enums are closed.

TypedNative does not introduce:

```tn
@non_exhaustive
```

or open-enum semantics.

Adding a new variant is therefore potentially a source-breaking API change for callers that intentionally enumerate all variants.

```tn
match (error) {
    .Io => handle_io()
    .Parse => handle_parse()
}
```

If a future version adds `.Network`, the match no longer compiles.

If a caller wants forward-compatible fallback behavior, that policy is expressed at the match site using `else`.

---

# 9. Match

`match` performs pattern matching over a value.

```tn
match (direction) {
    .North => north()
    .South => south()
    .East  => east()
    .West  => west()
}
```

`match` is exhaustive by default.

Invalid:

```tn
match (direction) {
    .North => north()
    .South => south()
}
```

Expected diagnostic:

```text
error: non-exhaustive match

missing variants:
    Direction.East
    Direction.West
```

---

# 10. `else` is the fallback arm

The catch-all arm is:

```tn
else => ...
```

not:

```tn
_ => ...
```

Example:

```tn
match (direction) {
    .North => north()
    .South => south()

    else => other()
}
```

At most one `else` is permitted; it must be last and unguarded.
A top-level `_` fallback is rejected; nested wildcards remain valid.

`else` serves two purposes:

1. covering values not explicitly handled now;
2. expressing forward-compatible behavior if the matched enum later gains additional variants.

Therefore a currently-unreachable `else` is valid:

```tn
match (direction) {
    .North => ...
    .South => ...
    .East => ...
    .West => ...

    else => ...
}
```

Even though all currently-known variants are covered.

The consumer decides whether to depend on the complete variant set or use a fallback.

---

# 11. Match is an expression

`match` may produce a value.

```tn
let text = match (direction) {
    .North => "north"
    .South => "south"
    .East  => "east"
    .West  => "west"
}
```

Every arm body must be well-formed and type-checked, including a currently
unreachable compatibility fallback. Reachability does not exempt invalid names
or accesses. Result-type compatibility follows the frozen match rules.

An arm with type `Never` does not constrain the result type.

```tn
let value = match (result) {
    .Ok(let value) => value
    .Err(let error) => panic(error)
}
```

---

# 12. Pattern bindings are explicit

Patterns distinguish:

```text
testing a value
```

from:

```text
introducing a new binding
```

TypedNative uses `let` inside patterns to introduce bindings.

Core rule:

> Patterns test by default. `let` explicitly captures.

Example:

```tn
match (message) {
    .Move {
        x: 0,
        y: 0,
    } => {
        center_stop()
    }

    .Move {
        let x,
        let y,
    } => {
        move_to(x, y)
    }
}
```

Interpretation:

```text
x: 0
    test field `x` against literal 0

let x
    bind field `x` to a new local named `x`
```

---

# 13. Structured pattern syntax

For a structured variant, the explicit field form applies a sub-pattern:

```text
field: pattern
```

Example:

```tn
.Move {
    x: 0,
    y: 10,
}
```

means:

```text
field x must match 0
field y must match 10
```

## 13.1 Binding with the same field name

```tn
.Move {
    let x,
    let y,
}
```

is shorthand for:

```tn
.Move {
    x: let x,
    y: let y,
}
```

The shorthand is unambiguous because `let` explicitly introduces bindings.

## 13.2 Binding under a different name

```tn
.Move {
    x: let move_x,
    y: let move_y,
} => {
    move_to(move_x, move_y)
}
```

## 13.3 Bare identifiers do not bind

This is not valid binding syntax:

```tn
.Move {
    x,
    y,
}
```

New bindings require `let`.

---

# 14. Positional variant patterns

For positional variants, bindings remain explicit:

```tn
match (result) {
    .Ok(let value) => use(value)
    .Err(let error) => report(error)
}
```

Literal and nested patterns may also be used:

```tn
match (value) {
    .Some(0) => zero()
    .Some(let value) => non_zero(value)
    .None => empty()
}
```

---

# 15. Wildcard pattern

`_` remains available as a sub-pattern wildcard.

```tn
match (message) {
    .Move {
        x: _,
        let y,
    } => {
        use(y)
    }

    else => {}
}
```

The distinction is:

```text
_       = ignore this matched sub-value
let x   = capture this matched sub-value
else    = fallback match arm
```

---

# 16. Nested patterns

Patterns may nest.

```tn
match (value) {
    .Ok(.Some(let value)) => use(value)
    .Ok(.None) => empty()
    .Err(let error) => report(error)
}
```

Structured nesting is also supported:

```tn
match (message) {
    .Move {
        x: .Some(let x),
        y: 0,
    } => {
        horizontal_move(x)
    }

    else => {}
}
```

---

# 17. Literal patterns

`match` is not restricted to enums.

```tn
match (value) {
    0 => zero()
    1 => one()
    2 => two()

    else => other()
}
```

For effectively open domains such as `i32`, an `else` arm is generally required unless the compiler can prove the complete domain is covered.

Literal patterns do not introduce bindings.

---

# 18. Range patterns

When TypedNative's general range syntax is available, ranges may be used as patterns.

```tn
match (value) {
    0 => zero()
    1..10 => small()
    10..100 => medium()

    else => large()
}
```

Phase 46 does not invent match-specific range syntax.

---

# 19. Guards

Match arms may have guards.

```tn
match (value) {
    .Some(let x) if (x > 100) => large(x)
    .Some(let x) => normal(x)
    .None => empty()
}
```

A guarded arm does not by itself prove full coverage of the underlying pattern.

This is non-exhaustive:

```tn
match (value) {
    .Some(let x) if (x > 0) => positive(x)
    .None => empty()
}
```

because `Some(x)` where `x <= 0` remains uncovered.

---

# 20. Arm order

Arms are semantically tested in source order where patterns overlap.

The compiler must detect explicit unreachable arms.

```tn
match (value) {
    .Some(let x) => a(x)
    .Some(10) => b()
    .None => c()
}
```

The second arm is unreachable.

Expected diagnostic:

```text
error: unreachable match arm

`.Some(10)` is already covered by a previous arm
```

Explicit unreachable arms are errors.

A currently-unreachable `else` remains permitted because it also expresses a compatibility policy.

---

# 21. Match access semantics

`match` integrates directly with TypedNative's `read` / `write` / `move` ownership model.

The mode applied to the scrutinee determines the access mode of captured payloads.

## 21.1 Default access

A plain:

```tn
match (value) {
    ...
}
```

is shorthand for:

```tn
match (read value) {
    ...
}
```

Plain matching never silently consumes a value.

## 21.2 Read match

```tn
match (read result) {
    .Ok(let value) => inspect(value)
    .Err(let error) => inspect(error)
}
```

The enum remains `Live`.

Bindings introduced through `let` receive read access appropriate to the type/access model.

## 21.3 Write match

```tn
match (write state) {
    .Running {
        count: let count,
    } => {
        count += 1
    }

    else => {}
}
```

Captured payloads receive writable access and the enum remains in place.

## 21.4 Move match

```tn
match (move result) {
    .Ok(let value) => consume(value)
    .Err(let error) => consume(error)
}
```

Conceptually:

```text
result:
    Live → Moved
```

For the initial language model, a move-match consumes the whole enum.

Variant-sensitive partial-move state of the original binding is not introduced
by RHS `move`. Explicit pattern-level moves remain governed by Phase 28.

Evaluate the scrutinee once into a temporary. Pattern tests and guards inspect
payloads before transferring them into owning arm bindings. Commit owning
captures only after the guard succeeds; a false guard continues with the intact
temporary. Guards must not consume or invalidate storage needed by later arms.
Read/write accesses remain subject to the existing alias rules.

Every exit destroys remaining owned payloads exactly once; transferred payloads
are excluded from temporary destruction. The original whole-moved binding
remains moved even when a guard fails.

---

# 22. Bindings inherit match access mode

`let` answers:

> Does this pattern create a binding?

`read` / `write` / `move` answer:

> What kind of access does that binding receive?

```tn
match (read message) {
    .Move { let x, let y } => inspect(x, y)
    else => {}
}
```

```tn
match (write message) {
    .Move { let x, let y } => {
        x += 1
        y += 1
    }
    else => {}
}
```

```tn
match (move message) {
    .Move { let x, let y } => {
        consume(x)
        consume(y)
    }
    else => {}
}
```

This avoids hidden match-binding modes.

---

# 23. Match lowering

`match` defines source semantics, not a fixed branching implementation.

The compiler may lower a match into a decision tree or decision DAG.

```tn
match (value) {
    0 => zero()
    1 => one()
    2 => two()
    3 => three()

    else => other()
}
```

may lower conceptually to:

```text
switch value:
    0 -> block_zero
    1 -> block_one
    2 -> block_two
    3 -> block_three
    default -> block_other
```

The backend remains free to choose:

- jump tables;
- compare chains;
- binary-search/branch trees;
- bit tests;
- target-specific dispatch;
- profile-guided forms.

A source `match` does not promise a specific low-level strategy.

## 23.1 Dense value matches

Dense literal/tag matches are natural candidates for an IR `switch` and, when profitable, backend jump tables.

## 23.2 Sparse value matches

Sparse patterns should not force a large jump table.

```tn
match (x) {
    1 => ...
    1000 => ...
    50000 => ...
    9000000 => ...

    else => ...
}
```

may use comparisons or a decision tree.

## 23.3 Enum matches

A simple enum match may lower to a switch over the internal discriminant:

```tn
match (state) {
    .Idle => ...
    .Loading => ...
    .Running => ...
    .Failed => ...
}
```

This does not expose that discriminant to source code.

## 23.4 Structured patterns

```tn
match (message) {
    .Move {
        x: 0,
        y: 0,
    } => {
        center_stop()
    }

    .Move {
        let x,
        let y,
    } => {
        move_to(x, y)
    }

    else => {
        other()
    }
}
```

may lower conceptually to:

```text
1. inspect Message variant/tag

2. if variant == Move:
       inspect x/y
       if x == 0 && y == 0:
           center_stop
       else:
           bind x/y
           move_to

3. otherwise:
       other
```

The compiler should share tests where possible instead of naively re-testing every complete pattern.

---

# 24. Compile-time enum introspection

Enum structure is available to TypedNative's Layer B/meta system.

At minimum, the meta system should expose semantic capabilities equivalent to:

```tn
meta.enum_count<Direction>()
meta.enum_variants<Direction>()
meta.enum_index(Direction.East)
```

The exact API spelling may be refined with the broader meta design.

---

# 25. `meta.enum_index`

`meta.enum_index` returns the zero-based lexical declaration index of a compile-time-known enum variant.

```tn
enum Direction {
    North,
    South,
    East,
    West,
}
```

Then:

```tn
const NORTH_INDEX = meta.enum_index(Direction.North) // 0
const SOUTH_INDEX = meta.enum_index(Direction.South) // 1
const EAST_INDEX  = meta.enum_index(Direction.East)  // 2
const WEST_INDEX  = meta.enum_index(Direction.West)  // 3
```

Normative rule:

> `meta.enum_index` returns the zero-based ordinal of the variant in lexical declaration order.

Reordering variants changes their meta indices.

---

# 26. Enum index is not runtime discriminant

The meta index and physical discriminant are distinct.

```tn
@repr(u8)
enum Packet {
    Hello = 10,
    Data = 20,
    Close = 255,
}
```

Compile-time indices:

```text
meta.enum_index(Packet.Hello) = 0
meta.enum_index(Packet.Data)  = 1
meta.enum_index(Packet.Close) = 2
```

Representation discriminants:

```text
Packet.Hello = 10
Packet.Data  = 20
Packet.Close = 255
```

Therefore:

```text
enum index
    = lexical/declarative ordinal

runtime discriminant
    = physical or ABI representation
```

The two must not be conflated.

---

# 27. Meta iteration over variants

Layer B may iterate structurally over enum variants.

Conceptually:

```tn
for type Variant of Direction.Variants {
    const index = meta.enum_index(Variant)

    // Variant.Name
    // Variant.Payload
    // index
}
```

The exact variant descriptor/query API belongs to Phases 35/42. This is
schematic structural iteration using their existing `for type` mechanism,
not a new `meta for` construct.

Phase 46 establishes that variant declaration order and ordinal index are available during meta evaluation.

---

# 28. Runtime ordinal conversion is not implied

The existence of:

```tn
meta.enum_index(...)
```

does not imply a runtime operation:

```tn
enum_index(runtime_value)
```

A runtime enum value may use a different internal representation.

If runtime ordinal access is later desired, it must be designed explicitly as a separate semantic operation.

Phase 46 only guarantees compile-time enum-index introspection.

---

# 29. Methods and interfaces

Enums participate in the ordinary method/interface system.

```tn
enum Direction {
    North,
    South,
    East,
    West,
}

extension Direction {
    function opposite(read self): Direction {
        return match (self) {
            .North => .South
            .South => .North
            .East => .West
            .West => .East
        }
    }
}
```

Enums may implement interfaces under the same rules as other nominal user-defined types.

---

# 30. Recursive enums

Recursive enum layout follows ordinary recursive-type rules.

Invalid if it requires infinite inline size:

```tn
enum List<T> {
    Node(T, List<T>),
    End,
}
```

Valid with indirection:

```tn
enum List<T> {
    Node(T, Box<List<T>>),
    End,
}
```

---

# 31. Exhaustiveness model

For a closed enum without `else`, the compiler must prove that every variant/domain case is covered.

With `else`, the fallback covers every remaining case.

For literal/range patterns, exhaustiveness uses the pattern domain of the scrutinee type.

Guards do not independently make a pattern exhaustive.

---

# 32. Unreachable-pattern diagnostics

The compiler distinguishes:

```text
explicit unreachable pattern
```

from:

```text
currently-empty fallback policy
```

Explicit unreachable pattern:

```tn
match (option) {
    .Some(let x) => a(x)
    .Some(10) => b()
    .None => c()
}
```

is an error.

But:

```tn
match (option) {
    .Some(let x) => a(x)
    .None => c()

    else => fallback()
}
```

is valid.

---

# 33. Suggested pattern grammar model

Conceptually:

```text
Pattern :=
    LiteralPattern
    VariantPattern
    StructPattern
    TuplePattern
    RangePattern
    WildcardPattern
    BindingPattern
```

Binding:

```text
BindingPattern :=
    "let" Identifier
```

Structured field:

```text
FieldPattern :=
    Identifier ":" Pattern
    | "let" Identifier
```

Therefore:

```tn
.Move {
    x: 0,
    let y,
}
```

means:

```text
x: LiteralPattern(0)

y:
    implicit field name = y
    BindingPattern(let y)
```

Renaming:

```tn
.Move {
    x: let move_x,
}
```

uses the explicit field form.

---

# 34. Suggested compiler representation

Conceptually:

```text
EnumDef
    EnumDefId
    GenericParams
    Variants[]

VariantDef
    VariantDefId
    Name
    PayloadShape
    LexicalIndex
    ExplicitDiscriminant?
```

Patterns may lower into a typed pattern IR:

```text
Pattern
    Variant
    Literal
    Range
    Struct
    Tuple
    Wildcard
    Bind
    Guard
```

A later compilation stage may turn pattern matrices into a decision tree/DAG.

The lowering strategy must preserve:

- source-order semantics for overlapping patterns;
- exhaustiveness diagnostics;
- unreachable-arm diagnostics;
- access semantics;
- correct payload projection;
- efficient shared tests.

---

# 35. Normative summary

Phase 46 defines:

### Enums

```text
closed
nominal
generic-capable
payload-capable
structured-variant-capable
```

### Representation

```text
implementation-defined by default
@repr(...) for explicit low-level representation
no implicit enum-to-integer conversion
```

### Match

```text
exhaustive by default
expression-capable
else = fallback
plain match = read match
write/move explicit
```

### Pattern bindings

```text
patterns test by default
let introduces bindings
bare identifiers do not implicitly bind
_ ignores a sub-value
```

### Exhaustiveness

```text
closed enum + no else
    → all variants must be covered

else present
    → remaining/current/future cases handled by fallback

guarded pattern
    → does not independently prove complete coverage
```

### Optimization

```text
match semantics
    ↓
pattern decision tree / DAG
    ↓
switch / branches / other IR
    ↓
backend optimization
```

Dense literal/tag matches may become jump tables automatically when profitable.

### Meta introspection

```text
meta.enum_count<T>()
meta.enum_variants<T>()
meta.enum_index(Variant)
```

`enum_index` is the zero-based lexical declaration index and is distinct from runtime representation/discriminants.

---

# 36. Design direction

Phase 46 intentionally avoids splitting related concepts into separate features.

Instead of having:

```text
integer enums
tagged unions
variant objects
switch
destructuring switch
runtime discriminant matching
special Option/Result handling
```

TypedNative uses:

```text
enum
+
patterns
+
match
+
read/write/move
+
meta introspection
```

The resulting model is:

```text
Enum declaration
    │
    ├── Variant
    │      ├── no payload
    │      ├── positional payload
    │      └── structured payload
    │
    ▼
Enum value
    │
    ▼
match(read/write/move value)
    │
    ▼
Pattern matrix
    │
    ├── literal tests
    ├── variant tests
    ├── structural projections
    ├── explicit `let` bindings
    ├── nested patterns
    ├── guards
    └── else fallback
    │
    ▼
Exhaustiveness + reachability analysis
    │
    ▼
Decision tree / DAG
    │
    ▼
switch / compare tree / jump table / optimized backend form
```

This keeps ownership intent explicit, keeps pattern binding unambiguous, preserves strong compile-time exhaustiveness checking, and leaves low-level dispatch strategy to the optimizer.


---

# 37. Conditional extraction alignment

The frozen Phase 46 conditional machinery remains part of this design:

```tn
enum Outcome<T, E> {
    @extraction_target Success(T),
    @must_handle Failure(E),
}

if (let value = outcome) {
    inspect(value)
} else {
    // Explicit acknowledgement; payload use is not required.
}

if (let .Failure(error) = outcome) {
    report(error)
}
```

A bare conditional identifier is always a canonical extraction binding.
Variant tests require a leading dot, including fieldless variants. Match-arm
captures use explicit `let`; conditional captures use the outer `let` context.
Both grammars normalize to the same typed patterns.

An extraction target has one canonical payload, is declared at most once,
and removes one layer after generic substitution. Native `T?` retains its
synthetic presence target and `none`; it is not a user-defined `Option<T>`.

For P over T, an explicit rejection path is required when the rejected set
intersects H(T), the values of marked variants of the outer enum. Annotations
inside nested payloads are not recursively enforced. `else {}` suffices;
an `else if` chain needs a final explicit rejection path. This is local
acknowledgement, not a global guarantee of error handling.

`while (let ...)` reevaluates once per iteration and permits no rejected outer
`@must_handle` values; use an explicit loop with match otherwise. RHS `move`
consumes before selection; pattern-level moves obey Phase 28 instead.

Acceptance cases must include shorthand/explicit equivalence, fieldless
variant disambiguation, one-layer optional extraction, rejected marked variants,
false guards before owning captures, and exactly-once destruction on all exits.
