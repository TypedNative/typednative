# Lab — Update a position by component

After [13 — Vectors, layouts and boundaries](../tutorial/13-lowlevel.md) · [Learning path](../tutorial/README.md)

Trace one time step. Does a zero velocity on the y axis mean the weighted result also has a zero there?

## [tutorial_native_values.tn](../examples/tutorial_native_values.tn)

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

## Run and check

Save the program as `tutorial_native_values.tn`. From its directory, run:

```sh
tn run tutorial_native_values.tn
```

Expected standard output:

```text
next=5,2,1
weighted=10,6,4
original=1,2,3
```

## Check your prediction

| Component | Position + velocity × step | After weights |
| --- | --- | --- |
| x | 1 + 2 × 2 = 5 | 5 × 2 = 10 |
| y | 2 + 0 × 2 = 2 | 2 × 3 = 6 |
| z | 3 − 1 × 2 = 1 | 1 × 4 = 4 |

The zero velocity preserves the original y coordinate. Multiplication by
`weights` scales each component separately. Compare the final line with
the input to check whether either operation changed `position`.

## Try it yourself

Change `step` to `1.0` in your own copy. Predict `next=3,2,2` and
`weighted=6,6,8`; `original` should remain unchanged. Then change the velocity's
`y` component to `1.0` and work out which printed components change.
Keep both operands of a vector-vector operation the same shape.

## Continue

Try the [native FFI examples](../11-ffi.md) or [choose another topic](../tutorial/README.md).

See [Native types in the type reference](../02-types.md).

Sources include [Vectors and matrices specification](../../docs/plans/phase-30-vectors-matrices.md),
[Native vector/matrix design](../../docs/design/native-vector-matrix-simd.md), and
[Runnable vector tests](../../tests/vectors/basic.tn).
