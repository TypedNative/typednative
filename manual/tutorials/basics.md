# 1. Write a small program

You will calculate a total, print it, and choose a message based on the result.
By the end, you will have used a TypedNative function, a local variable, a loop,
and an `if` statement. No imports are needed for this program.

## The complete program

Open [tutorial_basics.tn](../examples/tutorial_basics.tn), or copy the following
program into that file in your own checkout. Keep the underscore in the filename;
these examples use filenames that are valid identifiers.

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

## Read it one step at a time

`function` introduces a function. In `twice(value: i32): i32`, `value` is an
input with the signed 32-bit integer type `i32`. The type after the parentheses
is the return type. `return value * 2;` sends a result back to the caller.
You call the function with parentheses, as in `twice(number)`.

`main` is the entry point. Its return type, `void`, means it returns no value.
The braces contain its body. Most statements end with a semicolon; the closing
brace of a loop or conditional does not need one.

`let total: i32 = 0;` creates a local variable with an explicit type and initial
value. An ordinary `let` local can be reassigned: `total = total + ...` updates
it. TypedNative does not require a separate `mut` keyword for this local.

The loop `for number of 1..=3` visits 1, 2, and 3. The `..=` range includes
its upper endpoint; `1..3` would stop before 3. Each iteration calls `twice`,
so the running total becomes 2, then 6, then 12. The loop's `number` binding
is only available inside the loop body.

Backticks create a template string. `${total}` inserts the current value into
the text, and `\n` adds a newline. `print` does not add a newline automatically.
The double-quoted messages are ordinary string literals with the same newline
escape.

Finally, `==` compares two values. The condition `total == 12` produces a `bool`,
which chooses the `if` branch. Use `=` for assignment and `==` for comparison.
A numeric value on its own is not a Boolean condition in TypedNative.

## Run and check

Run these PowerShell commands from the repository root, with the compiler built
as described in the [manual introduction](../index.md). Native builds need the
repository's supported Clang toolchain. The output goes under `target/`.

```powershell
New-Item -ItemType Directory -Force target/manual-author-basics | Out-Null
./target/debug/tn.exe run manual/examples/tutorial_basics.tn -o target/manual-author-basics/tutorial_basics.exe
```

Expected standard output:

```text
total=12
Ready for the next tutorial.
```

If the compiler reports an error, first check the spelling of `function`, the
colons in type annotations, and the semicolons. Read the source location in the
diagnostic before changing the calculation.

## Try it yourself

Change the range to `1..=4`. Work out the new total on paper before running it:
`2 + 4 + 6 + 8` is 20. Update the comparison to 20 so that the success message
still appears. Then try `1..4` and explain why the total returns to 12.
Make these experiments in your own copy; the checked fixture keeps the output
shown above.

## Continue

Next: [Types and collections](types-and-collections.md).
Reference: [Syntax](../01-syntax.md) and
[Expressions and control flow](../04-expressions-control.md).
Sources: [Parser specification](../../docs/plans/phase-01-lexer-parser-ast.md)
and [Type-system specification](../../docs/plans/phase-03-type-system.md).
