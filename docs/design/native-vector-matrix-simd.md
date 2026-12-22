# Native Vector, Matrix, and SIMD Design

## Status

**Recommended direction:** add native mathematical vector and matrix types to the language, while keeping explicit SIMD as a separate low-level data-parallel abstraction.

The language should distinguish:

```text
vec<T, N>      -> mathematical vector
mat<T, R, C>   -> mathematical matrix
simd<T, N>     -> explicit SIMD lanes / data parallelism
mask<N>        -> SIMD comparison mask
```

The compiler may lower both mathematical vectors and explicit SIMD values to native SIMD instructions when profitable, but their semantics remain distinct.

A core rule is:

> SIMD is an implementation strategy for mathematical vectors, while `simd<T, N>` is an explicit programming abstraction.

---

## 1. Design Goals

The subsystem should provide:

- natural mathematical syntax;
- native vector and matrix types;
- compile-time dimension checking;
- efficient SIMD lowering;
- portability across x86, ARM, and future targets;
- explicit low-level SIMD when required;
- auto-vectorization when proven safe;
- integration with `read`, `write`, `move`, Alias Analysis, Storage Analysis, and ABI lowering;
- compiler-chosen alignment by default;
- explicit programmer-controlled alignment when needed;
- no requirement to write SSE/AVX/NEON intrinsics for ordinary math code.

Target-specific instruction sets remain backend concerns.

---

## 2. Core Type Model

### 2.1 Mathematical vectors

Canonical form:

```ts
vec<T, N>
```

Examples:

```ts
vec<f32, 2>
vec<f32, 3>
vec<f32, 4>
vec<i32, 4>
vec<u32, 8>
```

Convenience aliases may exist:

```ts
vec2
vec3
vec4

ivec2
ivec3
ivec4

uvec2
uvec3
uvec4
```

Example:

```ts
let position: vec3 = vec3(10.0, 20.0, 30.0);
```

may be equivalent to:

```ts
let position: vec<f32, 3> = vec(10.0, 20.0, 30.0);
```

The exact surface syntax can be finalized separately.

### 2.2 Matrices

Canonical form:

```ts
mat<T, R, C>
```

Examples:

```ts
mat<f32, 4, 4>
mat<f32, 3, 3>
mat<f64, 4, 4>
```

Convenience aliases:

```text
mat2 = mat<f32, 2, 2>
mat3 = mat<f32, 3, 3>
mat4 = mat<f32, 4, 4>
```

### 2.3 Explicit SIMD

Explicit data-parallel programming uses:

```ts
simd<T, N>
```

Examples:

```ts
simd<f32, 4>
simd<f32, 8>
simd<i32, 8>
simd<u16, 16>
```

A SIMD value represents `N` independent lanes.

```ts
let a: simd<f32, 8>;
let b: simd<f32, 8>;
let c = a + b;
```

means lane-wise addition.

---

## 3. Mathematical Vector != SIMD Vector

This distinction is fundamental.

```ts
vec<f32, 4>
```

means one mathematical vector with four components, usually interpreted as `x`, `y`, `z`, and `w`.

```ts
simd<f32, 4>
```

means four independent scalar lanes processed together.

They may use the same hardware representation, but they expose different semantics.

A mathematical vector naturally supports operations such as:

```ts
dot(a, b)
normalize(a)
a.xyz
cross(a, b)
```

Explicit SIMD naturally supports:

```ts
reduce_add(a)
select(mask, a, b)
all(mask)
any(mask)
```

The compiler may share lowering infrastructure internally.

---

## 4. Supported Scalar Types

Initial vector types should support primitive numeric types:

```text
i8 i16 i32 i64
u8 u16 u32 u64
f32 f64
```

Matrices should initially prioritize:

```text
f32
f64
```

Explicit SIMD may support both integer and floating-point scalar types.

---

## 5. Native Vector Operators

Vector operators are component-wise:

```ts
let a: vec<f32, 4>;
let b: vec<f32, 4>;

let c = a + b;
let d = a - b;
let e = a * b;
let f = a / b;
```

For vectors:

```text
(a * b)[i] = a[i] * b[i]
```

`*` must **not** mean dot product. Dot product remains explicit:

```ts
let d = dot(a, b);
```

This avoids operator ambiguity.

---

## 6. Scalar Broadcasting

Scalar/vector arithmetic should be native.

```ts
let position: vec<f32, 3>;
let scale: f32 = 2.0;

let result = position * scale;
```

Conceptually:

```text
position * splat(scale)
```

Recommended forms:

```text
vec<T,N> + T
vec<T,N> - T
vec<T,N> * T
vec<T,N> / T

T + vec<T,N>
T * vec<T,N>
```

Other asymmetric forms may also be supported if their semantics are obvious.

---

## 7. Matrix Operators

### 7.1 Matrix-vector multiplication

```ts
let m: mat<f32, 4, 4>;
let v: vec<f32, 4>;
let result = m * v;
```

Typing rule:

```text
mat<T,R,C> * vec<T,C> -> vec<T,R>
```

Invalid dimensions are compile-time errors.

### 7.2 Matrix-matrix multiplication

```text
mat<T,A,B> * mat<T,B,C> -> mat<T,A,C>
```

Example:

```ts
let transform = projection * view * world;
```

### 7.3 Matrix-scalar operations

At minimum:

```text
mat * scalar
mat / scalar
```

should be supported. Component-wise `+` and `-` with scalars may also be allowed.

---

## 8. Swizzles

Vectors should support shader-style swizzles:

```ts
v.x
v.xy
v.xyz
v.zyx
v.wzyx
```

Typing examples:

```text
v.x    -> f32
v.xy   -> vec<f32,2>
v.xyz  -> vec<f32,3>
v.wzyx -> vec<f32,4>
```

Swizzles should lower to a dedicated shuffle operation rather than scalar extraction/reconstruction whenever possible.

Conceptual HIR:

```text
VecShuffle(v, [3, 2, 1, 0])
```

---

## 9. Vector Constructors

Recommended forms:

```ts
vec2(1.0, 2.0)
vec3(1.0, 2.0, 3.0)
vec4(1.0, 2.0, 3.0, 4.0)
```

Composition:

```ts
let xy: vec2 = vec2(1.0, 2.0);
let xyz = vec3(xy, 3.0);
let xyzw = vec4(xyz, 1.0);
```

Scalar splat:

```ts
let v = vec4(1.0);
```

meaning:

```text
[1.0, 1.0, 1.0, 1.0]
```

---

## 10. Native Mathematical Functions

Component-wise built-ins should accept vectors where meaningful:

```ts
sqrt(v)
abs(v)
sin(v)
cos(v)
tan(v)
min(a, b)
max(a, b)
clamp(v, min, max)
floor(v)
ceil(v)
round(v)
```

These operations should survive in HIR/MIR long enough for efficient SIMD lowering.

---

## 11. Vector-Specific Functions

Recommended intrinsic-aware operations:

```ts
dot(a, b)
cross(a, b)
length(v)
length_squared(v)
normalize(v)
distance(a, b)
reflect(direction, normal)
lerp(a, b, t)
```

Typing examples:

```text
dot(Vec<T,N>, Vec<T,N>) -> T
cross(Vec<T,3>, Vec<T,3>) -> Vec<T,3>
length(Vec<float,N>) -> float
normalize(Vec<float,N>) -> Vec<float,N>
```

---

## 12. Matrix Functions

Recommended operations:

```ts
transpose(m)
determinant(m)
inverse(m)
```

Higher-level constructors such as translation, rotation, and projection matrices may belong to the standard math library unless the compiler benefits materially from recognizing them.

---

## 13. Preserve High-Level Semantics in HIR

The frontend should **not** immediately lower vector operations into individual scalar component operations.

Instead of:

```text
c.x = a.x + b.x
c.y = a.y + b.y
c.z = a.z + b.z
c.w = a.w + b.w
```

preserve:

```text
VecAdd<f32,4>(a, b)
```

Likewise, preserve:

```text
MatMul<T,R,K,C>
```

rather than immediately expanding matrix multiplication into loops.

This keeps optimization opportunities visible.

---

## 14. Recommended HIR Types

Conceptually:

```text
Ty::Vector {
    element: TyId,
    lanes: CompileTimeInt
}

Ty::Matrix {
    element: TyId,
    rows: CompileTimeInt,
    columns: CompileTimeInt
}

Ty::Simd {
    element: TyId,
    lanes: CompileTimeInt
}

Ty::Mask {
    lanes: CompileTimeInt
}
```

Dimensions and lane counts are compile-time constants.

---

## 15. Recommended IR Operations

Possible operations:

```text
VecAdd
VecSub
VecMul
VecDiv
VecSplat
VecExtract
VecInsert
VecShuffle
VecDot
VecCross
VecLength
VecNormalize

MatMul
MatVecMul
MatTranspose

SimdAdd
SimdSub
SimdMul
SimdDiv
SimdCompare
SimdSelect
SimdShuffle
SimdReduceAdd
SimdReduceMin
SimdReduceMax
```

The exact representation can later be consolidated into a generic intrinsic form if that proves cleaner.

---

## 16. SIMD Lowering

Example:

```ts
let result = a + b;
```

where `a` and `b` are `vec4<f32>` may lower as:

```text
Source
    a + b

HIR
    VecAdd<f32,4>

MIR
    VectorAdd<f32,4>

LLVM IR
    fadd <4 x float>

Machine code
    x86 -> addps / vaddps
    ARM -> NEON fadd
```

The language guarantees vector semantics, not a specific machine instruction.

---

## 17. `vec3` Representation

`vec3<f32>` semantically contains exactly three elements:

```text
x y z
```

The backend may use different representations depending on context:

```text
memory representation:
    potentially 12 bytes

register representation:
    potentially <4 x float>

ABI representation:
    target-dependent
```

Padding or extra lanes must never become observable mathematical components.

The language should **not** define `vec3` as "a 128-bit SIMD register".

---

## 18. Matrix Representation

A `mat4<f32>` may naturally lower to four `vec4` values.

For example:

```text
column0: vec4
column1: vec4
column2: vec4
column3: vec4
```

A matrix-vector multiplication may then lower to splats, vector multiplies, adds, or FMA sequences.

Physical representation remains a backend/ABI concern.

---

## 19. Mathematical Matrix Convention

The specification should choose a clear convention.

Recommended:

```text
vectors are column vectors
```

so:

```ts
result = matrix * vector;
```

has standard mathematical meaning.

The language must distinguish:

```text
mathematical convention
from
physical memory layout
```

---

## 20. Row-Major vs Column-Major Storage

A default storage layout should be defined for predictable FFI and memory behavior.

A reasonable default is column-major for mathematical matrices.

Explicit layout control should be available later through the general representation system, for example:

```ts
@repr(column_major)
struct TransformBlock {
    transform: mat4;
}
```

or:

```ts
@repr(row_major)
struct TransformBlock {
    transform: mat4;
}
```

The exact attribute syntax may be finalized together with general ABI attributes.

---

## 21. Alignment: Compiler Default

Ordinary code should not require manual alignment annotations merely to get good SIMD code.

```ts
let value: vec4;
```

The compiler chooses a safe and efficient alignment based on:

- semantic type;
- storage location;
- ABI;
- target architecture;
- target vector requirements;
- allocation strategy.

The backend may use aligned or unaligned vector loads depending on what is proven.

---

## 22. Alignment: Explicit User Control

Although alignment is inferred by default, the language **must allow the programmer to request alignment explicitly**.

This is important for:

- FFI;
- GPU buffers;
- cache-aware data structures;
- SIMD buffers;
- custom allocators;
- DMA/device memory;
- platform ABIs;
- manually tuned systems code.

Recommended syntax:

```ts
@align(32)
struct ParticleBlock {
    positions: simd<f32, 8>;
}
```

and, where declaration attributes are supported:

```ts
@align(64)
let data: simd<f32, 16>;
```

Alternative placement such as:

```ts
let @align(64) data: simd<f32, 16>;
```

can be decided by the general attribute grammar.

---

## 23. Alignment Semantics

`@align(N)` means:

> the declared object or type requires an address aligned to **at least** `N` bytes.

Example:

```ts
@align(32)
struct Block {
    values: simd<f32, 8>;
}
```

The compiler/runtime must guarantee:

```text
address(Block) % 32 == 0
```

for all normally created `Block` objects.

This applies to:

```text
stack
heap + owned
heap + region
heap + traced
static storage
```

Every allocator/storage backend must honor the requirement.

---

## 24. Alignment Validation

Recommended compile-time rules:

```text
N is a positive compile-time integer.
N is normally a power of two.
N is supported by the active target/runtime.
N may not weaken a stronger minimum alignment required by the type.
```

Example:

```ts
@align(24)
struct A {}
```

may produce:

```text
error: alignment must be a power of two

requested:
    24

consider:
    16
    32
```

---

## 25. Alignment Is a Minimum Constraint

Explicit alignment should define a **minimum**, not necessarily an exact value.

```ts
@align(32)
struct A {}
```

may have an effective alignment of 64 if required or beneficial.

Invariant:

```text
effective_alignment >= requested_alignment
```

This preserves user guarantees without unnecessarily restricting the backend.

---

## 26. Alignment Does Not Change Mathematical Type Identity

Alignment is an ABI/storage constraint.

```ts
@align(32)
let a: vec4;
```

and:

```ts
let b: vec4;
```

still have the same mathematical type:

```text
vec<f32,4>
```

The annotation affects placement/representation, not mathematical semantics.

---

## 27. Aligned Allocation

The runtime allocation interface should accept both size and alignment.

Conceptually:

```text
alloc(size, alignment)
```

not merely:

```text
alloc(size)
```

This applies to owned heap objects, regions, GC heaps, and other runtime-managed storage.

---

## 28. Region and GC Alignment

Region and tracing allocators must preserve alignment guarantees.

Conceptual runtime APIs:

```text
RegionAlloc(size, align)
GcAlloc(type_metadata, size, align)
```

If a storage strategy cannot satisfy an explicit alignment, it must fail explicitly rather than silently weaken the requirement.

---

## 29. Packed Layout Interaction

If packed layout is later added:

```ts
@repr(packed)
struct Packet {
    ...
}
```

its interaction with alignment must be specified.

Potentially conflicting combinations such as:

```ts
@repr(packed)
@align(32)
struct X {
    ...
}
```

must either have documented semantics or be rejected.

---

## 30. SIMD Masks

SIMD comparisons return dedicated masks.

```ts
let a: simd<f32, 8>;
let b: simd<f32, 8>;

let mask = a > b;
```

Type:

```text
mask<8>
```

Recommended operations:

```ts
any(mask)
all(mask)
none(mask)
select(mask, a, b)
```

`select` chooses each lane independently.

---

## 31. SIMD Load and Store

Explicit SIMD should provide safe loads and stores.

Conceptually:

```ts
let values = simd_load<f32, 8>(slice, index);
simd_store(slice, index, values);
```

The implementation may distinguish:

```text
normal load/store
aligned load/store
masked load/store
```

internally.

---

## 32. Explicit Aligned SIMD Loads

When stronger alignment is known, an explicit aligned operation may be available.

Possible forms:

```ts
let values = simd_load_aligned<f32, 8>(ptr);
```

or:

```ts
let values = simd_load<f32, 8>(ptr, aligned = 32);
```

Normal code should not require this. If alignment is already proven through type/storage metadata, the compiler should infer aligned loads automatically.

---

## 33. Unsafe Alignment Assertions

If an unsafe subsystem is later introduced, a low-level escape hatch may exist:

```ts
unsafe {
    assume_aligned(ptr, 32);
}
```

This is distinct from `@align(N)`:

```text
@align(N)
    -> compiler/runtime guarantee

assume_aligned(ptr, N)
    -> programmer assertion about existing memory
```

The latter should be unsafe and is not required for the initial SIMD implementation.

---

## 34. SIMD Reductions

Recommended reductions:

```ts
reduce_add(v)
reduce_min(v)
reduce_max(v)
```

Potential integer operations:

```ts
reduce_and(v)
reduce_or(v)
```

A reduction converts a SIMD value into one scalar result.

---

## 35. Shuffle and Permute

Initial SIMD support should include compile-time lane rearrangement.

```ts
shuffle(v, [3, 2, 1, 0])
```

Compile-time indices should be preferred because they lower efficiently on most targets.

Dynamic permutes can be added later.

---

## 36. Gather and Scatter

Gather/scatter should be deferred until the core SIMD model is stable.

They interact with:

- bounds checking;
- memory safety;
- Access Analysis;
- Alias Analysis;
- alignment;
- target capabilities.

Future forms may look like:

```ts
gather(values, indices)
scatter(output, indices, values)
```

Safe bounds checking remains the default.

---

## 37. Portable SIMD

`simd<T,N>` is portable and does not encode a specific CPU register.

For example:

```ts
simd<f32, 8>
```

means eight logical `f32` lanes.

Possible lowering:

```text
AVX2:
    one 256-bit vector

SSE:
    two 128-bit vectors

NEON:
    two 128-bit vectors

scalar fallback:
    eight scalar values
```

Semantics remain identical.

---

## 38. Native SIMD Width

A future feature may expose:

```ts
simd<f32, native>
```

meaning a natural target-specific width.

Potential mappings:

```text
SSE      -> 4 x f32
AVX2     -> 8 x f32
AVX-512  -> 16 x f32
NEON     -> 4 x f32
```

This should be deferred because target-dependent widths complicate type identity and ABI behavior.

Fixed lane counts should come first.

---

## 39. Auto-Vectorization

Explicit SIMD should coexist with automatic vectorization.

Normal code:

```ts
for i in 0..count {
    output[i] = a[i] + b[i];
}
```

should be eligible for vectorization when legality is proven.

Relevant analyses include:

```text
Access Analysis
Alias Analysis
Escape Analysis
loop analysis
Storage Analysis
LLVM vectorization
```

---

## 40. `read` / `write` and Vectorization

Example:

```ts
function add(
    read a: Slice<f32>,
    read b: Slice<f32>,
    write output: Slice<f32>
) {
    ...
}
```

The compiler knows the intended access modes:

```text
a      -> read
b      -> read
output -> write
```

Combined with Alias Analysis, the compiler may prove safe non-overlap or valid ordering and vectorize more aggressively.

It must never assume non-aliasing from type shape alone.

---

## 41. SoA-Oriented SIMD

Explicit SIMD is especially useful for Structure-of-Arrays layouts.

```ts
struct PositionBatch {
    x: simd<f32, 8>;
    y: simd<f32, 8>;
    z: simd<f32, 8>;
}
```

Then:

```ts
positions.x += velocity.x * dt;
positions.y += velocity.y * dt;
positions.z += velocity.z * dt;
```

updates eight entities in parallel.

Useful domains include:

- ECS;
- particles;
- animation;
- physics;
- image processing;
- DSP;
- scientific workloads.

---

## 42. AoS vs SoA Remains an Explicit Layout Concern

The compiler should not silently transform every:

```text
Array<vec3>
```

into SoA storage because that changes observable layout and ABI behavior.

Such transformations are only valid when representation is proven unobservable.

Explicit data-oriented layouts remain the predictable solution.

---

## 43. Floating-Point Semantics

Vectorization must respect the language's floating-point rules.

By default, the compiler should not freely transform:

```text
(a + b) + c
```

into:

```text
a + (b + c)
```

if strict IEEE-compatible semantics make the results observably different.

Likewise:

```text
a * b + c
```

must not silently become FMA if strict rounding semantics prohibit it.

---

## 44. Fast-Math Mode

Aggressive floating-point optimization should require explicit opt-in.

Possible syntax:

```ts
@fast_math
function updatePhysics(...) {
    ...
}
```

or:

```ts
fast_math {
    ...
}
```

Fast math may permit documented transformations such as:

- reassociation;
- FMA contraction;
- reciprocal approximation;
- relaxed NaN semantics;
- relaxed signed-zero behavior.

SIMD itself does **not** imply fast math.

---

## 45. Bounds Checking

Vector lane access is safe.

```ts
let v: vec4;

v[2]; // valid
v[8]; // compile-time error
```

Dynamic indexing:

```ts
v[index]
```

uses normal safe bounds checking.

The same rule applies to explicit SIMD lanes.

---

## 46. Compile-Time Dimensions

Dimensions are part of the static type.

Therefore:

```ts
vec<f32,3> + vec<f32,4>
```

is an error.

Likewise:

```ts
mat<f32,3,4> * mat<f32,5,2>
```

is rejected because the inner dimensions do not match.

These are type-checking errors, not backend errors.

---

## 47. Generics

Long-term generic code should support compile-time dimensions.

Example:

```ts
function length_squared<T, N>(
    read value: vec<T, N>
): T {
    return dot(value, value);
}
```

If general const generics are not yet available, the initial implementation can support concrete built-ins:

```text
vec2
vec3
vec4
mat2
mat3
mat4
```

and generalize later.

---

## 48. ABI and FFI

Vector/matrix semantics and ABI representation must remain separate.

The language must eventually document:

- passing vectors by value;
- returning vectors;
- matrix argument layout;
- alignment;
- padding;
- C/C++ FFI;
- GPU buffer layouts.

Example:

```ts
@repr(C)
struct Vertex {
    position: vec3;
    normal: vec3;
}
```

and:

```ts
@repr(C)
@align(16)
struct UniformBlock {
    transform: mat4;
}
```

---

## 49. `@repr(C)` and SIMD

Native SIMD types may not have a single portable C ABI representation.

Therefore:

```ts
@repr(C)
struct X {
    lanes: simd<f32, 8>;
}
```

must either:

- use a documented target-specific ABI;
- require another explicit representation rule;
- or be rejected in portable C ABI mode.

The compiler must not invent portability guarantees that the target ABI does not provide.

---

## 50. GPU Interoperability

The design should leave room for future interoperability with:

```text
SPIR-V
WGSL
HLSL
GLSL
Metal
```

GPU layout rules such as std140/std430 should be represented as layout/ABI constraints rather than redefining `vec3` globally.

---

## 51. Target Features

The compiler should support target CPU feature selection, for example conceptually:

```text
--target-cpu=native
--target-feature=+avx2
--target-feature=+fma
```

Normal source remains portable unless it explicitly requires a target-specific capability.

---

## 52. Target-Specific Intrinsics

Low-level users may eventually access target-specific intrinsics through explicit platform modules.

Conceptually:

```ts
import platform.x86.avx2;
```

This is separate from portable:

```ts
simd<f32, 8>
```

Target-specific intrinsics should likely require explicit target-feature guards.

---

## 53. Recommended MIR Representation

A possible MIR model:

```text
VectorBinOp {
    op,
    lhs,
    rhs,
    element_type,
    lanes
}

VectorShuffle {
    value,
    indices
}

VectorReduce {
    op,
    value
}

MatrixMul {
    lhs,
    rhs,
    dimensions
}

SimdCompare {
    op,
    lhs,
    rhs
}

SimdSelect {
    mask,
    if_true,
    if_false
}
```

The exact representation can later move toward a generic intrinsic model.

---

## 54. LLVM Lowering

Recommended mappings where appropriate:

```text
vec<f32,4>  -> <4 x float>
simd<f32,8> -> <8 x float> or legal target decomposition
mask<8>     -> <8 x i1> internally
```

Useful LLVM operations include:

```text
fadd
fsub
fmul
fdiv
add
sub
mul
shufflevector
extractelement
insertelement
select
vector reductions
```

Matrix operations may lower into vector operations before final LLVM emission.

---

## 55. C Backend

The C backend should preserve semantics even when portable SIMD syntax is unavailable.

Possible strategies:

```text
scalar fallback
compiler vector extensions when supported
small runtime helper functions
```

Correctness is more important than preserving SIMD in the reference C backend.

LLVM should be the primary high-performance SIMD backend.

---

## 56. Optimizer Responsibilities

Useful optimizations include:

- vector constant folding;
- matrix constant folding;
- swizzle simplification;
- redundant shuffle elimination;
- scalar splat folding;
- identity matrix elimination;
- transpose cancellation;
- dead lane elimination;
- vector load/store combining;
- loop vectorization;
- interleave/deinterleave improvements;
- FMA formation when floating-point rules permit it.

Every optimization must preserve language semantics.

---

## 57. Diagnostics

Suggested diagnostics:

```text
E-VEC-DIM
    incompatible vector dimensions

E-MAT-DIM
    incompatible matrix dimensions

E-SIMD-LANES
    invalid or unsupported SIMD lane count

E-ALIGN
    invalid alignment

E-ALIGN-TARGET
    requested alignment unsupported by target/runtime

E-SHUFFLE
    invalid shuffle lane

E-FFI-SIMD
    SIMD representation has no stable requested ABI
```

Example:

```text
error: incompatible matrix multiplication

left:
    mat<f32, 4, 3>

right:
    mat<f32, 4, 4>

expected:
    left.columns == right.rows

found:
    3 != 4
```

---

## 58. Alignment Diagnostics

Example:

```ts
@align(24)
struct Buffer {}
```

Diagnostic:

```text
error: invalid alignment

alignment:
    24 bytes

alignment must be a positive power of two

suggestions:
    16
    32
```

If requested alignment is weaker than a mandatory type requirement:

```text
error: requested alignment is weaker than the type requirement

requested:
    8

required:
    16
```

---

## 59. Safety Invariants

1. Vector indexing is bounds-safe.
2. SIMD indexing is bounds-safe.
3. Gather/scatter is bounds-safe by default.
4. Aligned operations are emitted only when alignment is proven.
5. Explicit `@align(N)` is honored by every storage strategy.
6. Vectorization cannot violate `read`/`write` access rules.
7. Alias assumptions come from proven analysis.
8. Strict floating-point semantics are preserved unless relaxed mode is enabled.
9. Target lowering may not change source-level behavior beyond documented floating-point allowances.
10. Padding lanes are never observable as mathematical components.
11. `vec` and `simd` remain semantically distinct even if they share physical representation.
12. ABI alignment constraints must not silently weaken user guarantees.

---

## 60. Recommended Implementation Stages

### Stage 1 — Mathematical vectors

Implement:

```text
vec2
vec3
vec4
f32 initially
constructors
indexing
x/y/z/w
basic operators
scalar broadcasting
```

### Stage 2 — Vector math

Add:

```text
swizzles
dot
cross
length
normalize
min/max/clamp
component-wise math built-ins
```

### Stage 3 — Matrices

Add:

```text
mat2
mat3
mat4
matrix-vector multiplication
matrix-matrix multiplication
scalar operations
transpose
```

### Stage 4 — LLVM vector lowering

Add:

```text
LLVM vector types
vector arithmetic
shuffle lowering
vector loads/stores
target legalization
```

### Stage 5 — Explicit SIMD

Add:

```text
simd<T,N>
mask<N>
arithmetic
comparisons
select
load/store
shuffle
reductions
```

### Stage 6 — Alignment control

Implement:

```text
@align(N)
stack support
owned heap support
region support
traced heap support
static storage support
ABI validation
```

Compiler-selected alignment remains the default.

### Stage 7 — Auto-vectorization

Integrate:

```text
Access Analysis
Alias Analysis
loop analysis
LLVM Loop Vectorizer
LLVM SLP Vectorizer
```

### Stage 8 — Advanced SIMD

Potential later features:

```text
gather/scatter
masked memory operations
native SIMD width
target-specific intrinsics
horizontal operations
saturating SIMD arithmetic
widen/narrow conversions
half precision
bfloat16
```

---

## 61. Recommended Frozen Decisions

1. `vec<T,N>` is a mathematical vector type.
2. `mat<T,R,C>` is a mathematical matrix type.
3. `simd<T,N>` is a separate explicit data-parallel type.
4. Mathematical vectors may use SIMD internally but do not promise one physical SIMD register.
5. `vec3` has exactly three semantic components.
6. Vector and matrix dimensions are part of the static type.
7. Vector arithmetic is native and component-wise.
8. Matrix multiplication follows mathematical dimension rules.
9. Dot product is explicit and is not overloaded onto vector `*`.
10. Scalar broadcasting is supported.
11. Swizzles are supported.
12. HIR preserves high-level vector/matrix operations long enough for optimization.
13. SIMD masks use a dedicated `mask<N>` type.
14. Fixed-lane portable SIMD comes before target-dependent native-width SIMD.
15. Auto-vectorization remains supported alongside explicit SIMD.
16. `read`/`write` and Alias Analysis participate in vectorization legality.
17. Strict floating-point semantics are the default.
18. Fast math is explicit opt-in.
19. Alignment is compiler-selected by default.
20. The programmer may explicitly request stronger alignment with `@align(N)`.
21. Explicit alignment is a minimum storage/ABI guarantee.
22. Every storage strategy must honor explicit alignment.
23. Alignment annotations do not change mathematical type identity.
24. ABI/layout concerns remain separate from vector/matrix semantics.
25. LLVM is the primary high-performance vector/SIMD backend.
26. The C backend may use scalar fallback when necessary.
27. Target-specific SIMD intrinsics remain separate from portable SIMD.

---

## 62. Open Decisions

- Final generic syntax for `vec<T,N>`.
- Whether `vec3`/`mat4` are keywords, compiler aliases, or standard-library aliases.
- Exact default matrix memory layout.
- Final row-major/column-major attribute syntax.
- Final placement syntax for `@align(N)`.
- Maximum explicit alignment supported by the language/runtime.
- Whether any non-power-of-two alignment is allowed.
- Whether classes may carry `@align(N)` directly.
- Whether `simd<T,N>` permits arbitrary logical `N` or a restricted set.
- Integer vector overflow behavior.
- Saturating SIMD arithmetic.
- Exact fast-math syntax and guarantees.
- Compile-time vector literals.
- Native SIMD-width abstraction.
- Gather/scatter API.
- GPU-specific ABI/layout attributes.
- Target-specific intrinsic module organization.
- Whether `inverse` and `determinant` are compiler intrinsics or standard-library functions.

---

## 63. Final Recommended Architecture

```text
                    Mathematical Types
                           |
              +------------+------------+
              |                         |
          vec<T,N>                 mat<T,R,C>
              |                         |
              +------------+------------+
                           |
                      semantic HIR
                           |
                  vector/matrix MIR
                           |
                optimization/lowering
                           |
                 LLVM vector operations
                           |
             +-------------+-------------+
             |             |             |
            SSE           AVX           NEON
```

Explicit data-parallel programming follows a parallel path:

```text
simd<T,N>
    |
    v
SIMD HIR/MIR
    |
    v
portable vector lowering
    |
    +--> AVX / SSE / NEON
    +--> multi-register decomposition
    +--> scalar fallback
```

Alignment is orthogonal:

```text
default:
    compiler chooses safe/effective alignment

explicit:
    @align(N)
        -> programmer requests a minimum guaranteed alignment
        -> stack/heap/region/GC/static storage must honor it
```

The architectural principle is:

> Mathematical semantics, explicit data parallelism, storage alignment, and machine representation are related but separate concerns.

This preserves ergonomic game-engine/scientific math while still providing the low-level control expected from a native systems language.
