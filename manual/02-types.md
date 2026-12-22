# Types

[Manual](index.md) · [Previous: Syntax](01-syntax.md) · [Next: Declarations](03-declarations.md)

Choose a type by the value it represents and the ownership it carries. This
chapter covers scalar values, aggregates, collections, callable values and
runtime type erasure. For a quick decision: use `[T; N]` for a fixed inline
shape, `[T]` for an exact-size dynamic owner, and `Slice<T>` for a borrowed view.
Use `alloc.array.Array<T>` when the collection must grow.

The layout tables describe the 64-bit profile unless they say otherwise.
Representation size does not establish type identity, ownership, or a public ABI
contract; use [Public ABI](08-public-abi.md) for boundary rules.

**Source authorities:** [Core type rules](../docs/plans/phase-03-type-system.md) · [Numeric and runtime conversions](../docs/plans/phase-52-construction-casts-runtime-type-operations.md) · [Fixed arrays, owners and views](../docs/plans/phase-54-fixed-arrays-const-generics.md) · [Native vector and matrix types](../docs/plans/phase-30-vectors-matrices.md). The [phase index](../docs/plans/README.md)
records implementation status and precedence; frozen phase rules take priority
over this explanatory reference.

**Examples:** fenced snippets illustrate the surrounding rule and may omit
imports, declarations or an enclosing function. They are not all standalone
programs or execution claims. The complete [types example](examples/types.tn)
is validated separately from these fragments.

**On this page:** [2.1 Inventory](#21-the-type-inventory) ·
[2.2 Numbers and conversions](#22-integers-floats-and-conversions) · [2.3 string](#23-string) ·
[2.4 Optionals](#24-optionals--t) · [2.5 Result](#25-resultt-e) · [2.6 Tuples](#26-tuples) ·
[2.7 Arrays and slices](#27-arrays-and-slices) · [2.8 Function types](#28-function-types) ·
[2.9 Vectors](#29-vectors-matrices-simd-masks) · [2.10 Pointers](#210-pointers-and-pinning) ·
[2.13 Aggregates](#213-user-defined-aggregates) · [2.17 What does not exist](#217-what-does-not-exist)

The following program contrasts exact numeric widening, explicit conversion
policies, fixed arrays, dynamic owners and borrowed slice arguments:

```tn
import alloc.array.Array;

function sum(read s: Slice<i32>): i32 {
    let total = 0;
    for v of s { total = total + v; }
    return total;
}

function main(): void {
    let small: i16 = 2;
    let mid: i32 = 40;
    let wide: i64 = mid;                      // exact widening: implicit
    print(small + mid);                       // i16 + i32 -> i32: 42
    let big: i64 = 300;
    print(try_cast<u8>(big) ?? 0);            // 0: does not fit
    print(wrapping_cast<u8>(big));            // 44
    print(saturating_cast<u8>(big));          // 255
    let fixed: [i32; 3] = [1, 2, 3];
    let owned: [i32] = [4, 5, 6];
    print(sum(fixed[..]));                    // 6: a fixed array becomes a slice explicitly
    print(sum(owned));                        // 15: an owned array coerces at an argument
    let named: Array<i32, 4> = [1, 2, 3, 4];  // alias of [i32; 4]
    print(named.len());                       // 4
}
```

---

## 2.1 The type inventory

Layout is byte size / alignment. `Copyable` is the language predicate
(`crates/ty/src/meta.rs::type_copyable_of`), not the Rust trait. `NeedsDrop` means
the value owns storage or a resource and runs drop glue.

| Type | Spelling | Layout | `Copyable` | `NeedsDrop` | Status |
|---|---|---|---|---|---|
| Boolean | `bool` | 1/1 | yes | no | Live |
| Signed integer | `i8` `i16` `i32` `i64` | 1/1, 2/2, 4/4, 8/8 | yes | no | Live |
| Unsigned integer | `u8` `u16` `u32` `u64` | 1/1, 2/2, 4/4, 8/8 | yes | no | Live |
| Float | `f32` `f64` | 4/4, 8/8 | yes | no | Live |
| Character | `char` | 4/4 | yes | no | Live |
| String | `string` | 16/8 | yes | no | Live |
| Unit | `void` | no value | — | no | Live |
| Bottom | (not nameable) | — | yes | no | Live |
| Optional | `T?`, `T??` | 1 byte tag + padding + `T` | iff `T` | iff `T` | Live |
| Result | `Result<T, E>` | tag + `T` + `E`, inline | iff both | iff either | Live |
| Tuple | `(A, B)`, `()`, `(A,)` | C-style aggregate | iff all | iff any | Live |
| Fixed array | `[T; N]` | `N × stride(T)`, target layout | follows `T` | `N > 0` and `T.NeedsDrop` | Live |
| Owned array | `[T]` | 16/8 (`{ptr,len}`) | no | yes | Live; exact-size owner |
| Slice view | `Slice<T>` | 16/8 (`{ptr,len}`) | no (current move-only view) | no | Live |
| Function (closure) | `function(A) -> R` | 16/8 (`{fn,env}`) | **no** | yes | Live |
| Function pointer | `extern(C) function(A) -> R` | 8/8 | yes | no | Live |
| Public function pointer | `extern(public) function(A) -> R` | 8/8 | yes | no | Live — scalar, `bool`, enum, cell and `Slice<scalar>` positions; see [`08`](08-public-abi.md) §8.7 |
| Pointer | `Ptr<T>` | 8/8 | yes | no | Live |
| Non-null pointer | `NonNull<T>` | 8/8 | yes | no | Live |
| Pinned handle | `Pinned<T>` | 8/8 | **no** | no | Live |
| Aligned pointer | `AlignedPtr<T, N>` | 8/8 | yes | no | Live |
| Raw column | `RawColumn<T>` | 16/8 | yes | no | Partial |
| Type set | `TypeSet<A, B, …>` | 16/8 | yes | no | Live |
| Range (iterable) | `Range<T>`, `RangeInclusive<T>` | `{start,end}` | iff `T` | iff `T` | Live |
| Range (from) | `RangeFrom<T>` | `{start}` | iff `T` | iff `T` | Partial |
| Range (bound) | `RangeTo<T>`, `RangeToInclusive<T>`, `RangeFull` | `{end}` / zero | iff `T` | iff `T` | Partial |
| Vector | `vec<T,N>`, `vec2/3/4`, `ivec2/3/4`, `uvec2/3/4` | `N × sizeof(T)`, vector align | yes | no | Live |
| Matrix | `mat<T,R,C>`, `mat2/3/4` | `R×C×sizeof(T)` | yes | no | Live |
| SIMD | `simd<T,N>` | `N × sizeof(T)` | yes | no | Live |
| SIMD mask | `mask<N>` | `N` bytes, align 1 | yes | no | Live |
| Struct | `Name<…>` | computed, C-style | all fields copyable and no destructor/address restriction | fields or own destructor | Live |
| Enum | `Name<…>` | tag + payload | iff all payloads | iff any payload | Live |
| Distinct | `Name` | same as base | same as base | same as base | Live |
| Class | `Name<…>` | 8/8 handle | **yes** | no (GC) | Live |
| Interface value | `Name<…>` | 16/8 `{data, itable}` | **no** | no | Live |
| Unknown (the box) | `unknown` | 16/8 `{ info, payload }` | **no** | yes | Live (LLVM) |
| Generic parameter | `T` | depends on substitution | depends | depends | Live |
| Const parameter | `const N: usize` | compile-time only | n/a | n/a | Live |
| Type pack | `...Ts`, `Ts...` | compile-time only | n/a | n/a | Live |

Representative sizes on the 64-bit profile:

```
bool=1  i8=1  i64=8  f64=8  char=4  string=16  i32?=8
Result<i32,string>=24  (i32,u8)=8  [i32;4]=16  struct{i32,u8}=8
vec<f32,3>=16  mat<f32,2,2>=16  simd<i32,4>=16  mask<4>=4  Ptr<i32>=8
align_of(vec<f32,3>)=16
```

### The compiler-known name list

These names are seeded by the resolver and usable without an import
(`crates/resolve/src/prelude.rs`). Anything else must be declared or imported.

```
bool i8 i16 i32 i64 u8 u16 u32 u64 f32 f64 char string void unknown
usize isize
c_char c_schar c_uchar c_short c_ushort c_int c_uint c_long c_ulong
c_longlong c_ulonglong c_size_t c_ptrdiff_t
Slice Range RangeInclusive RangeFrom RangeTo RangeToInclusive RangeFull
Ptr NonNull Pinned AlignedPtr TypeSet RawColumn
vec mat vec2 vec3 vec4 ivec2 ivec3 ivec4 uvec2 uvec3 uvec4 mat2 mat3 mat4 simd mask
```

`usize` and `isize` are their own kinds, laid out at the **target's pointer width**
(4 bytes on a 32-bit target, 8 on a 64-bit one). In source they remain
interconvertible with `u64`/`i64` (`let b: u64 = a;` with `a: usize` compiles, and
`usize + u64` is allowed), so portable code that must not depend on the width should
avoid mixing them. The [conversion contract](../docs/plans/phase-52-construction-casts-runtime-type-operations.md)
excludes pointer-width/fixed-width pairs from implicit widening; acceptance of an
alias-like pair is an implementation discrepancy, not a portability guarantee.
Public ABI signatures reject them (`E5308`, [`08`](08-public-abi.md)).

`Array<T, N>` is not a prelude name. With `import alloc.array.Array;` the
**two-argument** `Array<T, N>` is an alias of the fixed array `[T; N]`; the
one-argument `Array<T>` is the library growable array, and using either without the
import is `E0202`. The plain spelling `[T; N]` always works.

---

## 2.2 Integers, floats, and conversions

| Property | Rule |
|---|---|
| Widths | exactly 8, 16, 32, 64 bits; no `i128`/`u128` |
| Literal typing | unsuffixed literals are inferred from context; `let b: i64 = 1` works |
| Literal range check | a literal that does not fit the destination is `E0314` |
| Overflow at run time | traps through `tn_arith_trap` (`P03` §5.5) at every optimisation level; no unchecked mode |
| Division by zero | traps |
| `MIN / -1` | traps |
| Shift count ≥ width | traps |
| Explicit policies | [`std.math` checked, wrapping and saturating functions](09-stdlib.md#integer-arithmetic-and-bits) |

### Implicit conversion: exact widening only

Since Phase 52 rev 3 (`P52-02`, `P03` rev 29) a value converts **implicitly** when
the conversion is exact for every value of the source type, at the sites where a
value meets a type: an argument, an annotated `let`, `return`, an assignment or
compound assignment, a struct field, and an array-literal element of one source
type. Mixed-width arithmetic and comparison use the **lossless common type**.

| Source → target | Implicit? |
|---|---|
| `i8`→`i16`→`i32`→`i64`, `u8`→`u16`→`u32`→`u64` | yes (widening) |
| unsigned → wider signed (`u16 → i32`) | yes |
| `f32 → f64` | yes |
| `i16`/`i32` → `f64`, `i8`/`i16`/`u8`/`u16` → `f32` | yes (every value is representable) |
| `i32 → f32`, `i64 → f64` | no — not every value is exact |
| narrowing (`i64 → i32`), sign change at equal width (`u32 → i32`) | no, `E0301` |
| `usize`/`isize` with a fixed-width type | outside the implicit widening rule; use an explicit conversion policy when crossing the pointer-width boundary |

| Expression | Type |
|---|---|
| `i16 + i32` | `i32` |
| `i16 + u16` | `i32` (the smallest type holding both) |
| `i32 + f64` | `f64` |
| `i64 + u64` | `E0301` — no lossless common type |

```tn
function wide(x: i64): i64 { return x; }
function main(): void {
    let a: i32 = 1;
    let b: i64 = a;          // ok
    print(wide(a));          // ok: argument site
    let h: i16 = 2;
    print(h + a);            // 3, typed i32
}
```

 The reverse is refused: `let b: i32 = a;` with `a: i64` and `let s: i32 = u;`
with `u: u32` are `E0301 mismatched types`. Overloads and generic parameters still
match **exactly**; promotion is local to an expression.

### Explicit conversion: the cast family

A conversion that can lose information is a named call (`P52` 52B). The name is the
policy.

| Call | Meaning | Result |
|---|---|---|
| `try_cast<T>(x)` | exact, or nothing | `T?` |
| `wrapping_cast<T>(x)` | modulo the width of `T` | `T` |
| `saturating_cast<T>(x)` | clamp to the range of `T` | `T` |
| `round_cast<F>(x)` | integer or float → float, allowing destination rounding | `F` |

`try_cast` from a float is exact when the value is an in-range integer, and `-0.0`
is the value zero. `try_cast` between unrelated classes folds to `none`; between
related classes it is a checked downcast. There is no `as`.

### Floats

Only the exact integer-to-float widenings listed above are implicit. Other
integer-to-float conversions need an explicit policy; float-to-integer conversion
is also explicit. `try_cast<i32>(x)` rejects fractional or out-of-range values
with `none`. `1.5e3` is a float literal with value `1500`.

---

## 2.3 `string`

`string` is an immutable text handle `{ptr, len}` (16 bytes on the 64-bit profile).
The allocator owns its bytes; copying the handle creates no second drop obligation.

| Operation | Spelling | Notes |
|---|---|---|
| Duplicate | `s.clone()` | allocates; `read self` |
| Pass without consuming | `function f(read s: string): void { ... }`, called as `f(s)` | `read` is declared on the parameter |
| Interpolate | `` `${s}` `` | |
| Compare | `==`, `!=`, `<` … | content comparison |
| Concatenate | `Format`/`String` builder in `alloc`/`std` | no `+` operator |

`string` is **`Copyable`** and has **no per-value drop obligation**. The
buffer is allocator-owned and never freed per value, so a by-value use - a binding,
an argument, a `return`, a field store, a container element - **copies the handle**:
the source stays usable and nothing allocates. Two bindings see the same immutable
bytes (`P03` §5.10). An owning handle with a destructor (`UniquePtr`, `String`, a
user type that `implements ops.Drop`) is the kind that moves instead.

There is no `string` indexing operator that yields a character in the current
surface; byte/char access is through the library.

---

<a id="24-optionals--t"></a>

## 2.4 Optionals — `T?`

```
i32?          Optional<i32>
i32??         Optional<Optional<i32>>   (right-nested)
```

Layout is a one-byte presence tag, padded, followed by the payload. `i32?` is 8
bytes; `string?` is 24.

Rules (`P03` §5.9):

- `T` widens to `T?` at exactly seven sites, and only where the expected type is
  known: function/method argument; annotated `let`; `return`; known-typed array
  literal element; struct-field initializer or field assignment; `Ok`/`Err`
  payload; enum-variant payload.
- Widening is one level only and never cascades. `T` never widens to `T??`.
- There is **no implicit unwrap**. `T?` is never accepted where `T` is expected;
  that is `E0301`.
- Neither operand of `??` widens.
- Operators, `if`/`match` branches, and comparisons do not widen.

Unwrapping is explicit: `is` narrowing, `try … else`, or `if let` / `match`.

```tn
let a: i32? = 1;        // widening at an annotated let
let b: i32? = none;     // absent
let c = a ?? 0;         // T? ?? T -> T
let d = a ?? b;         // T? ?? T? -> T?
```

For an optional chain, `none ?? 2 ?? 9` yields `2`.

---

## 2.5 `Result<T, E>`

`Result` is a compiler-provided prelude type. `Ok(v)` and `Err(e)` are the
constructors; they are prelude names, not keywords (a program may not rebind them
at module level: `E0203`).

```tn
function parse(ok: bool): Result<i32, string> {
    if (ok) { return Ok(7); }
    return Err("bad");
}
```

Both payloads are stored inline: `Result<i32, string>` is 24 bytes
(`1 + pad + 4` then `16`). `Result<T,E>` is `Copyable` exactly when both payloads
are. A `Result` value is not automatically a `T`; extraction is `try … else`
([`04`](04-expressions-control.md#410-try--else)), `if (let Ok(v) = r)`, or `match`.

The prelude adds one universal extension method: `Result.map_error<E2>`
(Phase 48 §5.12). It is the only extension active without an import.

---

## 2.6 Tuples

```
()                 unit tuple, zero size
(i32,)             one element — the trailing comma is required
(i32, u8)          8 bytes: 4 + 1 + 3 padding
((i32, i32), bool) nested
```

Tuple layout follows C: each element aligned to its own alignment, the whole
padded to the maximum alignment. Access is by destructuring (`let (a, b) = t;`)
or by constant field index (`t.0`, `t.1`). A nested index must be parenthesized:
`(t.1).0` — `t.1.0` lexes as `t` `.` `1.0`, a float literal, and fails to parse.

Tuples are `Copyable` iff every element is. A tuple can never satisfy a nominal
interface bound: `render((1,2))` against `T: Drawable` is `E2406`.

---

## 2.7 Arrays and slices

Three distinct types share bracket-ish spellings. They are **not**
interchangeable.

| Type | Spelling | Obtained by | Owns? |
|---|---|---|---|
| Fixed array | `[T; N]` | `let a: [i32; 3] = [1,2,3];` | owns inline elements; placement is inferred |
| Owned array | `[T]` | `let v: [i32] = [1,2,3];`, or an unannotated `let v = [1,2,3];` | owns an exact-size dynamic block |
| Slice view | `Slice<T>` | `a[..]`, `a[1..3]`, `v[..]` | no; borrows its source |

An **unannotated** array literal infers an owned array `[T]`, not a fixed array:
`size_of([1,2,3])` is `16`, not `12`.

Layouts: `[T; N]` is `N × sizeof(T)` rounded to align; `[T]` and `Slice<T>` are
both 16 bytes (`{ptr, len}`, align 8).

```tn
function take(read s: Slice<i32>): u64 { return s.len(); }

function main(): void {
    let owned: [i32] = [1, 2, 3];
    print(owned.len());        // 3
    print(take(owned));        // 3

    let fixed: [i32; 3] = [4, 5, 6];
    print(fixed.len());        // 3
    print(take(fixed[..]));    // 3
}
```

Expected behavior: `3|3|3|3`.

Every array form iterates: `for v of fixed`, `for v of owned_or_slice` and
`for v of fixed[..]` all work, and `for write e of fixed` stores back into the array
in place. See [`04-expressions-control.md`](04-expressions-control.md)
§4.5.

### Conversion rules

| From | To | Implicit? |
|---|---|---|
| `[T; N]` | `Slice<T>` | **yes, as a `read` (or unmarked) argument**; a `write`/`move` slice parameter is `E0301`, write `a[..]` there |
| `[T]` | `Slice<T>` | at the Phase 03 §5.9a sites, subject to owner loans and escape rules; not an owning return |
| `[T; N]` | `[T]` | **no** (`E0301`) |
| `[T]` | `[T; N]` | no |

Rejected forms:

```
let sl: Slice<i32> = arr;    // E0301: expected [i32], found [i32; 4]
let owned: [i32] = arr;      // E0301: expected [i32], found [i32; 4]
```

### Repetition and length

- `[value; N]` evaluates `value` **once** and initializes `N` elements. It
  requires `Copyable<T>`. At `N == 0` the operand is still evaluated once.
- `.len()` returns `u64`, not `i32` (`return s.len()` from an `i32` function is
  `E0301`, because `u64 → i32` narrows).
- Indexing is bounds-checked at run time ([tests/arrays/bounds_check_runtime.tn](../tests/arrays/bounds_check_runtime.tn));
  a constant out-of-range fixed-array index is a compile-time error (`E0301`).
- `T` must be `Sized`; there is no `str`-like unsized element.

<a id="v1-caveat-the-owned-array-is-not-yet-split-from-the-view"></a>

### Ownership boundary between arrays and views

The old shared-owner/view model no longer applies: `[T]` and `Slice<T>`
are distinct types under [Phase 54 §2.1](../docs/plans/phase-54-fixed-arrays-const-generics.md#P54.2.1.3).
Their identical two-word representation does not make them interchangeable.

An owned `[T]` is non-`Copyable` and has drop glue. Moving it transfers the
buffer; cleanup destroys initialized elements in reverse index order and releases
the block. In GC mode physical block reclamation is collector-controlled; under
no-GC the owned release is real deallocation. A `Slice<T>` owns nothing, has no
drop glue, and is currently move-only too. The proposed copyable-view model is
not the current language surface.

Converting a named owner to a view establishes a loan. The owner must stay alive
and cannot be moved, replaced or reallocated while the loan is live. A literal
owner passed to a non-retaining read call lives through the enclosing statement
or compound construct; returning or storing a view of that temporary is rejected
with `E5410`. Returning the owner itself is a different operation and is allowed.
Write permission comes from the source access mode, not from the view's layout.

See [owned indexing](../tests/arrays/owned_slice_index.tn),
[empty views](../tests/arrays/empty_owned_slice_view.tn), and
[no-GC named-owner calls](../tests/no_gc/named_owner_view_call.tn).

---

## 2.8 Function types

Two distinct function types, distinguished by calling convention
(`crates/ty/src/kind.rs`):

| Spelling | ABI | Layout | `Copyable` |
|---|---|---|---|
| `function(A, B) -> R` | `Internal` | 16 bytes `{fn, env}` | no |
| `extern(C) function(A) -> R` | `C` | 8 bytes | yes |
| `extern(native) function(A) -> R` | `Native` | 8 bytes | yes |

The internal form is a **closure**: it carries an environment and moves rather
than copies, even when every capture is trivial (v1 blanket rule; `FnSig` does
not record capture types). A named function used as a value coerces to the
internal form with an empty environment.

Parameter access qualifiers may appear in a function type:
`function(write T) -> R`. Through a function value there is no declaration to
consult, so the qualifier is what decides whether an argument is passed as a
place (`P47` increment F.2).

`extern(public) function(A) -> R` is a fourth form: a bare, never-null code pointer
under the Public ABI calling convention, 8 bytes and `Copyable`. It is distinct from
the other three (no implicit conversion either way) and is obtained only by naming
an `extern(public)` function or by `function_at` over an address
([`08-public-abi.md`](08-public-abi.md) §8.7).

There is no variadic function type in the source language, and no generic
function value (a generic function must be instantiated before it becomes a
value).

---

## 2.9 Vectors, matrices, SIMD, masks

```
vec<f32, 3>       mathematical vector, 3 lanes → 16 bytes, align 16
vec3              shorthand for vec<f32, 3>
ivec4             vec<i32, 4>
uvec2             vec<u32, 2>
mat<f32, 2, 2>    mathematical matrix → 16 bytes
mat4              shorthand for mat<f32, 4, 4>
simd<i32, 4>      explicit SIMD, 4 lanes → 16 bytes
mask<4>           4-lane comparison mask → 4 bytes, align 1
```

- A single scalar fills every vector lane. Both `vec3(2.0)` and
  `vec<f32, 3>(2.0)` produce three copies of 2.0.
- Combine scalars and vectors of the same element type in argument order.
  The resulting width must match the constructor. `vec4(position, 1.0)`
  extends a `vec3` to a homogeneous point. Use `0.0` for a direction.
- Both `mat<T, R, C>` and its aliases take `C` vectors of `R` lanes or
  `R*C` scalars in column order. In `mat2(1.0, 2.0, 3.0, 4.0)` the first
  column is `vec2(1.0, 2.0)`. For square matrices a single scalar sets the
  diagonal and all other entries are zero. Both `mat2(1.0)` and
  `mat<f32, 2, 2>(1.0)` produce the identity. Each argument is evaluated once.
  `m[c]` and `m.col(c)` return a column of `R` lanes, `m.row(r)` a row of `C`.
  The methods return values. Use `m[c]` or `m[c][r]` to write. Column and
  row indices are checked against their own dimensions. `@repr(row_major)`
  changes field storage while keeping this indexing order.

```tn
let write m = mat<f32, 2, 3>(vec2(1.0, 2.0), vec2(3.0, 4.0), vec2(5.0, 6.0));
m[2][1] = 7.0;
let row = m.row(1);     // (2, 4, 7)
let column = m.col(2);  // (5, 7)
```

- Use `v * w` for component-wise multiplication and `m * v` or `m * n` for
  matrix products. Matrices are built from columns. Compound assignments
  use the same operators, including `m *= n` and `v /= 2.0`.
- Mutable vectors accept component, lane and swizzle assignments. Indices
  are evaluated once and checked. A swizzle reads its entire source before
  updating the destination. Repeated destination lanes (`v.xx` or `v.xr`)
  are invalid even when the name uses two different alphabets.
- `length` and `normalize` scale floating-point vectors before squaring.
  Use `normalize_or_zero` to get a zero vector for zero length, NaN or infinity.
  `length_squared` still computes `dot(v, v)` and can overflow or underflow.

```tn
let write v = vec3(3.0, 4.0, 0.0);
v.xy = v.yx;
v[2] = 1.0;
v *= 2.0;
let direction = normalize_or_zero(v);
```

- `simd<T,N>` is a distinct type from `vec<T,N>` even when the layout matches.
- `mask<N>` is produced by SIMD comparisons and consumed by masked operations.
- Widths above the target's vector width are legal but lower to multiple
  registers.

---

## 2.10 Pointers and pinning

| Type | Meaning | Deref | Arithmetic |
|---|---|---|---|
| `Ptr<T>` | raw pointer, may be null | trusted surface | yes |
| `NonNull<T>` | raw pointer, contract non-null | trusted surface | yes |
| `AlignedPtr<T, N>` | raw pointer with alignment invariant `N` | trusted surface | yes |
| `Pinned<T>` | handle to stable-address storage | through `pin`/`unpin` | no |

All four are 8 bytes. `Pinned<T>` is not immutability and is **not** `Copyable`:
`unpin` consumes it. Creating one requires `pin`; see the
[trusted low-level and pinning rules](../docs/plans/phase-40-trusted-low-level-pinning.md).

`RawColumn<T>` is a typed column with slice ABI (16 bytes). Its full column
surface is deferred behind `S2.2`; see [`10-status.md`](10-status.md).

---

## 2.11 Compile-time types

| Type | Produced by | Use |
|---|---|---|
| `TypeSet<A, B, …>` | `TypeSet` literals / set operations | membership and set algebra at compile time |
| Type identity | `T.typeid()` | v1 result is `i64`; build-local equality and `TypeSet.contains` |
| `TypeMeta` | property queries (`T.Size`, `T.field_count`, …) | compile-time structural facts |

`TypeId` names the concept; it is not an opaque source-level identity type in
v1. The result of `.typeid()` is an `i64`, as shown by
[the identity fixture](../tests/storage/type_set_typeid_is_i64.tn).
Do not persist it across builds. The meta query catalogue is in
[Generics and compile time](06-generics-meta.md#67-typemeta--the-query-surface).

---

## 2.12 `distinct`

```
distinct Meters = f64;
```

A `distinct` type has the **layout and ABI of its base** and a **nominal identity
of its own**. A `Meters` is not an `f64` and does not coerce to one implicitly;
conversion is explicit (`Meters(x)` / `.inner`-style access per the declaration).
A `distinct` is `Copyable` iff its base is (`crates/ty/src/meta.rs`).

`distinct` is a contextual word, not a keyword.

---

## 2.13 User-defined aggregates

| Form | Value semantics | Reference semantics | Layout |
|---|---|---|---|
| `struct` | yes — inline, copied/moved by value | no | fields in declaration order, C-style padding |
| `class` | no — 8-byte handle | yes, identity, GC-managed | handle is 8 bytes; object on the GC heap |
| `enum` | yes | no | tag + largest payload |
| `interface` | no — 16-byte fat pointer `{data, itable}` | dynamic dispatch | 16 bytes |
| `distinct` | as base | no | base |

A class handle **is** `Copyable`: assignment and parameter passing copy the handle,
the object is shared and the collector owns it (the class reference model). An **interface**
value is **not** `Copyable` - it is a fat pointer the caller owns, so a by-value use
moves it (`E0801`). A class value requires
managed storage (`Heap + Traced`), which the compiler selects implicitly and
reports as `P1900` — a performance note, not an error. For example:

```
let u = User("dan");   // P1900: `u` requires managed storage; selected storage: Heap + Traced
```

There is no `struct` inheritance; `extends` is for classes, and interfaces use
`implements`/`extends`.

---

## 2.14 `unknown`

`unknown` is the "safe dynamic type": a value whose concrete type is a runtime
fact. It is implemented on the LLVM backend (Phase 52 rev 4):

```tn
struct User {
    id: i32,
}

function show(value: unknown): void {
    if (value is User) {
        println(value.id);          // the true branch reads the payload as User
    }
}

function main(): void {
    let u: unknown = User { id: 7 }; // implicit T -> unknown at the annotation
    show(u);                          // 7
    let n: unknown = 42;
    show(n);                          // the box holds an i32, not a User: nothing prints
}
```

The rules, in one place:

- A value of `unknown` is a **box** `{ info, payload }` of two pointers. The
  payload is a heap copy of a self-contained `Copy` value (a primitive, a
  struct/enum/tuple/array of those, a `string`, a raw pointer or an `extern`
  function pointer); the box records that value's runtime descriptor.
- The conversion `T -> unknown` is implicit where the expected type is
  `unknown`: an annotated `let`, an argument, a `return`, an array- or
  tuple-literal element, a field initializer and a constructor payload. An
  unannotated `let v = e` does **not** convert. A payload outside the self-contained copy set -
  a value with a destructor, a `Slice` view, a class or interface handle, a closure,
  another `unknown` - is **E5409**.
- `unknown` is not `Copy`: it owns its box. A `move` parameter consumes it, an
  unmarked or `read` parameter borrows it, and the box is freed at the end of its scope
  (payload, then box).
- `value is T` compares the box's descriptor with `T`'s; in the true branch the
  value has type `T` and the payload is read. Narrowing applies to a **local**
  (move a projection into one first: `let p = w.field;`).
- `try_cast<T>(u)` is the checked way back: `T?`, `some` exactly when the box
  holds a `T` (and `T` must be a self-contained `Copy` value, otherwise
  **E5409**).
- `print` of an `unknown` is **E0313**: the textual form depends on the runtime
  type, and formatting is static.
- The C backend is frozen and does not implement the box: a program holding an
  `unknown` builds and runs with the default (LLVM) backend and fails with
  `--backend c` (**E0704**). A freestanding target is **E5005**.

The runtime box is specified by [Phase 52](../docs/plans/phase-52-construction-casts-runtime-type-operations.md);
the [design record](../docs/design/unknown-runtime-representation-proposal.md) explains the payload restrictions.

---

## 2.15 Generic parameters, const parameters, type packs

| Form | Declaration | Use |
|---|---|---|
| Type parameter | `function f<T>(x: T)` | `T` in the signature and body |
| Bounded parameter | `function f<T: Drawable>(x: T)` | bound checked at instantiation (`E2406`) |
| Const parameter | `function f<const N: usize>()` | array lengths, const arguments and structural predicates; not an ordinary runtime local |
| Type pack | `struct Query<...Ts> {}` | `Ts` expands positionally |
| Qualified bound | `T: A + B` | conjunction |

Const arguments must be `usize`; another integer type is `E5402`. A const
parameter can drive `when` selection (`when (N == 3)`) and array lengths
(`[T; N]`).

A const parameter named by an array length in a parameter type is inferred from the
argument (`f(a)` with `f<const N>([i32; N])`, 2026-11-10). One no argument type names is
`E5406`; write it explicitly (`f<3>()`). Details and the meta surface:
[`06-generics-meta.md`](06-generics-meta.md).

---

## 2.16 Type predicates and layout queries

A type's structural properties are queryable at compile time. Both spellings
work: `T.Property` in a predicate/`when` context, and `T.Property` in expression
position where a type receiver is expected.

| Predicate | Meaning |
|---|---|
| `Copyable` | duplication leaves both values usable with no duplicate drop obligation; handles may share backing state |
| `Movable` | the value may be relocated |
| `TriviallyRelocatable` | relocation is a byte copy |
| `FixedAddress` | the address is stable for the whole lifetime |
| `FixedAfterPin` | the address is stable after `pin` |
| `NeedsDrop` | the value has drop glue |
| `ThreadTransferable` | the value may cross a thread boundary |
| `ThreadShareable` | the value may be shared across threads |
| `Size` | byte size, as a const |
| `Align` | byte alignment, as a const |

And the built-in functions `size_of<T>()`, `align_of<T>()`, `size_of(v)`,
`T.size_of()`.

Known limits:

- An array type cannot be an explicit type argument:
  `size_of<[i32; 4]>()` is `E0205` +
  `E0301`. Use a binding: `let a: [i32;4] = …; size_of(a)`.
- `Size`/`Align` as a generic argument is spelled `T.Size` / `T.Align`, and a type
  argument whose last path segment is literally `Size`/`Align` is reserved for
  that meaning (`crates/parser/src/pat_ty.rs`).

---

## 2.17 What does **not** exist

Recorded here so it is not guessed at:

| Absent | Nearest available |
|---|---|
| `as` casts | the cast family (§2.2) / `Ptr.cast<U>()` |
| implicit numeric *narrowing* | `try_cast` / `wrapping_cast` / `saturating_cast` (exact widening is implicit, §2.2) |
| `char` ↔ integer conversion | `std.text.scalar` / `std.text.from_scalar` (library, Phase 59) |
| `i128`/`u128` | none |
| `f16`/`bf16` | none |
| reference types `&T`/`&mut T` | `read`/`write` access qualifiers and `Slice`/`Ptr` |
| `Box<T>`, `Rc<T>`, `Arc<T>` as language types | library types in `alloc` |
| trait objects with associated types | interfaces without associated types |
| `Array<T,N>` without an import | `[T; N]`, or `import alloc.array.Array;` (§2.1) |
| `?` postfix propagation | `try … else` |
| unrestricted array/view interchange | `[T]` converts subject to loans; fixed arrays coerce at read arguments and use an explicit range view elsewhere |
| `null` / `nil` | `none` (optional) or `Ptr` null contracts |
| truthiness | `bool` conditions only |
| string `+` | formatting/builder APIs |
