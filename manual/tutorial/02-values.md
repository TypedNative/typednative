# 02 — Values and types

**Goal:** know the value kinds you will actually use, when a conversion is implicit,
and how to ask for a narrowing explicitly.

## The program

[`examples/values.tn`](examples/values.tn):

```tn
// Lesson 2 — values and types.
import alloc.array.Array;

function main(): void {
    let small: i16 = 7;
    let big: i32 = 35;
    println(small + big);                 // 42: the common lossless type
    let wide: i64 = big;                  // an exact widening is implicit
    println(wide);                        // 35

    // Narrowing is explicit: pick the policy.
    println(try_cast<u8>(300) ?? 0);      // 0: 300 does not fit
    println(wrapping_cast<u8>(300));      // 44
    println(saturating_cast<u8>(300));    // 255

    let fixed: [i32; 3] = [1, 2, 3];
    let total = 0;
    for v of fixed { total = total + v; }
    println(total);                       // 6

    let pair = (10, "ten");
    println(pair.0);                      // 10

    let missing: i32? = none;
    println(missing ?? 9);                // 9
    println(1.5 + 2.5 == 4.0);            // true
    println(!false && true);              // true
}
```

Output:

```text
42
35
0
44
255
6
10
9
true
true
```

## How it works

### Integers and floats

The scalar families are `i8`/`i16`/`i32`/`i64`/`isize`,
`u8`/`u16`/`u32`/`u64`/`usize`, `f32`/`f64`, `bool` and `char`. `usize`/`isize` are
their own kinds laid out at the target pointer width.

- **Exact widening is implicit.** `i16 + i32` is an `i32`; an `i32` initializes an
  `i64`. The compiler widens only when the result holds every value of the source.
- **Narrowing and sign changes are explicit.** Pick the policy at the call site:

| Cast | On an out-of-range value |
|---|---|
| `try_cast<T>(v)` | returns `T?`: `none` when `v` does not fit |
| `wrapping_cast<T>(v)` | takes the low bits (modulo 2^N) |
| `saturating_cast<T>(v)` | clamps to the target's minimum/maximum |
| `round_cast<T>(v)` | numeric conversion with one documented rounding mode |

`try_cast` is also how you convert between same-width signed and unsigned
representations safely.

### Arrays, slices and tuples

```tn
let fixed: [i32; 3] = [1, 2, 3];   // a fixed array: length is part of the type
let owned: [i32] = [4, 5, 6];      // an owned, growable array
let view: Slice<i32> = fixed[..];  // a borrowed view of either
let pair = (10, "ten");            // a tuple; members are .0, .1, …
```

`Array<T>` (from `alloc.array`) is the growable collection with methods
(`push`, `pop`, `slice`, `iter`); `Slice<T>` is the borrowed view that functions
accept. With `import alloc.array.Array;`, `Array<T, N>` is an alias of `[T; N]`
(the fixed array).

### Optionals and results

- `T?` is an optional: either `some(value)` or `none`.
- `Result<T, E>` is either `Ok(value)` or `Err(error)`.

`??` supplies a fallback for an optional; `try … else` and `match` (lesson 4) handle
results. `println(missing ?? 9)` is the shortest safe read.

### `bool`, floats and comparisons

`true`/`false` are `bool`; `!`, `&&` and `||` short-circuit. Float equality is IEEE
(`1.5 + 2.5 == 4.0` is true). Floating-point printing drops a trailing `.0`, which
is why the lesson prints comparisons rather than formatted floats.

## Try it

1. Change `small` to `i64` and see that the sum is still lossless.
2. Replace `try_cast<u8>(300) ?? 0` with `try_cast<u8>(255) ?? 0`.
3. Make a tuple `(1, 2.5, true)` and print each member.
4. Build a fixed array, pass `fixed[..]` to a function taking `read Slice<i32>`, and
   sum it there.
5. Try `let narrow: u8 = 300;` and read `E0314` (a literal out of range).

## What to remember

- Widening is implicit and exact; narrowing is an explicit choice.
- `[T; N]` is fixed, `[T]` is owned, `Slice<T>` is borrowed.
- `T?` is absence; `Result<T, E>` is success or a written error.
- `??` is the short optional fallback.

**Next:** [03 — Control flow](03-control.md).
**Reference:** [02 — Types](../02-types.md).
