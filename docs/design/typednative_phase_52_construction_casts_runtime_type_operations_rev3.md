# TypedNative Design — Phase 52

## Construction, Casts & Runtime Type Operations

**Status:** Draft Design — Revision 3  
**Phase:** 52  
**Supersedes:** Revision 2  
**Scope:** construction, direct destination initialization, safe coercions, checked runtime conversion, lossy numeric policies, floating-point conversion, range refinement, runtime type checks, downcast, enum representation conversion, runtime type identity, heterogeneous storage, interface existential representation, compile-time type-set specialization, and restricted type erasure foundations.

---

# 1. Objective

Phase 52 defines how TypedNative:

```text
constructs values
converts between types
promotes numeric operands
proves value-range safety
performs checked runtime narrowing
expresses intentional lossy conversion
handles floating-point conversion
tests runtime type identity
downcasts dynamic values
represents heterogeneous values
specializes runtime polymorphism when the concrete type set is known
```

The central design goals are:

```text
safe conversions should be ergonomic

loss should always have an explicit policy

runtime uncertainty should be checked

ownership/lifecycle invariants must survive dynamic typing

heterogeneity should retain as much compile-time information as possible

type erasure should be the last fallback, not the default abstraction
```

The phase is divided conceptually into:

```text
52A — Construction

52B — Coercions & Casts

52C — Runtime Type Operations

52D — Heterogeneous Values & Runtime Type Erasure Foundations
```

---

# 2. Core principles

Phase 52 adopts:

```text
construction ≠ move
move ≠ relocation

provably lossless conversion
    → implicit coercion

runtime-validity-dependent conversion
    → try_cast<T>() -> T?

intentional lossy conversion
    → named conversion policy

arithmetic rounding ≠ cast loss

outer conversion does not retroactively change inner expression types

range refinement may establish later lossless coercion

representation equality ≠ semantic type equality

raw-memory invariant creation is not ordinary casting

closed heterogeneous type set
    → compile-time/generated tagged representation

open heterogeneous type set with meaningful common behavior
    → interface existential representation

unrestricted type erasure
    → last-resort reflective/dynamic boundary
```

TypedNative does not use a general-purpose `as` cast operator in Phase 52.

---

# 3. Why `as` is excluded

The spelling `as` has conflicting semantics across existing languages:

```text
TypeScript
    unchecked type assertion

Rust
    primitive conversion, potentially lossy

Kotlin
    checked cast with exception

C#
    nullable runtime reference cast
```

TypedNative instead expresses the semantic categories explicitly:

```text
implicit coercion

try_cast<T>()

wrapping_cast<T>()

saturating_cast<T>()

round_cast<T>()
```

---

# 4. Construction

Construction creates a valid value directly in its destination storage.

Conceptually:

```text
Uninitialized
    ↓ construct
Live
```

Construction is distinct from:

```text
construct temporary
    ↓
move temporary
```

The compiler should avoid requiring an intermediate relocatable temporary when direct construction is possible.

---

# 5. Direct destination construction

For ordinary movable values, direct destination construction and temporary construction followed by move may be observationally equivalent.

For `FixedAddress` values, direct destination construction may be mandatory.

Example:

```tn
@fixed_address
struct Device {
    handle: DeviceHandle,
    buffer: Buffer,
}
```

Invalid implementation strategy:

```text
temporary Device
    ↓ relocate
final Device
```

when relocation would violate the value's invariants.

---

# 6. Construction inside owning containers

Allocation-backed owners should support direct in-place construction.

Example:

```tn
let device = UniquePtr<Device>.make(
    handle,
    buffer
)
```

Conceptually:

```text
allocate final storage
    ↓
construct Device directly there
    ↓
UniquePtr<Device> becomes Live
```

This allows owning indirection to support `FixedAddress` payloads.

---

# 7. Partial construction failure

If construction initializes:

```text
field A
field B
```

and then fails while constructing:

```text
field C
```

the implementation must:

```text
drop A exactly once
drop B exactly once
not drop C as Live
release owned storage
not expose the outer object as Live
```

No partially initialized object may leak into normal program state.

---

# 8. Constructors and factories

TypedNative does not require a universal `new` keyword.

Ordinary construction:

```tn
let point = Point(10, 20)
```

Named field construction may be supported:

```tn
let point = Point {
    x: 10,
    y: 20,
}
```

Factories remain ordinary functions:

```tn
let db = Database.open(config)?
let image = Image.decode(bytes)?
```

Fallible construction uses ordinary `Result<T,E>`.

---

# 9. Default construction

Default construction is a library protocol, not implicit zero initialization.

Candidate:

```tn
interface Default {
    function default() -> Self
}
```

Usage:

```tn
let config = Config.default()
```

`Default` means:

```text
construct a semantically valid default value
```

not:

```text
fill the representation with zero bytes
```

---

# 10. Conversion families

Phase 52 recognizes:

```text
1. implicit lossless coercion

2. checked runtime conversion

3. explicit lossy-policy conversion

4. runtime type downcast
```

Dynamic downcast reuses `try_cast<T>()` whenever possible.

---

# 11. Implicit lossless coercion

A conversion may happen implicitly only when TypedNative proves:

```text
all valid source values are exactly representable in the destination

and

no nominal/type boundary that requires explicit intent is crossed
```

Examples:

```text
i16 → i32
i16 → i64
i32 → i64

u16 → u32
u32 → u64

f32 → f64

i16 → f32
i32 → f64
```

The integer-to-float examples are allowed only when the entire source integer domain is exactly representable in the destination floating-point format.

---

# 12. Lossless common numeric type

For mixed arithmetic, the compiler selects a common numeric type only when it can exactly represent the complete domains of both operands.

Examples:

```text
i16 + i32 → i32

i16 + i64 → i64

u16 + u32 → u32

i16 + u16 → i32

i32 + f64 → f64

f32 + f64 → f64
```

No implicit common type exists when exact preservation is impossible, for example:

```text
i64 + u64

i64 + f64

u64 + f64
```

unless the language later introduces a larger numeric type that can represent both domains exactly.

---

# 13. Arithmetic promotion is local

Each arithmetic operation determines its type from its operands.

A surrounding assignment or later conversion does not retroactively change earlier arithmetic.

Example:

```tn
const a: i32 = 2_147_483_647
const b: i16 = 1
const c: i64 = 100

let result: i64 =
    a + b + c
```

Typing:

```text
a + b
    i32 + i16
    → i32

then:

intermediate + c
    i32 + i64
    → i64
```

If `a + b` overflows under the language's integer overflow policy, the outer `i64` destination does not repair it.

---

# 14. Explicitly widening evaluation

To force wider intermediate arithmetic:

```tn
let wide_a: i64 = a

let result =
    wide_a +
    b +
    c
```

No `as` operator is needed.

---

# 15. Destination type does not control subexpressions

This:

```tn
let result: i64 = a + b
```

does not mean:

```text
evaluate a + b as i64
```

unless normal operand coercion already selects `i64`.

This keeps expression semantics local and predictable.

---

# 16. Example: mixed integer arithmetic

```tn
const valor_1: i16 = 1
const valor_2: i32 = 1
const valor_3: i64 = 1

let valor_4 =
    valor_1 +
    valor_2 +
    valor_3
```

Resolution:

```text
i16 + i32 → i32

i32 + i64 → i64
```

Therefore:

```text
valor_4: i64
```

No explicit conversion is required.

---

# 17. Arithmetic operator family

The same common-type model applies to:

```text
+
-
*
/
%
```

subject to the semantics of each operator.

Examples:

```text
i16 + i32 → i32
i16 - i64 → i64
i32 * i64 → i64
i16 / i32 → i32
```

Integer division remains integer division.

---

# 18. Runtime checked conversion: `try_cast<T>()`

When the compiler cannot prove that conversion is safe for every possible runtime value:

```tn
try_cast<T>(value)
```

is used.

Return type:

```text
T?
```

Example:

```tn
let value: i64 = input()

if (let small = try_cast<i16>(value)) {
    use(small)
}
```

The fundamental cast does not need a `Result` because the basic outcome is:

```text
representable
or
not representable
```

---

# 19. Numeric `try_cast` is exact

For numeric values:

> `try_cast<T>(value)` succeeds only when the current semantic value is exactly representable in `T`.

Examples:

```tn
try_cast<i16>(100_i64)
// 100

try_cast<i16>(100_000_i64)
// none
```

Floating point:

```tn
try_cast<i32>(3.0_f64)
// 3

try_cast<i32>(3.5_f64)
// none

try_cast<i32>(NaN)
// none

try_cast<i32>(+Infinity)
// none
```

Float narrowing:

```tn
try_cast<f32>(1.5_f64)
// succeeds if exactly representable

try_cast<f32>(0.1_f64)
// none if representation changes the value
```

Strong invariant:

```text
try_cast success
    ⇒ semantic numeric value preserved exactly
```

---

# 20. Range refinement

A runtime value may become implicitly coercible after control-flow analysis proves that its current range fits the destination.

Example:

```tn
let value: i64 = input()

if (i16.contains(value)) {
    let small: i16 = value
}
```

Inside the true branch:

```text
value ∈ i16.Min..i16.Max
```

Therefore the narrowing assignment is proven lossless.

---

# 21. Range proof sources

Range refinement may originate from:

```tn
value >= i16.Min &&
value <= i16.Max
```

or:

```tn
i16.contains(value)
```

Potential future sources include:

```text
numeric match ranges
validated protocol fields
array bounds
closed const predicates
compiler-known invariants
```

Simple explicit comparisons should be supported in the initial model.

---

# 22. Compile-time known narrowing

If the value is known at compile time:

```tn
const value: i64 = 100

const small: i16 = value
```

is valid.

But:

```tn
const value: i64 = 100_000

const small: i16 = value
```

is a compile-time error.

No runtime cast is generated.

---

# 23. Intentional lossy conversion

Potentially lossy conversion requires a named policy:

```text
wrapping_cast<T>()

saturating_cast<T>()

round_cast<T>()
```

---

# 24. `wrapping_cast<T>()`

`wrapping_cast<T>()` is intended primarily for integer-to-integer conversion.

Example:

```tn
let value: u16 = 300

let byte =
    wrapping_cast<u8>(value)

// 44
```

Semantics:

```text
value modulo 2^destination_bit_width
```

Example:

```tn
let value: u32 = 0x1234

let byte =
    wrapping_cast<u8>(value)

// 0x34
```

Floating-point wrapping conversion is not defined.

---

# 25. No `truncating_cast`

TypedNative does not define:

```text
truncating_cast<T>()
```

because truncation has different meanings across numeric families.

Integer narrowing that discards high bits is already:

```tn
wrapping_cast<T>(value)
```

Floating-point truncation is a mathematical operation:

```tn
value.trunc()
```

These remain separate.

---

# 26. Floating-point `trunc`

`trunc()` removes the fractional portion toward zero.

Examples:

```tn
3.9_f64.trunc()
// 3.0

-3.9_f64.trunc()
// -3.0
```

It preserves the floating-point type:

```text
f64.trunc() → f64
f32.trunc() → f32
```

---

# 27. Float-to-int truncating conversion

Explicit composition:

```tn
let value: f64 = input()

let integer =
    try_cast<i32>(
        value.trunc()
    )
```

Examples:

```text
3.9
    trunc → 3.0
    try_cast<i32> → 3

-3.9
    trunc → -3.0
    try_cast<i32> → -3

1e100
    trunc → 1e100
    try_cast<i32> → none

NaN
    trunc → NaN
    try_cast<i32> → none
```

Fraction policy and destination-range policy remain orthogonal.

---

# 28. Other float-to-int policies

The same composition applies to:

```tn
try_cast<i32>(value.round())

try_cast<i32>(value.floor())

try_cast<i32>(value.ceil())
```

The caller explicitly chooses:

```text
trunc
round
floor
ceil
```

before integer conversion.

---

# 29. `saturating_cast<T>()`

`saturating_cast<T>()` clamps to the destination range instead of failing.

Example:

```tn
let value: i64 = 100_000

let small =
    saturating_cast<i16>(value)

// i16.Max
```

Negative:

```tn
let value: i64 = -100_000

let small =
    saturating_cast<i16>(value)

// i16.Min
```

---

# 30. Float-to-int saturation

Fraction handling remains explicit.

Example:

```tn
let result =
    saturating_cast<i32>(
        value.trunc()
    )
```

Here:

```text
trunc()
    chooses fraction behavior

saturating_cast<i32>()
    chooses range behavior
```

---

# 31. NaN behavior for saturation

`NaN` does not naturally order toward either range bound.

Revision 3 leaves the exact policy open.

Candidates:

```text
A. NaN → 0
    makes saturating_cast total

B. NaN rejected
    requires checked handling
```

Infinity behavior is straightforward:

```text
+Infinity → destination.Max

-Infinity → destination.Min
```

For unsigned destinations:

```text
negative values → 0
```

under saturating conversion.

---

# 32. `round_cast<T>()`

`round_cast<T>()` is reserved for conversions whose destination is floating-point and where target-representation rounding is intentionally accepted.

Example:

```tn
let value: f64 = 0.1

let small =
    round_cast<f32>(value)
```

Integer-to-float example:

```tn
let large: i64 = ...

let fp =
    round_cast<f64>(large)
```

when exact coercion is not available.

Recommended default rounding mode:

```text
roundTiesToEven
```

unless a future numeric context selects another policy.

---

# 33. `round_cast` is not float-to-int rounding

This is intentionally not:

```tn
round_cast<i32>(3.9)
```

Instead:

```tn
try_cast<i32>(
    3.9.round()
)
```

or:

```tn
saturating_cast<i32>(
    3.9.round()
)
```

Mathematical rounding remains distinct from destination conversion.

---

# 34. Floating-point arithmetic keeps operand precision

Two `f32` operands produce `f32`:

```tn
let a: f32 = 0.1
let b: f32 = 0.2

let result = a + b
// f32
```

Ordinary floating-point rounding is part of arithmetic semantics and is not a cast failure.

---

# 35. Example: unavoidable `f32` rounding

```tn
const a: f32 = 16_777_216.0
const b: f32 = 1.0

const result = a + b
```

The mathematical result:

```text
16_777_217
```

is not exactly representable in `f32`.

The operation remains valid and produces the defined `f32` rounded result.

---

# 36. Mixed floating-point arithmetic

Safe widening:

```text
f32 + f64 → f64
```

Identical operands preserve their type:

```text
f32 + f32 → f32
f64 + f64 → f64
```

---

# 37. Integer-to-float coercion

Integer-to-float coercion is implicit only when the entire source integer domain is exactly representable in the float destination.

Examples:

```text
i16 → f32
u16 → f32

i32 → f64
u32 → f64
```

Not implicitly safe:

```text
i32 → f32

i64 → f64

u64 → f64
```

These require:

```text
try_cast<T>()
```

for exact conversion, or:

```text
round_cast<T>()
```

when rounding is intentional.

---

# 38. Operand conversion versus final conversion

These expressions may differ:

```tn
let a: f64 = ...
let b: f64 = ...

let x =
    round_cast<f32>(
        a + b
    )
```

versus:

```tn
let x =
    round_cast<f32>(a) +
    round_cast<f32>(b)
```

The first performs addition in `f64`.

The second performs addition in `f32`.

The compiler must preserve that distinction.

---

# 39. Overflow is separate from casting

The conversion system does not collapse:

```text
integer overflow
conversion loss
division by zero
floating rounding
NaN
Infinity
```

into one mechanism.

An outer conversion never repairs or redefines earlier arithmetic overflow.

---

# 40. Pointer conversions

Ordinary casts/coercions must not manufacture memory invariants.

Examples that are not ordinary casts:

```text
Ptr<T> → NonNull<T>

Ptr<T> → Slice<T>

Ptr<u8> → typed safe reference
```

when they require assumptions about:

```text
non-nullness
alignment
lifetime
initialization
length
aliasing
ownership
```

These remain Phase 40 `trusted` operations or explicit pointer APIs.

---

# 41. Representation equality is not semantic equality

Same-layout types remain semantically distinct.

Example:

```tn
distinct UserId = u64
```

`UserId` and `u64` do not become freely interchangeable merely because their physical representation matches.

---

# 42. Nominal upcast

Known nominal subtyping/interface relations may coerce safely.

Example:

```tn
class Animal { ... }

class Dog extends Animal { ... }

let dog = Dog(...)

let animal: Animal = dog
```

This preserves object identity.

No new `Animal` object is constructed.

---

# 43. Interface coercion

A value implementing an interface may coerce to that interface representation when ownership rules permit.

Example:

```tn
interface Drawable {
    function draw(read self)
}

struct Circle implements Drawable {
    ...
}

let circle = Circle(...)

let drawable: Drawable = circle
```

No implicit copy of a `NeedsDrop` value is introduced solely to satisfy interface conversion.

---

# 44. Empty interfaces are invalid

TypedNative does not allow an empty interface to be used as a universal erasure mechanism.

This declaration is invalid:

```tn
interface Any {}
```

Likewise:

```tn
interface Object {}
interface Dynamic {}
interface Value {}
```

with no required behavioral contract are invalid when they exist solely to accept arbitrary unrelated values.

Normative rule:

> An interface must define at least one semantically meaningful requirement directly or through inherited interfaces.

A marker-only empty interface must not be used to recreate `AnyValue` under another name.

Example diagnostic:

```text
error: interface `Any` has no behavioral requirements

empty interfaces cannot be used as universal dynamic value types

consider:
    - a closed enum
    - a meaningful common interface
    - a generic parameter
    - explicit reflection/type-erasure infrastructure
```

---

# 45. Marker interfaces

If TypedNative later needs marker-like semantic traits, they must be defined through explicit language-supported properties/attributes or through a separately specified marker-interface mechanism.

They are not introduced implicitly by permitting arbitrary empty interfaces.

Therefore Phase 52 does not treat:

```tn
interface Serializable {}
```

as valid merely because its name suggests meaning.

The semantic property must be represented by an actual contract/mechanism.

---

# 46. Runtime type test: `is`

For values carrying dynamic type identity:

```tn
if (animal is Dog) {
    ...
}
```

`is` is a predicate.

It does not copy, construct, or transfer ownership.

The true branch may receive a refined static type.

---

# 47. Runtime checked downcast uses `try_cast<T>()`

No separate `as?` syntax is required.

Example:

```tn
if (let dog = try_cast<Dog>(animal)) {
    dog.bark()
}
```

Semantics:

```text
compatible runtime type
    → refined value

incompatible runtime type
    → none
```

---

# 48. Downcast preserves access/ownership mode

A borrowed source does not become owned.

Conceptually:

```text
read Animal
    ↓ try_cast<Dog>
read Dog?
```

Likewise:

```text
write Animal
    ↓ try_cast<Dog>
write Dog?
```

A downcast preserves:

```text
ownership
borrow mode
lifetime
identity
```

---

# 49. Interface downcast

Interfaces may erase concrete structs or classes.

Therefore checked downcast cannot assume heap-object identity.

Example:

```tn
if (let circle = try_cast<Circle>(drawable)) {
    ...
}
```

If `drawable` is borrowed, `circle` remains borrowed.

No implicit copying of a `NeedsDrop` concrete payload occurs.

---

# 50. `@repr` enum conversion

Consider:

```tn
@repr(u32)
enum Status {
    Ok = 0,
    Pending = 1,
    Failed = 2,
}
```

The numeric representation does not make the enum interchangeable with `u32`.

---

# 51. Enum → representation

Conversion from enum to its numeric representation is explicit and infallible.

Candidate:

```tn
let raw =
    status.repr()
```

or:

```tn
let raw =
    status.underlying()
```

Exact naming remains open.

The conversion is explicit because the nominal enum barrier is meaningful even when representation conversion is lossless.

---

# 52. Representation → enum

The inverse direction is checked:

```tn
let raw: u32 = read_from_c()

if (let status = try_cast<Status>(raw)) {
    ...
}
```

Example:

```text
0 → Status.Ok
1 → Status.Pending
2 → Status.Failed
3 → none
```

This integrates directly with Phase 49 FFI.

---

# 53. Enum payload restriction

`try_cast<Enum>(integer)` applies only to a fieldless enum with compatible explicit numeric representation.

Payload-carrying enums do not gain integer construction through this mechanism.

---

# 54. Runtime type identity

Static query:

```tn
let id =
    Point.typeid()
```

Dynamic query:

```tn
let id =
    value.dynamic_typeid()
```

only exists for representations that preserve concrete runtime identity.

Not every value carries runtime type metadata.

---

# 55. `TypeId` is not persistent ABI identity

`TypeId` must not be assumed stable across:

```text
compiler invocations
executables
plugins
package instances
NativeAbiEpoch values
```

Do not conflate:

```text
TypeId

DefId

PackageInstanceId

NativeAbiKey

persistent cross-process GUID identity
```

---

# 56. `TypeInfo`

Rich runtime metadata is queried separately:

```tn
let info =
    Point.typeinfo()
```

Metadata should be emitted on demand rather than globally for every type.

---

# 57. Reflection remains controlled

Dynamic type identity does not imply unrestricted structural reflection.

Phase 52 does not introduce arbitrary field access or mutation for every runtime-known type.

Reflection remains governed by the existing explicit reflection model.

---

# 58. Heterogeneous storage philosophy

TypedNative should not model heterogeneous data as arbitrary erased values by default.

Preference order:

```text
1. Generic<T>

2. closed enum/tagged union

3. meaningful interface

4. interface whose concrete type set can be closed and specialized

5. typed registry / erased outer container with homogeneous payload storage

6. unrestricted runtime type erasure
```

The last option is reserved for genuinely dynamic/reflection-oriented boundaries.

---

# 59. Closed heterogeneity

When the possible types are known:

```text
{A, B, C}
```

the preferred representation is a tagged union/enum.

Example:

```tn
enum Value {
    Integer(i64),
    Float(f64),
    Text(String),
}
```

The compiler can statically determine:

```text
size
alignment
drop behavior
move behavior
variant set
exhaustiveness
```

---

# 60. Compile-time generated heterogeneous enum

Layer B/meta may evolve to synthesize such a closed type set.

Conceptually:

```text
compile-time TypeSet
    ↓
generated enum/tagged union
    ↓
ordinary TypedNative type
```

Example conceptual generated result:

```tn
enum __GeneratedShapeSet {
    Circle(Circle),
    Rectangle(Rectangle),
    Triangle(Triangle),
}
```

The exact meta syntax for creating type declarations remains outside the minimum Phase 52 freeze, but the design explicitly allows such evolution.

---

# 61. Interface polymorphism

If multiple types share meaningful behavior:

```tn
interface Drawable {
    function draw(read self)
}
```

then:

```tn
Array<Drawable>
```

is the preferred abstraction over an arbitrary type-erased array.

Insertion requires:

```text
T implements Drawable
```

Example:

```tn
values.push(Button(...))
values.push(Image(...))
```

while:

```tn
values.push(File(...))
```

is rejected unless `File implements Drawable`.

---

# 62. Interface representation is semantic, not fixed

Source-level:

```tn
Array<Drawable>
```

does not commit to one physical representation.

The compiler may select an optimized lowering depending on the discovered concrete type set.

---

# 63. `ConcreteTypeSet`

The compiler may internally track:

```text
ConcreteTypeSet<I>
```

for polymorphic values of interface/runtime-erased type.

Possible states:

```text
Singleton<T>

Closed<T1, T2, ..., Tn>

Open
```

This is compiler analysis infrastructure, not necessarily a source-language type.

---

# 64. `Singleton<T>` specialization

If the compiler proves:

```text
ConcreteTypeSet<Drawable> =
    Singleton<Button>
```

then:

```tn
Array<Drawable>
```

may lower as if it were:

```tn
Array<Button>
```

when the as-if rule guarantees identical observable semantics.

Benefits:

```text
no tag
no dynamic dispatch
no erased metadata
concrete alignment
concrete stride
inlining
vectorization opportunities
```

---

# 65. Closed-set tagged lowering

If:

```text
ConcreteTypeSet<Drawable> =
    Closed<Button, Image, Label>
```

the compiler may synthesize a tagged representation conceptually equivalent to:

```tn
enum __DrawableSet {
    Button(Button),
    Image(Image),
    Label(Label),
}
```

and lower:

```tn
Array<Drawable>
```

to storage based on that generated closed representation.

---

# 66. Closed-set layout

For inline-eligible types:

```text
PayloadSize =
    max(Size<T1>, Size<T2>, ..., Size<Tn>)

PayloadAlign =
    max(Align<T1>, Align<T2>, ..., Align<Tn>)
```

plus the required discriminant/tag.

This makes:

```text
size
alignment
drop
move
dispatch
```

known statically.

---

# 67. Closed-set dispatch optimization

A call such as:

```tn
for (let shape of shapes) {
    total += shape.area()
}
```

may lower to finite tagged dispatch:

```text
Circle
    → Circle.area

Rectangle
    → Rectangle.area

Triangle
    → Triangle.area
```

This allows:

```text
devirtualization
inlining
constant propagation
specialization
```

where profitable.

---

# 68. Open-set interface representation

If:

```text
ConcreteTypeSet<I> = Open
```

the compiler cannot synthesize a finite closed union.

An open interface representation may use:

```text
concrete data reference/owner
+
dispatch metadata
+
lifecycle information where needed
```

The exact representation is ABI/runtime dependent.

Source semantics must not depend on whether the compiler selected closed or open lowering.

---

# 69. `FixedAddress` and closed-set lowering

A closed set does not automatically imply inline storage eligibility.

If any concrete type is:

```text
FixedAddress
```

or otherwise non-relocatable, moving an inline tagged payload may violate its invariants.

Therefore the compiler must consider:

```text
FixedAddress
Movable
TriviallyRelocatable
NeedsDrop
CompleteLayout
```

before selecting inline representation.

---

# 70. Closed-set inline eligibility

Conceptual condition:

```text
ClosedSetInlineEligible<Ts...> =
    for every T in Ts:

        CompleteLayout<T>
        &&
        Movable<T>
        &&
        !FixedAddress<T>
```

Additional constraints may apply depending on the final relocation model.

If inline storage is invalid, the compiler may still exploit the finite type set using an indirect specialized representation.

---

# 71. Specialized indirect closed set

Example conceptual lowering:

```text
tag
+
stable indirect payload owner
```

The set remains closed and dispatch remains finite, but payload address stability is preserved.

Thus:

```text
closed set
```

and:

```text
inline storage
```

are distinct decisions.

---

# 72. Compile-time known `Array<AnyValue>`-like cases

If a future reflective abstraction allows something semantically equivalent to:

```tn
Array<AnyValue>
```

and all inserted concrete types are statically discoverable:

```text
{Position, Velocity, Health}
```

the compiler may replace the physical representation with a closed tagged type.

The source semantics remain dynamic, but the runtime representation does not need to remain fully erased.

---

# 73. Closed-world proof requirements

This optimization is valid only if the compiler can prove that no unknown type can later enter the value set.

A set becomes `Open` when, for example:

```text
the collection escapes to unknown code

another package can append arbitrary implementations

a plugin can inject values

reflection can construct arbitrary payloads

the value crosses an open dynamic ABI boundary

a runtime TypeId determines insertion
```

The compiler must not assume a closed world when such paths exist.

---

# 74. Auto-optimization and diagnostics

If the user writes a highly dynamic representation but the compiler proves the concrete set is closed, the compiler may optimize automatically.

An optional lint may report:

```text
warning: dynamically erased collection has a closed concrete type set

concrete types:
    A
    B
    C

the compiler optimized this value using a closed tagged representation

consider declaring:
    - an enum
    - a meaningful interface
```

The optimization should not require source rewriting.

---

# 75. Do not rely on optimizer recovery as language style

TypedNative should not encourage:

```text
"write Any everywhere and let the optimizer recover types"
```

because a small future change may turn a closed set into an open set and cause a large performance/layout change.

Source should express the strongest semantic contract naturally available.

---

# 76. Type erasure at outer boundaries

Prefer erasing the storage/container boundary rather than every element.

Good pattern:

```text
TypeId
    ↓
ErasedStorage
    ↓
Storage<T>
    ↓
Array<T>
```

instead of:

```text
Array<ErasedValue>
```

This preserves homogeneous contiguous storage inside each concrete storage.

---

# 77. ECS example

Avoid:

```text
Entity
    Map<TypeId, AnyValue>
```

Prefer:

```text
TypeId(Position)
    ↓
Storage<Position>

TypeId(Velocity)
    ↓
Storage<Velocity>

TypeId(Health)
    ↓
Storage<Health>
```

The registry may erase the storage type at the outer boundary, but each payload array remains:

```text
Array<T>
```

with known:

```text
size
alignment
stride
drop
SIMD suitability
```

---

# 78. Typed registry

For dependency injection/property registries/runtime type maps, prefer a typed API:

```tn
registry.insert<Config>(config)

let config =
    registry.get<Config>()
```

rather than exposing:

```tn
get(TypeId) -> AnyValue
```

The implementation may use localized erasure internally.

---

# 79. Erase late, recover early

Normative optimization/design principle:

```text
retain concrete/static type information
    ↓
cross narrow dynamic boundary
    ↓
erase only what is necessary
    ↓
recover/check concrete type quickly
    ↓
continue statically typed
```

Avoid long pipelines where values remain fully erased across many layers.

---

# 80. Unrestricted type erasure is not a primary language abstraction

Revision 3 does not standardize `AnyValue` as a fundamental user-facing type.

Instead, Phase 52 defines enough machinery for future specialized reflective containers:

```text
TypeId
TypeInfo
runtime type checks
borrow-preserving downcast
lifecycle metadata where emitted
```

A future `AnyValue`-like library type may exist for:

```text
debuggers
editor inspectors
dynamic language bridges
reflection systems
foreign dynamic runtimes
serialization tooling internals
```

but it is not the preferred representation for ordinary application polymorphism.

---

# 81. No universal `Any` interface escape hatch

Because arbitrary empty interfaces are invalid, users cannot bypass this design by writing:

```tn
interface Any {}
```

and then:

```tn
Array<Any>
```

as a universal heterogeneous collection.

The language requires either:

```text
a meaningful interface contract
a finite closed type set
or explicit reflection/type-erasure machinery
```

---

# 82. Runtime type-erasure foundation

The minimum runtime support needed for specialized type-erased containers may include an internal/shared type descriptor concept containing some subset of:

```text
TypeId
Size
Align
NeedsDrop
FixedAddress
Movable
drop glue
move glue
```

Only metadata actually required by reachable runtime operations should be emitted.

This descriptor is not automatically part of every value.

---

# 83. Shared descriptor, not per-value metadata duplication

If a future erased container needs runtime lifecycle metadata, metadata should normally be shared per concrete type rather than copied into each value.

Conceptually:

```text
TypeDescriptor<T>
    TypeId
    Size
    Align
    lifecycle operations
```

and erased values reference the descriptor.

Exact runtime layout is deferred.

---

# 84. Runtime type operation matrix

| Operation | Static type knowledge | Runtime type needed | Can fail | Ownership-changing |
|---|---:|---:|---:|---:|
| lossless coercion | yes | no | no | no |
| `try_cast<numeric>` | source/dest known | value | yes (`none`) | no |
| `wrapping_cast` | yes | no | no | no |
| `saturating_cast` | yes | no | no | no |
| `round_cast` | yes | no | no | no |
| `is T` | partial | yes | no | no |
| `try_cast<T>` downcast | partial | yes | yes (`none`) | no |
| consuming erased downcast | partial | yes | yes | yes |

---

# 85. Strong freeze candidates

1. TypedNative does not use a general-purpose `as` cast operator.
2. Provably lossless conversion uses implicit coercion.
3. Coercion requires exact representability and respects nominal barriers.
4. Mixed arithmetic uses a common lossless type when available.
5. Arithmetic promotion is local to each operation.
6. Destination type does not retroactively determine subexpression arithmetic.
7. `try_cast<T>(value) -> T?` is the fundamental checked runtime conversion.
8. Numeric `try_cast` succeeds only when the semantic value is exactly preserved.
9. Range refinement may establish safe narrowing.
10. Compile-time known exact narrowing requires no runtime cast.
11. `wrapping_cast<T>` expresses modular integer narrowing.
12. `saturating_cast<T>` expresses range clamping.
13. `round_cast<T>` is reserved for conversion to floating-point with accepted representation rounding.
14. No `truncating_cast` exists.
15. Float fraction policy is expressed by `trunc`, `round`, `floor`, `ceil`.
16. Float-to-int conversion composes fraction policy with checked/saturating destination conversion.
17. `f32 + f32 → f32`.
18. `f32 + f64 → f64`.
19. Integer-to-float coercion is implicit only when the full integer domain is exactly representable.
20. Pointer invariants cannot be established through ordinary casts.
21. Representation equality does not imply semantic convertibility.
22. Runtime downcast uses `try_cast<T>()`.
23. Checked downcast preserves ownership/access mode.
24. Enum→representation conversion is explicit and infallible.
25. Representation→enum conversion uses `try_cast<Enum>()`.
26. Empty universal interfaces such as `interface Any {}` are invalid.
27. Interfaces must provide a meaningful behavioral contract.
28. Heterogeneous values prefer generics, closed enums, or meaningful interfaces over unrestricted erasure.
29. Compiler tracks a conceptual `ConcreteTypeSet` where useful.
30. Singleton concrete sets may specialize to the concrete type.
31. Closed finite sets may lower to compiler-generated tagged unions.
32. Closed-set inline layout must respect `FixedAddress`, `Movable`, layout, and lifecycle constraints.
33. Open sets use an interface existential/runtime representation.
34. Source semantics do not depend on closed/open physical lowering choice.
35. Type erasure should occur at the narrowest practical boundary.
36. Erasing an outer storage/container is preferred over erasing every payload element.
37. `AnyValue` is not a required fundamental TypedNative abstraction in Phase 52.

---

# 86. Open decisions

```text
exact named-construction syntax

exact Default protocol placement

integer overflow runtime policy

range-analysis sophistication

NaN policy for saturating float→int

round_cast alternate rounding modes

enum representation accessor:
    repr()
    underlying()

whether all classes inherently expose dynamic TypeId

interface existential ABI/layout

exact ownership representation for open interface values

meta syntax for generating enum variants/types from TypeSet

whether generated closed enums are visible to diagnostics/reflection

whether compiler exposes ConcreteTypeSet to Layer B

marker-interface mechanism, if any

exact runtime TypeDescriptor representation

future specialized erased container API
```

---

# 87. Required tests

## Construction

```text
direct construction
fallible factory
partial-field cleanup
FixedAddress direct construction
UniquePtr<FixedAddress>.make
exactly-once drop after failed construction
```

## Lossless coercion

```text
i16 → i32
i32 → i64
f32 → f64
i16 → f32
i32 → f64

i32 → f32 rejected
i64 → f64 rejected

nominal enum → integer not implicit
distinct nominal barrier respected
```

## Mixed arithmetic

```text
i16 + i32 → i32
i16 + i64 → i64
i16 + u16 → i32
i32 + f64 → f64

i64 + u64 rejected
i64 + f64 rejected

outer destination does not change subexpression type
```

## `try_cast`

```text
i64 100 → i16 succeeds
i64 100000 → i16 none

f64 3.0 → i32 succeeds
f64 3.5 → i32 none

NaN → integer none
Infinity → integer none

exact f64 → f32 succeeds
inexact f64 → f32 none
```

## Range refinement

```text
i16.contains(i64_value) permits i16 assignment
explicit min/max proof permits narrowing
narrowing outside proven region rejected
```

## Lossy policies

```text
wrapping_cast<u8>(300_u16) == 44

saturating_cast<i16>(100000_i64) == i16.Max

saturating_cast<i16>(-100000_i64) == i16.Min

round_cast<f32>(f64_value) performs defined FP rounding

trunc/floor/ceil/round compose with try_cast
```

## Runtime type operations

```text
class upcast
interface upcast
is-test
true-branch refinement
try_cast<Derived>(Base)
failed downcast returns none
borrowed downcast stays borrowed
interface-backed struct downcast
no implicit copy of NeedsDrop payload
```

## Empty interface validation

```text
interface Any {} rejected

interface Object {} rejected when empty

interface Drawable {
    function draw(read self)
}
accepted

inherited meaningful requirements count toward non-empty interface validation
```

## Closed polymorphism lowering

```text
Singleton<T> specializes to concrete representation

Closed<A,B,C> can synthesize tagged union

generated union has correct max alignment

generated union has correct max payload size

drop dispatch is correct

move behavior is correct

FixedAddress variant prevents invalid inline relocation

closed set becomes Open when arbitrary external insertion is possible
```

## Typed heterogeneous storage

```text
Array<Interface> only accepts implementing types

closed interface set may devirtualize

open interface set remains valid with existential representation

typed registry preserves Storage<T> homogeneous layout
```

## Enum representation

```text
repr enum → integer explicit
valid integer → enum succeeds
invalid integer → enum none
payload enum does not accept integer cast
```

---

# 88. Cross-phase alignment

## Phase 24

Interfaces provide the behavioral contract used by open polymorphism.

Empty interfaces are rejected to prevent universal untyped storage through interface syntax.

## Phase 37

Generated heterogeneous representations must preserve lifecycle, move, drop, relocation, and `FixedAddress` semantics.

## Phase 40

Raw pointer reinterpretation remains governed by `trusted`.

## Structural Meta / Layer B

The design explicitly permits future compile-time generation of closed tagged representations from finite type sets.

Generated declarations participate in the existing fixed-point declaration-generation model.

## Phase 44

Runtime `TypeId` remains distinct from compiler/package/ABI identity.

## Phase 46

`try_cast<T>() -> T?` composes directly with:

```tn
if (let value = try_cast<T>(source)) {
    ...
}
```

## Phase 47

Const values use the same exactness principles for numeric conversion.

## Phase 48

Generic interfaces/extensions may provide helper APIs without compiler hardcoding.

## Phase 49

Numeric `@repr` enum conversion integrates with C FFI.

Open runtime polymorphism does not automatically imply a stable C/native ABI representation.

## Phase 50

Collections remain statically homogeneous by element type.

Dynamic polymorphism should normally be expressed through a meaningful interface or generated/declared enum rather than `Array<AnyValue>`.

---

# 89. Final design position

Phase 52 Revision 3 adopts two complementary ideas:

```text
conversion semantics remain explicit and exact

runtime polymorphism preserves compile-time information whenever possible
```

Safe numeric conversion requires no ceremony:

```tn
let small: i16 = 10

let large: i64 = small
```

Runtime narrowing is checked:

```tn
if (let small = try_cast<i16>(value)) {
    ...
}
```

Intentional loss names the policy:

```tn
wrapping_cast<u8>(value)

saturating_cast<i16>(value)

round_cast<f32>(value)
```

Floating-point fraction policy is orthogonal:

```tn
try_cast<i32>(value.trunc())

try_cast<i32>(value.round())

try_cast<i32>(value.floor())

try_cast<i32>(value.ceil())
```

For runtime polymorphism, TypedNative prefers:

```text
concrete/generic type
    ↓
closed enum
    ↓
meaningful interface
    ↓
compiler-specialized closed interface set
    ↓
open interface existential
    ↓
explicit reflection/type erasure
```

A universal empty interface is deliberately invalid:

```tn
interface Any {}
// compile error
```

because it would provide no semantic contract and would merely recreate an unrestricted dynamic value type.

When the compiler can determine a finite concrete type set:

```text
Singleton<T>
    → specialize to T

Closed<T1..Tn>
    → generated tagged representation

Open
    → interface existential/runtime representation
```

The key invariant is:

> Heterogeneity does not imply immediate type erasure. TypedNative retains or reconstructs a finite type set whenever possible, allowing size, alignment, lifecycle, dispatch, and optimization decisions to remain compile-time properties.

And:

> Unrestricted type erasure is reserved for genuinely reflective or dynamic boundaries where neither a finite type set nor a meaningful common interface can describe the values.
