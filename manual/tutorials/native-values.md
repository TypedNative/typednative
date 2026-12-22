# 6. Calculate with native vector values

You will update a three-component position and apply a different weight to each
component. This tutorial uses `vec3`, a native mathematical vector type. You
need only the arithmetic and local variables from [the basics](basics.md);
[Generics](generics.md) also helps with reading its longer type spelling.

## The complete program

The fixture is [tutorial_native_values.tn](../examples/tutorial_native_values.tn).

<!-- example: examples/tutorial_native_values.tn -->
```tn
function main(): void {
    let position: vec3 = vec3(1.0, 2.0, 3.0);
    let velocity: vec3 = vec3(2.0, 0.0, -1.0);
    let step: f32 = 2.0;
    let next = position + velocity * step;
    let weights = vec3(2.0, 3.0, 4.0);
    let weighted = next * weights;
    print(`next=${next.x},${next.y},${next.z}\n`);
    print(`weighted=${weighted.x},${weighted.y},${weighted.z}\n`);
    print(`original=${position.x},${position.y},${position.z}\n`);
}
```

## Construct a vector

`vec3` is the shorthand for `vec<f32, 3>`: three components of the 32-bit
floating-point type `f32`. It is a built-in type, so this example needs no
import. `vec3(1.0, 2.0, 3.0)` supplies its three components in order.

Use `.x`, `.y`, and `.z` to read those components. A vector is one typed value;
it is not an owning collection that grows as you add elements. Its number of
components is fixed by its type. A `vec2` and a `vec3` have different shapes,
and cannot be added as though they were the same type.

The explicit `step: f32` annotation keeps the scalar operand in the vector's
element type. The literals in the `vec3` constructor also take their `f32`
type from the constructor. Begin with these explicit choices when mixing
scalar arithmetic and vector values.

## Follow the calculation by component

In `velocity * step`, multiplication by a scalar applies that scalar to every
component. With a step of 2, the velocity `(2, 0, -1)` produces the displacement
`(4, 0, -2)`. Adding the position `(1, 2, 3)` gives `next = (5, 2, 1)`.
Multiplication happens before addition, just as in scalar arithmetic.

The next multiplication has two vectors: `next * weights`. For vectors, `*`
is component-wise multiplication. It produces `(5 * 2, 2 * 3, 1 * 4)`, or
`(10, 6, 4)`. It does not produce a single dot-product number.

These operations produce new values. Neither expression assigns to `position`,
so the final line still prints `(1, 2, 3)`. Native vector values have copy
semantics; using one in an expression does not consume it.

The template strings print individual components, making the result easy to
compare with a calculation on paper. The chosen values are whole numbers that
are exactly representable here. General floating-point calculations can round;
do not infer exact equality for arbitrary decimal fractions from this example.

## Where matrices fit

TypedNative also has native matrices, spelled `mat<T, R, C>` with an element
type, row count, and column count. The reference describes aliases such as
`mat4`. Matrix multiplication has shape rules and differs from the vector
component-wise multiplication used above. Learn those rules in the reference
before substituting a matrix into this program.

This tutorial stays with demonstrated `vec3` construction, component access,
and arithmetic. A mathematical vector type describes the result you want;
it does not promise a particular processor instruction or a measured speedup.

## Run and check

Run these PowerShell commands from the repository root, with the compiler built
as described in the [manual introduction](../index.md). Native builds need the
repository's supported Clang toolchain. The output goes under `target/`.

```powershell
New-Item -ItemType Directory -Force target/manual-author-native-values | Out-Null
./target/debug/tn.exe run manual/examples/tutorial_native_values.tn -o target/manual-author-native-values/tutorial_native_values.exe
```

Expected standard output:

```text
next=5,2,1
weighted=10,6,4
original=1,2,3
```

## Try it yourself

Change `step` to `1.0` in your own copy. Predict `next=3,2,2` and
`weighted=6,6,8`; `original` should remain unchanged. Then change the velocity's
`y` component to `1.0` and work out which printed components change.
Keep both operands of a vector-vector operation the same shape.

## Continue

You have reached the end of this guided track. For your next learning step,
explore [the standard-library reference](../09-stdlib.md), or revisit
[Types and collections](types-and-collections.md) to compare arrays and vectors.
Reference: [Native types in the type reference](../02-types.md).
Sources: [Vectors and matrices specification](../../docs/plans/phase-30-vectors-matrices.md),
[Native vector/matrix design](../../docs/design/native-vector-matrix-simd.md), and
[Runnable vector tests](../../tests/vectors/basic.tn).
