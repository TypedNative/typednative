# Lab — Sum two kinds of arrays

After [03 — Control flow](../tutorial/03-control.md) · [Learning path](../tutorial/README.md)

Can one function read both arrays without taking ownership? Predict which optional uses its fallback.

## [tutorial_types_and_collections.tn](../examples/tutorial_types_and_collections.tn)

<!-- example: examples/tutorial_types_and_collections.tn -->
```tn
function sum(read values: Slice<i32>): i32 {
    let total: i32 = 0;
    for value of values {
        total = total + value;
    }
    return total;
}

function main(): void {
    let fixed: [i32; 3] = [2, 4, 6];
    let owned: [i32] = [3, 6, 9, 12];
    let missing: i32? = none;
    let present: i32? = 7;
    print(`fixed=${sum(fixed[..])}\n`);
    print(`owned=${sum(owned[..])}\n`);
    print(`first=${fixed[0]} length=${fixed.len()}\n`);
    print(`fallback=${missing ?? 10} present=${present ?? 10}\n`);
}
```

## Run and check

Save the program as `tutorial_types_and_collections.tn`. From its directory, run:

```sh
tn run tutorial_types_and_collections.tn
```

Expected standard output:

```text
fixed=12
owned=30
first=2 length=3
fallback=10 present=7
```

The two sums are independently checkable: `2 + 4 + 6 = 12` and
`3 + 6 + 9 + 12 = 30`.

## Check your prediction

Both calls pass `[..]`, a view of the entire array. The reader sees
three values in one call and four in the other. Read access lets the caller
still inspect `fixed[0]` afterwards. Only `missing` needs the fallback.
Compare the [slice and array types](../02-types.md) if you want to vary the input.

## Try it yourself

In a separate copy, change `fixed` to `[i32; 4]` and add 8 to its initializer.
Predict the sum (20) and length (4). Then change `present` to 0 and confirm that
its fallback result is 0. Explain why adding an element also required changing
the fixed-array type.

## Continue

Next lesson · [04 — Patterns and error flow](../tutorial/04-patterns.md)

See [Types](../02-types.md) and [Ownership and memory](../05-ownership-memory.md).

Sources include [Type-system specification](../../docs/plans/phase-03-type-system.md)
and [Read/write specification](../../docs/plans/phase-11-read-write.md).
