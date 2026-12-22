# 2. Store and total a collection

You will give numbers explicit types, put them in two kinds of arrays, and pass
both to one summing function. You will also represent a missing number without
using a special sentinel such as -1. Start with [the basics](basics.md) if function
signatures and loops are new to you.

## The complete program

The fixture is [tutorial_types_and_collections.tn](../examples/tutorial_types_and_collections.tn).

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

## Choose the shape of the data

`[i32; 3]` is a fixed array: its element type is `i32` and its length, 3, is
part of its type. The initializer `[2, 4, 6]` supplies exactly three elements.
`[i32]` is an owning dynamic array. Its length is a value known at runtime,
rather than a number in the type. The literal here creates four elements; this
lesson does not need a growing-container API.

An annotation goes after the variable name: `let fixed: [i32; 3] = ...`.
The numbers in the initializer take their type from that annotation. Explicit
types are especially useful at function boundaries and when comparing different
collection forms. A type mismatch is a compiler error; types are not suggestions.

`fixed[0]` accesses the first element because indexing starts at zero.
`fixed.len()` reports 3. Valid indexes for this array are 0, 1, and 2. An index
outside an array's length is an error or a runtime trap, not a way to obtain a
missing value. Keep the exercise below within the bounds of the collection.

## Share one reader

`Slice<i32>` is a view of a sequence of integers. It describes existing storage;
it is not another owning array. The `[..]` expression takes a view of all the
elements, so `fixed[..]` and `owned[..]` both fit `sum`'s parameter.
This explicit spelling makes the view visible at each call.

The parameter's `read` says that `sum` observes the elements without changing or
consuming the caller's array. The function creates its own `total`, adds each
value, and returns that integer. Both arrays can use the same function even
though their types and lengths differ. Keep a view within the lifetime of its
source storage; this example only needs it during the call.

## Represent absence explicitly

`i32?` is an optional integer. It can hold an integer or `none`. `missing` has no
number, while `present` holds 7. The expression `missing ?? 10` chooses 10 only
because the left side is `none`. `present ?? 10` keeps 7. Zero would also be a
present integer, not an instruction to use the fallback. The fallback expression
is only evaluated when it is needed.

## Run and check

Run these PowerShell commands from the repository root, with the compiler built
as described in the [manual introduction](../index.md). Native builds need the
repository's supported Clang toolchain. The output goes under `target/`.

```powershell
New-Item -ItemType Directory -Force target/manual-author-collections | Out-Null
./target/debug/tn.exe run manual/examples/tutorial_types_and_collections.tn -o target/manual-author-collections/tutorial_types_and_collections.exe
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

## Try it yourself

In a separate copy, change `fixed` to `[i32; 4]` and add 8 to its initializer.
Predict the sum (20) and length (4). Then change `present` to 0 and confirm that
its fallback result is 0. Explain why adding an element also required changing
the fixed-array type.

## Continue

Next: [Ownership and access](ownership.md).
Reference: [Types](../02-types.md) and [Ownership and memory](../05-ownership-memory.md).
Sources: [Type-system specification](../../docs/plans/phase-03-type-system.md)
and [Read/write specification](../../docs/plans/phase-11-read-write.md).
