# 03 — Control flow

**Goal:** write the loops and branches you will use daily, including the two forms
that replace most manual unwrapping: `if let` and `try … else`.

## The program

[`examples/control.tn`](examples/control.tn):

```tn
// Lesson 3 — control flow.
function classify(read n: i32): string {
    if (n < 0) { return "negative"; }
    if (n == 0) { return "zero"; }
    return "positive";
}

function main(): void {
    // while
    let i = 0;
    while (i < 3) {
        print(i);
        i = i + 1;
    }
    println("");                          // 012

    // for over a range: `..` excludes the end, `..=` includes it
    for n of 1..=3 { print(n); }          // 123
    println("");

    // for over a fixed array
    let xs: [i32; 4] = [1, 2, 3, 4];
    let total = 0;
    for v of xs { total = total + v; }
    println(total);                       // 10

    // `for write` stores back into the collection
    for write v of xs { v = v * 2; }
    println(xs[3]);                       // 8

    // if / else if / else
    let n = 7;
    if (n < 0) {
        println("negative");
    } else if (n == 0) {
        println("zero");
    } else {
        println(classify(n));             // positive
    }

    // while let: the loop ends when the optional is none
    let maybe: i32? = 5;
    if (let v = maybe) { println(v); }    // 5

    // `??` gives a fallback for an optional
    let nothing: i32? = none;
    println(nothing ?? -1);               // -1

    // try ... else: recover from a Result
    let bad: Result<i32, string> = Err("nope");
    let fallback = try bad else (let e) {
        println(e);
        -1
    };
    println(fallback);                    // -1
}
```

Output:

```text
012
123
10
8
positive
5
-1
nope
-1
```

## How it works

### Conditions always have parentheses

`if (cond)`, `while (cond)` and `match (value)` require the parentheses. This is a
deliberate grammar rule, not a style: without them the parser reports `E0014`.

### Ranges and `for`

```tn
for i of 0..3   { … }   // 0, 1, 2     (end excluded)
for i of 0..=3  { … }   // 0, 1, 2, 3  (end included)
for v of array  { … }   // elements, by value
for write v of array { v = v * 2; }     // elements, with a write view: stores back
```

`for x of collection` also accepts an iterator (lesson 10). A `for` variable is a
fresh binding per iteration, except in the `write` form, which is a view of the
element and updates it.

### `while`, `break`, `continue`

`while (cond) { … }` is the general loop. `break` leaves the innermost loop and
`continue` starts the next iteration. `for` also honors both.

### `if let` and `while let`

`if (let v = optional) { … }` runs the body only when the optional is present, and
`v` is the payload inside the body. `while (let v = optional) { … }` repeats until
the optional is `none`. This is the readable way to unwrap an optional without a
`match`.

### Recovering with `??` and `try … else`

- `optional ?? fallback` evaluates to the payload or the fallback.
- `try result else (let e) { … }` evaluates to the `Ok` payload; on `Err`, it runs
  the else block, which can use `e` and must produce the same type (or diverge with
  `return`/`break`). `try result else <expression>` is the short form when the error
  value is not needed.

The else block above prints the error and yields `-1`, so `fallback` is an `i32`.

## Try it

1. Change the `while` limit to 5 and the range to `2..5`.
2. Sum the array with `for write` by doubling each element in place.
3. Make `maybe` `none` and check that the `if let` body is skipped.
4. Rewrite the `try … else` fallback with the short form `else -1`.
5. Use `while (let v = it.next()) { … }` with an `Array` iterator (lesson 10).

## What to remember

- Parentheses around conditions are mandatory.
- `..` excludes the end; `..=` includes it.
- `for write` is the in-place loop; plain `for` is a read loop.
- `if let`/`while let` unwrap an optional; `??` is the expression fallback.
- `try … else` is the result-propagating form.

[Learning path](README.md) · [Previous lesson](02-values.md)

**Practice** · [Trace a running total](../tutorials/basics.md) · [Sum two kinds of arrays](../tutorials/types-and-collections.md)

**Next:** [04 — Patterns and error flow](04-patterns.md).
**Reference:** [04 — Expressions and control flow](../04-expressions-control.md).
