# 13 — Vectors, layouts and boundaries

**Goal:** see the low-level surface a systems program needs: vector values, layout
queries, nominal types, the `trusted` boundary, and the path from `extern(C)` to a
Public ABI shared library.

## The program

[`examples/lowlevel.tn`](examples/lowlevel.tn):

```tn
// Lesson 13 — vectors, layouts and the trusted boundary.
@repr(C)
struct Pair { a: i32, b: i32 }

@repr(C)
@align(16)
struct Aligned { value: i32 }

distinct Meters = i32;

trusted function read_through(read value: i32): i32 {
    let p = Ptr<i32>.from_address(address_of(value));
    return p.raw_read();
}

function main(): void {
    // Vectors: construction, component-wise arithmetic, swizzles, indexing.
    let a = vec3(1.0, 2.0, 3.0);
    let b = vec3(4.0, 5.0, 6.0);
    let c = a + b;
    println(c.x);                          // 5
    println(c.zyx.y);                      // 7
    println(c[2]);                         // 9
    let d = a * 2.0;                       // scalar broadcasting
    println(d.z);                          // 6

    // Layout queries and the C representation.
    println(Pair.Size);                    // 8
    println(size_of<Pair>());              // 8
    println(Aligned.Align);                // 16
    println(Aligned.Size);                 // 16

    // A distinct type is nominal: its value is not an i32.
    let m = Meters.distinct(3);
    println(m.underlying());               // 3

    // `trusted` is the explicit unsafe boundary; the rest of the program is safe.
    let value = 41;
    println(read_through(value) + 1);      // 42
}
```

Output:

```text
5
7
9
6
8
8
16
16
3
42
```

## How it works

### Vectors and matrices

`vec3(1.0, 2.0, 3.0)` is a three-lane `f32` vector (`vec<f32, 3>`, 16 bytes with
16-byte alignment). The surface is deliberately small:

- component-wise `+`/`-` between equal shapes and scalar broadcasting (`a * 2.0`);
- components by name (`c.x`, `c.y`, `c.z`, `c.w`) and by index (`c[2]`);
- swizzles (`c.zyx`) and splats (`vec4(2.0)`);
- `ivec3`/`uvec2` for integer lanes, `mat4`/`mat2` for matrices, `simd<T, N>` for
  explicit SIMD, `mask<N>` for comparisons.

Above the target's vector width a value lowers to several registers; the type stays
the same.

### Layout

`Pair.Size` and `size_of<Pair>()` are the layout in bytes. `@repr(C)` gives the
struct the C field layout, which is what an FFI boundary needs. `@align(16)` raises
the type's minimum alignment, and the size is padded to it (`Aligned.Align` and
`Aligned.Size` are both 16). The query surface also has `Align`, `Copyable`,
`NeedsDrop`, `TriviallyRelocatable`, `PointerFree`
and the `typeinfo()` descriptor; the full catalogue is in [06](../06-generics-meta.md).

### `distinct` and the nominal type rule

`distinct Meters = i32` is a new type with the representation of `i32`. You build it
with `Meters.distinct(v)` and read it with `underlying()`. Arithmetic on a distinct
type is not defined (use `underlying()` and rebuild); comparisons only work between
values of the same distinct type. This is how a units-of-measure API stops
`Meters + Seconds` from compiling.

### `trusted`, `Ptr` and `address_of`

Safe code cannot reach an address. `trusted function` is the explicit boundary: its
body may use `address_of`, `Ptr<T>` and `raw_read`/`raw_write`. The example reads a
value through its address; in real code the same pattern is used for an FFI buffer
or a hardware register. Keep the trusted region small and give it a safe signature.

`Ptr<T>` is a non-null-checked pointer; `NonNull<T>` is the non-null form; both
compare by address. `pin`/`raw_copy`/`raw_write` are the rest of the family
([02 §2.10](../02-types.md)).

### C interop and the Public ABI

The repository has two verified examples that this lesson builds on:

- [`manual/examples/calc_lib.tn`](../examples/calc_lib.tn) declares
  `extern(public) function` members with `@abi("family", major = N)`;
- [`manual/examples/calc_host.tn`](../examples/calc_host.tn) loads them by type.

```powershell
cd manual\examples
tn build --shared calc_lib.tn -o calc_lib.dll   # the library
tn run calc_host.tn                              # the host, which binds members by type
tn abi dump calc_lib.dll                         # inspect the manifest
```

The pieces:

| Piece | Role |
|---|---|
| `extern(C) function f(…)` | a C-callable declaration; `import c "header.h"` brings a header's declarations |
| `@repr(C)` | the C layout for a record crossing the boundary |
| `extern(public) function f(…)` | a member of the library's Public ABI (exported thunk) |
| `@abi("pkg.seg", major = N)` | the ABI family and major version |
| `tn build --shared` | produce the shared library |
| `tn abi dump` / `tn abi diff` | write and compare the `.tnabi` manifest |
| `std.dynlib` | load a library and bind members by their typed signature |

Boundary types are scalar, `bool`, `@repr(public)` records and enums, optionals,
`Result` and slices; interfaces and ownership across the boundary are covered in
[08 — Public ABI](../08-public-abi.md). A public signature that uses an unsupported
type is `E5307`/`E5308` at check time.

### The escape hatches and their costs

- Use `--trusted-report` to inspect `trusted` usage, `--trusted-budget N` to
  limit it and `--deny-trusted` to reject it. These compiler checks do not
  assess whether a trusted implementation is secure.
- `--no-gc` removes the collector (and rejects collector-backed constructs with
  `E2004`/`E2005`); `--strict-memory` forbids the implicit GC fallback.
- `--emit-llvm` and `--emit-mir` show what the safe source became; they are the
  debugging tools for a boundary bug.

## Try it

1. Use `vec2` to represent a 2-D velocity and add a `length` helper with
   `sqrt(x*x + y*y)`.
2. Change `Pair`'s field order and check that `@repr(C)` keeps the declared order.
3. Remove `trusted` from `read_through` and read the diagnostic.
4. Build `calc_lib.tn` and `calc_host.tn`, then change a member's signature and run
   `tn abi diff` against the old manifest.
5. Add a `@repr(public)` record to a public function and inspect
   `tn build --emit-abi`.

## What to remember

- Vectors are first-class values with components, swizzles and lanes.
- `@repr(C)` + `@align` are the layout controls; the type queries report them.
- `distinct` is nominal; only `underlying()` crosses back.
- `trusted` is the narrow unsafe boundary; keep it auditable.
- `extern(public)` + `@abi` + `--shared` is the Public ABI; `tn abi` inspects it.

[Learning path](README.md) · [Previous lesson](12-os.md)

**Practice** · [Update a position by component](../tutorials/native-values.md)

Continue with the [FFI reference](../11-ffi.md) or explore [compiler optimizations](../12-optimizations.md).

**Reference:** [02 — Types](../02-types.md), [08 — Public ABI](../08-public-abi.md), Phase 49.
