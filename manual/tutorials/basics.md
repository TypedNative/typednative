# Lab — Trace a running total

After [03 — Control flow](../tutorial/03-control.md) · [Learning path](../tutorial/README.md)

Before running the loop, write down the argument and return value for each call to `twice`. Which branch will run?

## [tutorial_basics.tn](../examples/tutorial_basics.tn)

<!-- example: examples/tutorial_basics.tn -->
```tn
function twice(value: i32): i32 {
    return value * 2;
}

function main(): void {
    let total: i32 = 0;
    for number of 1..=3 {
        total = total + twice(number);
    }
    print(`total=${total}\n`);
    if (total == 12) {
        print("Ready for the next tutorial.\n");
    } else {
        print("Check the calculation.\n");
    }
}
```

## Run and check

Save the program as `tutorial_basics.tn`. From its directory, run:

```sh
tn run tutorial_basics.tn
```

Expected standard output:

```text
total=12
Ready for the next tutorial.
```

If the compiler reports an error, first check the spelling of `function`, the
colons in type annotations, and the semicolons. Read the source location in the
diagnostic before changing the calculation.

## Check your prediction

The inclusive range visits 1, 2 and 3. The calls return 2, 4 and 6,
so the running total goes from 0 to 2, 6 and finally 12. Only the last
value reaches the comparison. If you get 6 instead, check the range endpoint.

## Try it yourself

Change the range to `1..=4`. Work out the new total on paper before running it:
`2 + 4 + 6 + 8` is 20. Update the comparison to 20 so that the success message
still appears. Then try `1..4` and explain why the total returns to 12.
Make these experiments in your own copy; the checked fixture keeps the output
shown above.

## Continue

Practice another loop with [two kinds of arrays](types-and-collections.md).

Next lesson · [04 — Patterns and error flow](../tutorial/04-patterns.md)

See [Syntax](../01-syntax.md) and
[Expressions and control flow](../04-expressions-control.md).

Sources include [Parser specification](../../docs/plans/phase-01-lexer-parser-ast.md)
and [Type-system specification](../../docs/plans/phase-03-type-system.md).
