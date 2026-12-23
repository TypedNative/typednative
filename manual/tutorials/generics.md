# Lab — Change an array length at compile time

After [07 — Generics and compile time](../tutorial/07-generics.md) · [Learning path](../tutorial/README.md)

Find the two type arguments to `identity` and the integer argument to `Samples`. Predict which change would require a different initializer.

## [tutorial_generics.tn](../examples/tutorial_generics.tn)

<!-- example: examples/tutorial_generics.tn -->
```tn
function identity<T>(value: T): T {
    return value;
}

struct Samples<const N: usize> {
    values: [i32; N],
}

function main(): void {
    let score = identity<i32>(42);
    let ready = identity<bool>(true);
    let samples = Samples<3>([2, 4, 6]);
    print(`score=${score} ready=${ready}\n`);
    print(`count=${samples.values.len()} first=${samples.values[0]}\n`);
}
```

## Run and check

Save the program as `tutorial_generics.tn`. From its directory, run:

```sh
tn run tutorial_generics.tn
```

Expected standard output:

```text
score=42 ready=true
count=3 first=2
```

## Check your prediction

`identity<i32>` returns the score and `identity<bool>` returns the flag.
The `3` in `Samples<3>` also appears in the field type `[i32; 3]` after
substitution. It sets the required number of elements. The first element
stays at index zero for any positive length.

## Try it yourself

Change the sample value to `Samples<4>([2, 4, 6, 8])` in your own copy. Predict
`count=4 first=2`. Then change the integer call to `identity<i64>(42)`; the
printed score stays 42, but its static type is now `i64`.

For a separate compiler experiment, keep `Samples<4>` but supply only three
array elements. Check that the compiler rejects the mismatch, then restore the
fourth element. This demonstrates that a constant parameter participates in
type checking rather than silently filling missing data.

## Continue

Next lesson · [08 — Modules and packages](../tutorial/08-modules.md)

See [Generics and metaprogramming](../06-generics-meta.md) and
[Types](../02-types.md).

Sources include [Monomorphized generics](../../docs/plans/phase-22-generics-monomorphized.md)
and [The existing generic examples](../examples/generics.tn).
