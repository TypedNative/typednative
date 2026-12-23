# 09 — Errors and diagnostics

**Goal:** make failure part of the type with `Result` and `Option`, recover or
propagate deliberately, and read the compiler's diagnostics instead of guessing.

## The program

[`examples/errors.tn`](examples/errors.tn):

```tn
// Lesson 9 — errors and diagnostics.
enum TemperatureError { TooCold(i32), TooHot(i32) }

function check(read c: i32): Result<i32, TemperatureError> {
    if (c < -50) { return Err(TemperatureError.TooCold(c)); }
    if (c > 60) { return Err(TemperatureError.TooHot(c)); }
    return Ok(c);
}

function main(): void {
    let samples: [i32; 3] = [-100, 20, 100];
    for c of samples {
        match (check(c)) {
            Ok(v) => { println(`ok ${v}`); },
            Err(e) => {
                // A nested qualified pattern is matched in an inner `match`.
                match (e) {
                    .TooCold(t) => { println(`too cold: ${t}`); },
                    .TooHot(t) => { println(`too hot: ${t}`); },
                }
            },
        }
    }

    // An optional is for absence; `??` supplies a fallback.
    let missing: i32? = none;
    println(missing ?? -1);                 // -1

    // `try ... else` is the error-propagating form; here it recovers.
    println(try check(20) else -1);         // 20
}
```

Output:

```text
too cold: -100
ok 20
too hot: 100
-1
20
```

## How it works

### Two containers, two meanings

- `T?` says **absence**. `none` is not an error value; it is the absence of a value.
- `Result<T, E>` says **success or failure**, with a domain error `E` you choose.

`check` returns `Result<i32, TemperatureError>`: every failure is a variant of the
enum, so the caller cannot ignore it by accident and the compiler checks that the
error is handled.

### Recover, propagate or discard

```tn
println(try check(20) else -1);      // recover: the else yields the value
let c = try check(20) else (let e) { // use the error, diverge or produce a value
    println(`failed: ${e}`);
    return;
};
```

- `??` is the optional's fallback.
- `try … else` is the result's fallback; it evaluates to the `Ok` payload.
- `match` is the explicit two-arm form and the only way to inspect a payload error
  enum (a nested `Err(Enum.Variant(x))` pattern does not parse; match the error in an
  inner `match`, as above).
- `let _ = result;` is the explicit discard. A `Result` used as a statement is the
  warning **W0302**; `@must_handle` declarations make discarding an error.

### Make the error a type

An error enum can carry data (`TooCold(i32)`). Prefer it to a bare `string`: the
variants are exhaustively checked and can be matched without parsing.

### Reading diagnostics

Every diagnostic has one shape:

```text
file.tn:line:col: error[E0301]: mismatched types: expected `i32`, found `string`
   |
 N |     let n: i32 = "seven";
   |                   ^^^^^^^ expected `i32`
   note[N0000]: …
```

- The code identifies the rule; `tn explain E0301` prints the referenced
  explanation, and `tn explain --list` lists every written code.
- `tn check FILE` stops before code generation and is the fastest loop while
  editing.
- `tn fmt FILE --write` removes formatting issues from the diff.
- `--json` renders the same diagnostics for tooling.

Common codes in this area:

| Code | Situation |
|---|---|
| `E0301` | a type mismatch (including a missing conversion) |
| `E0801` | use of a value after it was moved (lesson 6) |
| `E1101`/`E1102` | a read/write conflicts with a live access |
| `E2406` | a generic argument does not satisfy its bound |
| `E4305` | a module-private name imported from elsewhere |
| `W0302` | a `Result` expression used as a statement and discarded |

The full table is in [10 — Status](../10-status.md) and in `tn explain --list`.

### A diagnostic you can try

Create `bad.tn`:

```tn
function main(): void {
    let n: i32 = "seven";
    print(n);
}
```

`tn check bad.tn` reports `E0301` at the string literal; `tn explain E0301` explains
the rule. Fixing it is the exercise.

## Try it

1. Add a `Freezing` variant and handle it in `check` and `main`.
2. Change `try check(20) else -1` to `else (let e) { -1 }`; the error is unused, so
   use `println(e)` or `let _ = e;`.
3. Write the `bad.tn` snippet and run `tn check`, then `tn explain E0301`.
4. Replace the error enum with `string` and observe that the inner match becomes a
   plain print.
5. Add `@deprecated` to a helper and call it; read `W3202` and `tn explain W3202`.

## What to remember

- `T?` is absence; `Result<T, E>` is success or a typed error.
- `??` recovers an optional; `try … else` recovers a result; `match` inspects it.
- A payload error enum is matched in an inner `match`.
- Read the code, ask `tn explain`, and keep `tn check` in the loop.
- A discarded `Result` warns; `let _ =` is the explicit discard.

[Learning path](README.md) · [Previous lesson](08-modules.md)

**Next:** [10 — The standard library](10-stdlib.md).
**Reference:** [04 — Expressions and control flow](../04-expressions-control.md), [10 — Status](../10-status.md).
