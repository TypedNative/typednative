# 5. Reuse a definition with generics

You will call one function with two concrete types and build a record whose
array length is a compile-time argument. Generics let a definition name the
parts that vary, while each use still has concrete types. The examples use the
function and struct syntax from the earlier tutorials.

## The complete program

The fixture is [tutorial_generics.tn](../examples/tutorial_generics.tn).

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

## Use a type parameter

`identity<T>` declares a generic function. `T` is a placeholder for a type
inside that definition, including the parameter's type and return type. The
body returns its input without changing it.

In `identity<i32>(42)`, the angle brackets supply the type argument `i32`.
The parentheses supply the runtime value 42. These are different jobs:
`<i32>` selects a type, while `(42)` passes a value. The result is an `i32`,
so `score` has a concrete integer type even though the function was written
using a parameter.

`identity<bool>(true)` uses the same definition with `bool`. The result is a
Boolean value and prints as `true`. The compiler checks each concrete use;
using generics does not turn these into dynamically typed variables. Here the
explicit type arguments make both instantiations easy to see.

Both demonstrated input types are copyable. The unmarked `value` parameter
defaults to `read` access; returning these scalar values copies them. This is
not a promise that this exact function signature can duplicate an arbitrary
resource-owning type. Generic code still obeys the ownership and access rules
from [the ownership tutorial](ownership.md).

## Use a constant parameter

`Samples<const N: usize>` takes a compile-time number instead of a type.
`usize` is the unsigned integer type used for sizes. In the field declaration,
`[i32; N]` uses that number as the fixed-array length.

`Samples<3>([2, 4, 6])` therefore constructs a record whose field is an
`[i32; 3]`. Just as with the earlier fixed array, its initializer must have the
right length. The 3 is part of the type being selected; it is not a runtime
request to resize an array. `Samples<3>` and `Samples<4>` are different types.

The expression `samples.values` selects the field. Calling `.len()` on it
returns 3, and indexing `[0]` reads the first element, 2. The field access and
indexing rules work the same way inside this concrete generic instance as they
did for a local fixed array.

This lesson needs neither a generic bound nor metaprogramming. When a generic
function must call an operation on its type parameter, read about interface
bounds in the reference before assuming every type offers that operation.

## Run and check

Run these PowerShell commands from the repository root, with the compiler built
as described in the [manual introduction](../index.md). Native builds need the
repository's supported Clang toolchain. The output goes under `target/`.

```powershell
New-Item -ItemType Directory -Force target/manual-author-generics | Out-Null
./target/debug/tn.exe run manual/examples/tutorial_generics.tn -o target/manual-author-generics/tutorial_generics.exe
```

Expected standard output:

```text
score=42 ready=true
count=3 first=2
```

## Try it yourself

Change the sample value to `Samples<4>([2, 4, 6, 8])` in your own copy. Predict
`count=4 first=2`. Then change the integer call to `identity<i64>(42)`; the
printed score stays 42, but its static type is now `i64`.

For a separate compiler experiment, keep `Samples<4>` but supply only three
array elements. Check that the compiler rejects the mismatch, then restore the
fourth element. This demonstrates that a constant parameter participates in
type checking rather than silently filling missing data.

## Continue

Next: [Native values](native-values.md).
Reference: [Generics and metaprogramming](../06-generics-meta.md) and
[Types](../02-types.md).
Sources: [Monomorphized generics](../../docs/plans/phase-22-generics-monomorphized.md)
and [The existing generic examples](../examples/generics.tn).
