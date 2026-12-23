# 04 — Patterns and error flow

**Goal:** take a value apart with `match`, including enums with payloads, guards, and
the two standard wrappers `T?` and `Result<T, E>`.

## The program

[`examples/patterns.tn`](examples/patterns.tn):

```tn
// Lesson 4 — pattern matching and error flow.
enum Shape { Circle(i32), Rectangle(i32, i32), Point, }

function area(read s: Shape): i32 {
    return match (s) {
        .Circle(r) => { 3 * r * r },
        .Rectangle(w, h) => { w * h },
        .Point => { 0 },
    };
}

function label(read s: Shape): string {
    return match (s) {
        .Circle(0) => { "empty circle" },
        .Circle(r) if r > 10 => { "big circle" },
        .Circle(_) => { "circle" },
        .Rectangle(w, h) if w == h => { "square" },
        .Rectangle(_, _) => { "rectangle" },
        .Point => { "point" },
    };
}

function divide(read a: i32, read b: i32): Result<i32, string> {
    if (b == 0) { return Err("division by zero"); }
    return Ok(a / b);
}

function main(): void {
    println(area(Shape.Circle(2)));          // 12
    println(area(Shape.Rectangle(3, 4)));    // 12
    println(label(Shape.Circle(0)));         // empty circle
    println(label(Shape.Circle(20)));        // big circle
    println(label(Shape.Rectangle(3, 3)));   // square

    // `try ... else` extracts Ok and handles Err.
    let ok = try divide(8, 2) else (let e) {
        println(e);
        return;
    };
    println(ok);                             // 4

    // Matching both arms of a Result.
    match (divide(1, 0)) {
        Ok(v) => { println(v); },
        Err(e) => { println(e); },           // division by zero
    }

    // `is` tests a variant (or a type) without extracting its payload.
    let s = Shape.Rectangle(5, 5);
    println(s is Shape.Rectangle);           // true
    println(s is Shape.Point);               // false
}
```

Output:

```text
12
12
empty circle
big circle
square
4
division by zero
true
false
```

## How it works

### Enum variants

```tn
enum Shape { Circle(i32), Rectangle(i32, i32), Point, }
```

An enum has zero or more payload variants. `Shape.Circle(2)` constructs one; the
payload is stored in the value, not behind a pointer. A fieldless variant is just
`Shape.Point`.

### `match` is an expression

`match (value) { … }` returns the selected arm's value, so `area` returns it
directly. An arm whose body is a block yields the block's trailing expression; an
arm written as a bare expression needs a comma after it:

```tn
match (n) {
    0 => { "zero" },     // a block arm; the comma is optional
    _ => "other",        // an expression arm; the comma is required
}
```

### Patterns

| Pattern | Matches |
|---|---|
| `.Circle(r)` | that variant, binding its payload to `r` |
| `.Rectangle(w, h)` | both payloads |
| `.Circle(0)` | the variant with a literal payload |
| `.Circle(_)` | any payload; `_` discards it |
| `x` | any value, bound to `x` |
| `x if x < 0` | a guard: the arm runs only when the condition holds |
| `some(v)` / `none` | an optional |
| `Ok(v)` / `Err(e)` | a result |

Exhaustiveness is checked: a `match` over an enum must cover every variant (or have
a `_` arm). Guards do not count as coverage, which is why both `label` cases end
with an unguarded arm.

### `T?` and `Result<T, E>`

`divide` returns `Result<i32, string>`. `try divide(8, 2) else …` extracts the `Ok`
payload and handles the `Err`; `match` handles both arms explicitly. `some`/`none`
and `Ok`/`Err` are the built-in constructors, usable in patterns with a leading dot
or by name.

### `is` without extracting

`s is Shape.Rectangle` tests the variant and ignores the payload. It also tests
types (`value is Dog`, lesson 5) and an optional's presence.

### Nested `Result` with a payload enum

A pattern such as `Err(TemperatureError.TooCold(t))` does not parse in v1; match the
outer `Result`, then the error in an inner `match` (lesson 9 shows this).

## Try it

1. Add a `Triangle(a, b, c)` variant and an `area` arm (Heron's formula or a
   placeholder), and a `label` arm.
2. Change `label`'s `Circle(r) if r > 10` guard to `>= 10`.
3. Remove the final `.Circle(_)` arm and read the exhaustiveness diagnostic.
4. Return `Err("negative")` from `divide` for a negative numerator and handle it.
5. Use `if (let v = maybe)` with an optional and print the payload.

## What to remember

- `match` returns a value; a block arm's trailing expression is its value.
- Guards refine an arm but do not make the match exhaustive.
- `Option`/`Result` are matched with `some`/`none` and `Ok`/`Err`.
- `is` tests without binding; use `match` when you need the payload.

[Learning path](README.md) · [Previous lesson](03-control.md)

**Next:** [05 — Declarations and objects](05-objects.md).
**Reference:** [04 — Expressions and control flow](../04-expressions-control.md).
